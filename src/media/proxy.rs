use std::path::PathBuf;
use std::sync::Arc;

use nero_media_proxy::resources::{MediaReference, Resource};
use nero_media_proxy::stats::MediaStats;
use nero_media_proxy::TorrentConfig;
use reqwest::Client;
use tokio::sync::Mutex;

use crate::error::{Error, Result};

use super::torrent::{
    DynamicTorrentBackend, TorrentResolver, TorrentResolverHandle, TorrentSettings,
};

#[derive(Debug, Clone)]
pub struct PlaybackStats {
    pub title: String,
    pub stats: MediaStats,
}

struct ActivePlayback {
    title: String,
    is_torrent: bool,
}

#[derive(Clone)]
pub struct MediaProxy {
    inner: Arc<nero_media_proxy::MediaProxy>,
    torrent_backend: Arc<DynamicTorrentBackend>,
    resolver: Arc<TorrentResolverHandle>,
    client: Client,
    active_playback: Arc<Mutex<Option<ActivePlayback>>>,
}

impl MediaProxy {
    pub async fn new(
        client: Client,
        torrents_enabled: bool,
        torrent_output_dir: Option<PathBuf>,
        torrent_settings: TorrentSettings,
    ) -> Result<Self> {
        let settings = Arc::new(std::sync::RwLock::new(torrent_settings));
        let torrent_backend = Arc::new(DynamicTorrentBackend::new(settings.clone()));
        let resolver = Arc::new(TorrentResolverHandle::new(settings));
        let config = TorrentConfig {
            torrent_backend: torrent_backend.clone(),
            torrent_file_selector: Some(resolver.clone()),
        };
        let proxy = Self {
            inner: Arc::new(nero_media_proxy::MediaProxy::new(client.clone(), config)),
            torrent_backend,
            resolver,
            client,
            active_playback: Arc::new(Mutex::new(None)),
        };

        proxy
            .configure(torrents_enabled, torrent_output_dir)
            .await?;

        Ok(proxy)
    }

    pub fn update_torrent_settings(&self, update: impl FnOnce(&mut TorrentSettings)) {
        self.resolver.update_settings(update);
    }

    pub fn router(&self) -> axum::Router {
        self.inner.router()
    }

    pub async fn register_playback(
        &self,
        resource: Resource,
        resolver: TorrentResolver,
    ) -> Result<MediaReference> {
        let mut active_playback = self.active_playback.lock().await;
        let is_torrent = matches!(&resource, Resource::Torrent(_));

        if is_torrent && !self.torrent_backend.is_enabled().await {
            return Err(Error::TorrentDisabled);
        }

        let title = format!(
            "{} · Ep. {}",
            resolver.series.titles.canonical, resolver.episode_number
        );
        self.resolver.set(Arc::new(resolver)).await;
        let reference = self.inner.register("playback", resource).await;
        *active_playback = Some(ActivePlayback { title, is_torrent });

        Ok(reference)
    }

    pub async fn unregister_playback(&self) {
        let mut active_playback = self.active_playback.lock().await;
        *active_playback = None;
        self.inner.unregister("playback").await;
    }

    pub async fn playback_stats(&self) -> Option<PlaybackStats> {
        let stats = self.inner.stats("playback").await?;
        let title = self.active_playback.lock().await.as_ref()?.title.clone();
        Some(PlaybackStats { title, stats })
    }

    pub async fn configure(
        &self,
        torrents_enabled: bool,
        torrent_output_dir: Option<PathBuf>,
    ) -> Result<()> {
        let mut active_playback = self.active_playback.lock().await;

        let changed = self
            .torrent_backend
            .configure(&self.client, torrents_enabled, torrent_output_dir)
            .await?;

        if changed
            && active_playback
                .as_ref()
                .is_some_and(|playback| playback.is_torrent)
        {
            *active_playback = None;
            self.inner.unregister("playback").await;
        }

        Ok(())
    }
}
