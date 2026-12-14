use std::collections::HashSet;
use std::net::Ipv6Addr;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anifile::{IndexedFile, ResolveOptions, SearchPage, Searcher};
use anyhow::Result;
use axum::body::Body;
use axum::http::{Request, Response};
use librqbit::limits::LimitsConfig;
use librqbit::{ConnectionOptions, DhtSessionConfig, ListenerOptions, Session, SessionOptions};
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
use crate::preferences::{TorrentSelection, TorrentSessionPreferences};

pub fn default_torrent_dir() -> PathBuf {
    dirs::download_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("nero")
}

#[derive(PartialEq, Eq)]
struct RuntimeConfig {
    output_dir: PathBuf,
    session: TorrentSessionPreferences,
}

struct TorrentRuntime {
    config: RuntimeConfig,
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
        session_prefs: TorrentSessionPreferences,
    ) -> crate::error::Result<bool> {
        let desired = enabled.then(|| RuntimeConfig {
            output_dir: output_dir.unwrap_or_else(default_torrent_dir),
            session: session_prefs,
        });

        let unchanged = self
            .runtime
            .read()
            .await
            .as_ref()
            .map(|runtime| &runtime.config)
            == desired.as_ref();

        if unchanged {
            return Ok(false);
        }

        let runtime = if let Some(config) = desired {
            let options = SessionOptions::from(&config.session);
            let session = Session::new_with_opts(config.output_dir.clone(), options)
                .await
                .map_err(|error| Error::Torrent(format!("{error:#}")))?;
            let backend = Arc::new(RqbitTorrentBackend::new(session.clone(), client.clone()));

            Some(TorrentRuntime {
                config,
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

impl From<&TorrentSessionPreferences> for SessionOptions {
    fn from(prefs: &TorrentSessionPreferences) -> Self {
        let kbps_to_bps =
            |kbps: Option<u32>| kbps.and_then(|v| NonZeroU32::new(v.saturating_mul(1024)));

        let listen = (prefs.enable_upnp || prefs.listen_port.is_some()).then(|| ListenerOptions {
            listen_addr: (Ipv6Addr::UNSPECIFIED, prefs.listen_port.unwrap_or(0)).into(),
            enable_upnp_port_forwarding: prefs.enable_upnp,
            ..ListenerOptions::default()
        });

        let trackers: HashSet<url::Url> = prefs
            .extra_trackers
            .iter()
            .filter_map(|raw| match url::Url::parse(raw) {
                Ok(url) => Some(url),
                Err(error) => {
                    tracing::warn!(%error, tracker = %raw, "ignoring invalid extra tracker URL");
                    None
                }
            })
            .collect();

        Self {
            dht: prefs.enable_dht.then(|| DhtSessionConfig {
                persistence: None,
                ..DhtSessionConfig::default()
            }),
            disable_trackers: !prefs.enable_trackers,
            disable_local_service_discovery: !prefs.enable_lsd,
            listen,
            peer_limit: prefs.peer_limit,
            ratelimits: LimitsConfig {
                download_bps: kbps_to_bps(prefs.download_limit_kbps),
                upload_bps: kbps_to_bps(prefs.upload_limit_kbps),
            },
            bind_device_name: prefs.bind_device_name.clone(),
            blocklist_url: prefs.blocklist_url.clone(),
            trackers,
            connect: prefs.proxy_url.clone().map(|proxy_url| ConnectionOptions {
                proxy_url: Some(proxy_url),
                ..ConnectionOptions::default()
            }),
            ..Self::default()
        }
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
    async fn select(
        &self,
        files: &[TorrentFile],
        selection: TorrentSelection,
    ) -> Result<Vec<usize>> {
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
    last_error: std::sync::RwLock<Option<String>>,
    selected_file: std::sync::RwLock<Option<String>>,
}

impl TorrentResolverHandle {
    pub fn new(settings: Arc<std::sync::RwLock<TorrentSettings>>) -> Self {
        Self {
            inner: RwLock::new(None),
            settings,
            last_error: std::sync::RwLock::new(None),
            selected_file: std::sync::RwLock::new(None),
        }
    }

    pub async fn set(&self, resolver: Arc<TorrentResolver>) {
        self.clear_error();
        *self
            .selected_file
            .write()
            .unwrap_or_else(|error| error.into_inner()) = None;
        *self.inner.write().await = Some(resolver);
    }

    pub fn selected_file(&self) -> Option<String> {
        self.selected_file
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    pub fn last_error(&self) -> Option<String> {
        self.last_error
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    pub fn clear_error(&self) {
        *self
            .last_error
            .write()
            .unwrap_or_else(|error| error.into_inner()) = None;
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

        let result = resolver.select(files, self.settings().selection).await;
        match &result {
            Ok(indices) => {
                let name = indices
                    .first()
                    .and_then(|&idx| files.iter().find(|f| f.index == idx))
                    .and_then(|f| f.path.file_name())
                    .and_then(|n| n.to_str())
                    .map(str::to_owned);
                *self
                    .selected_file
                    .write()
                    .unwrap_or_else(|e| e.into_inner()) = name;
            }
            Err(error) => {
                *self
                    .last_error
                    .write()
                    .unwrap_or_else(|e| e.into_inner()) = Some(error.to_string());
            }
        }
        result
    }

    fn download_mode(&self) -> DownloadMode {
        if self.settings().on_demand {
            DownloadMode::OnDemand
        } else {
            DownloadMode::Eager
        }
    }
}
