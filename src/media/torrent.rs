use std::path::Path;
use std::sync::Arc;

use anifile::{IndexedFile, ResolveOptions, SearchPage, Searcher};
use anyhow::Result;
use nero_extensions::types::{Series, Titles};
use nero_extensions::{Extractor, WasmExtension};
use nero_media_proxy::torrent::{TorrentFile, TorrentFileSelector};
use tokio::sync::RwLock;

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
}

impl anifile::Series for TorrentResolver {
    fn id(&self) -> &str {
        &self.series.id
    }

    fn titles(&self) -> impl Iterator<Item = &str> {
        series_titles(&self.series.titles)
    }
}

#[async_trait::async_trait]
impl TorrentFileSelector for TorrentResolver {
    async fn select(&self, files: &[TorrentFile]) -> Result<Vec<usize>> {
        if files.len() == 1 {
            return Ok(vec![files[0].index]);
        }

        let files = files.iter().map(TorrentFileWrapper).collect::<Vec<_>>();
        let file_index = anifile::find_episode(
            &files,
            &self.searcher,
            self,
            self.episode_number,
            ResolveOptions::default(),
        )
        .await?;

        match file_index {
            Some(index) => Ok(vec![index]),
            None => anyhow::bail!("no matching file found"),
        }
    }
}

#[derive(Default)]
pub struct TorrentResolverHandle {
    inner: RwLock<Option<Arc<TorrentResolver>>>,
}

impl TorrentResolverHandle {
    pub async fn set(&self, resolver: Arc<TorrentResolver>) {
        *self.inner.write().await = Some(resolver);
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

        resolver.select(files).await
    }
}
