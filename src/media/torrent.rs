use std::path::{Path, PathBuf};
use std::sync::Arc;

use anifile::{IndexedFile, ResolveOptions, SearchPage, Searcher};
use anyhow::Result;
use axum::body::Body;
use axum::http::{Request, Response};
use librqbit::{DhtSessionConfig, Session, SessionOptions};
use nero_extensions::types::{Series, Titles};
use nero_extensions::{Extractor, WasmExtension};
use nero_media_proxy::stats::TorrentStats;
use nero_media_proxy::torrent::librqbit::RqbitTorrentBackend;
use nero_media_proxy::torrent::{
    AddTorrentOptions, DownloadMode, Torrent, TorrentBackend, TorrentFile, TorrentFileSelector,
    TorrentSource,
};
use reqwest::Client;
use tokio::sync::RwLock;

use crate::error::Error;
use crate::preferences::TorrentSelection;

pub fn default_torrent_dir() -> PathBuf {
    dirs::download_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("nero")
}

struct TorrentRuntime {
    output_dir: PathBuf,
    session: Arc<Session>,
    backend: Arc<dyn TorrentBackend>,
}

pub(super) struct DynamicTorrentBackend {
    runtime: RwLock<Option<TorrentRuntime>>,
    settings: Arc<std::sync::RwLock<TorrentSettings>>,
}

impl DynamicTorrentBackend {
    pub(super) fn new(settings: Arc<std::sync::RwLock<TorrentSettings>>) -> Self {
        Self {
            runtime: RwLock::new(None),
            settings,
        }
    }

    async fn backend(&self) -> Result<Arc<dyn TorrentBackend>> {
        self.runtime
            .read()
            .await
            .as_ref()
            .map(|runtime| runtime.backend.clone())
            .ok_or_else(|| anyhow::anyhow!("torrent playback is disabled"))
    }

    pub(super) async fn is_enabled(&self) -> bool {
        self.runtime.read().await.is_some()
    }

    pub(super) async fn configure(
        &self,
        client: &Client,
        enabled: bool,
        output_dir: Option<PathBuf>,
    ) -> crate::error::Result<bool> {
        let output_dir = output_dir.unwrap_or_else(default_torrent_dir);
        let current_output_dir = self
            .runtime
            .read()
            .await
            .as_ref()
            .map(|runtime| runtime.output_dir.clone());

        if current_output_dir.as_ref() == enabled.then_some(&output_dir) {
            return Ok(false);
        }

        let runtime = if enabled {
            let session = Session::new_with_opts(
                output_dir.clone(),
                SessionOptions {
                    dht: Some(DhtSessionConfig {
                        persistence: None,
                        ..DhtSessionConfig::default()
                    }),
                    ..SessionOptions::default()
                },
            )
            .await
            .map_err(|error| Error::Torrent(format!("{error:#}")))?;
            let backend = Arc::new(RqbitTorrentBackend::new(session.clone(), client.clone()));

            Some(TorrentRuntime {
                output_dir,
                session,
                backend,
            })
        } else {
            None
        };

        let previous = std::mem::replace(&mut *self.runtime.write().await, runtime);
        if let Some(previous) = previous {
            previous.session.stop().await;
        }

        Ok(true)
    }
}

#[async_trait::async_trait]
impl TorrentBackend for DynamicTorrentBackend {
    async fn list_files(&self, source: &TorrentSource) -> Result<Vec<TorrentFile>> {
        self.backend().await?.list_files(source).await
    }

    async fn add_torrent(
        &self,
        source: TorrentSource,
        options: Option<AddTorrentOptions>,
    ) -> Result<Torrent> {
        self.backend().await?.add_torrent(source, options).await
    }

    async fn handle_stream_request(
        &self,
        torrent_id: &str,
        file_index: usize,
        request: Request<Body>,
    ) -> Result<Response<Body>> {
        self.backend()
            .await?
            .handle_stream_request(torrent_id, file_index, request)
            .await
    }

    async fn cancel_torrent(&self, torrent: &str) -> Result<()> {
        let delete_files = self
            .settings
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .delete_on_stop;

        if delete_files {
            self.backend().await?.cancel_torrent(torrent).await
        } else {
            let session = self
                .runtime
                .read()
                .await
                .as_ref()
                .map(|runtime| runtime.session.clone())
                .ok_or_else(|| anyhow::anyhow!("torrent playback is disabled"))?;
            let id = librqbit::api::TorrentIdOrHash::Id(torrent.parse()?);
            session.delete(id, false).await?;
            Ok(())
        }
    }

    async fn stats(&self, torrent_id: &str) -> Result<Option<TorrentStats>> {
        self.backend().await?.stats(torrent_id).await
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TorrentSettings {
    pub selection: TorrentSelection,
    pub on_demand: bool,
    pub delete_on_stop: bool,
}

pub fn series_titles(titles: &Titles) -> impl Iterator<Item = &str> {
    std::iter::once(titles.canonical.as_str())
        .chain(titles.original.as_deref())
        .chain(titles.romanized.as_deref())
        .chain(titles.localized.iter().map(|(_, title)| title.as_str()))
        .chain(titles.alternatives.iter().map(String::as_str))
}

pub struct SeriesWrapper(Series);

impl anifile::Series for SeriesWrapper {
    fn id(&self) -> &str {
        &self.0.id
    }

    fn titles(&self) -> impl Iterator<Item = &str> {
        series_titles(&self.0.titles)
    }
}

pub struct ExtensionSearcher(pub Arc<WasmExtension>);

impl Searcher for ExtensionSearcher {
    type Series = SeriesWrapper;
    type Error = anyhow::Error;

    async fn search(&self, query: &str, page: Option<u16>) -> Result<SearchPage<Self::Series>> {
        let mut cursor = None;
        for _ in 1..page.unwrap_or(1).max(1) {
            let result = self.0.search(query, cursor.as_deref(), vec![]).await?;
            let Some(next) = result.cursor else {
                return Ok(SearchPage {
                    items: Vec::new(),
                    has_next_page: false,
                });
            };
            cursor = Some(next);
        }

        let result = self.0.search(query, cursor.as_deref(), vec![]).await?;

        Ok(SearchPage {
            items: result.items.into_iter().map(SeriesWrapper).collect(),
            has_next_page: result.cursor.is_some(),
        })
    }
}

struct TorrentFileWrapper<'a>(&'a TorrentFile);

impl IndexedFile for TorrentFileWrapper<'_> {
    fn index(&self) -> usize {
        self.0.index
    }

    fn file_name(&self) -> Option<&str> {
        self.0.path.file_name()?.to_str()
    }

    fn path(&self) -> Option<&Path> {
        Some(&self.0.path)
    }
}

pub struct TorrentResolver {
    pub searcher: ExtensionSearcher,
    pub series: Series,
    pub episode_number: u32,
    pub max_episode: Option<u32>,
}

impl anifile::Series for TorrentResolver {
    fn id(&self) -> &str {
        &self.series.id
    }

    fn titles(&self) -> impl Iterator<Item = &str> {
        series_titles(&self.series.titles)
    }
}

impl TorrentResolver {
    async fn select(&self, files: &[TorrentFile], selection: TorrentSelection) -> Result<Vec<usize>> {
        if files.len() == 1 {
            return Ok(vec![files[0].index]);
        }

        if selection == TorrentSelection::All {
            return Ok(files.iter().map(|file| file.index).collect());
        }

        let files = files.iter().map(TorrentFileWrapper).collect::<Vec<_>>();
        let options = ResolveOptions {
            episode: (selection == TorrentSelection::Single).then_some(self.episode_number),
            ..ResolveOptions::default()
        };
        let matched = anifile::resolve(&files, &self.searcher, self, options).await?;

        let indices: Vec<usize> = match selection {
            TorrentSelection::Single => matched
                .into_iter()
                .find(|m| m.episode == self.episode_number)
                .map(|m| m.file_index)
                .into_iter()
                .collect(),
            TorrentSelection::Season => matched
                .into_iter()
                .filter(|m| {
                    m.episode >= self.episode_number
                        && self.max_episode.is_none_or(|max| m.episode <= max)
                })
                .map(|m| m.file_index)
                .collect(),
            TorrentSelection::All => unreachable!(),
        };

        if indices.is_empty() {
            anyhow::bail!("no matching file found");
        }

        Ok(indices)
    }
}

pub struct TorrentResolverHandle {
    inner: RwLock<Option<Arc<TorrentResolver>>>,
    settings: Arc<std::sync::RwLock<TorrentSettings>>,
}

impl TorrentResolverHandle {
    pub fn new(settings: Arc<std::sync::RwLock<TorrentSettings>>) -> Self {
        Self {
            inner: RwLock::new(None),
            settings,
        }
    }

    pub async fn set(&self, resolver: Arc<TorrentResolver>) {
        *self.inner.write().await = Some(resolver);
    }

    pub fn update_settings(&self, update: impl FnOnce(&mut TorrentSettings)) {
        let mut settings = self
            .settings
            .write()
            .unwrap_or_else(|error| error.into_inner());
        update(&mut settings);
    }

    fn settings(&self) -> TorrentSettings {
        *self
            .settings
            .read()
            .unwrap_or_else(|error| error.into_inner())
    }
}

#[async_trait::async_trait]
impl TorrentFileSelector for TorrentResolverHandle {
    async fn select(&self, files: &[TorrentFile]) -> Result<Vec<usize>> {
        let resolver = self
            .inner
            .read()
            .await
            .clone()
            .ok_or_else(|| anyhow::anyhow!("no torrent resolver configured"))?;

        resolver.select(files, self.settings().selection).await
    }

    fn download_mode(&self) -> DownloadMode {
        if self.settings().on_demand {
            DownloadMode::OnDemand
        } else {
            DownloadMode::Eager
        }
    }
}
