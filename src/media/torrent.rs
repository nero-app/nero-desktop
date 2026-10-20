use std::sync::Arc;

use anifile::{IndexedFile, SearchPage, Searcher};
use anyhow::Result;
use nero_extensions::types::Series;
use nero_extensions::{Extractor, WasmExtension};
use nero_media_proxy::torrent::{TorrentFile, TorrentFileSelector};
use tokio::sync::RwLock;

pub struct SeriesWrapper(Series);

impl anifile::Series for SeriesWrapper {
    fn id(&self) -> &str {
        &self.0.id
    }
}

pub struct ExtensionSearcher(pub Arc<WasmExtension>);

impl Searcher for ExtensionSearcher {
    type Series = SeriesWrapper;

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

    async fn search_until_found(
        &self,
        query: &str,
        series_id: &str,
    ) -> Result<Option<Self::Series>> {
        let mut cursor = None;
        loop {
            let result = self.0.search(query, cursor.as_deref(), vec![]).await?;
            if let Some(series) = result
                .items
                .into_iter()
                .find(|series| series.id == series_id)
            {
                return Ok(Some(SeriesWrapper(series)));
            }
            let Some(next) = result.cursor else {
                return Ok(None);
            };
            cursor = Some(next);
        }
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
}

pub struct TorrentResolver {
    pub searcher: ExtensionSearcher,
    pub series_id: String,
    pub episode_number: u32,
}

#[async_trait::async_trait]
impl TorrentFileSelector for TorrentResolver {
    async fn select(&self, files: &[TorrentFile]) -> Result<Vec<usize>> {
        if files.len() == 1 {
            return Ok(vec![files[0].index]);
        }

        let files = files.iter().map(TorrentFileWrapper).collect::<Vec<_>>();
        let file_index =
            anifile::find_episode(&files, &self.searcher, &self.series_id, self.episode_number)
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
