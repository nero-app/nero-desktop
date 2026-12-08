use std::sync::Arc;

use nero_media_proxy::resources::{MediaReference, Resource};
use nero_media_proxy::stats::MediaStats;
use nero_media_proxy::TorrentConfig;
use reqwest::Client;
use tokio::sync::Mutex;

use crate::error::{Error, Result};
use crate::preferences::TorrentPreferences;

use super::torrent::{
    DynamicTorrentBackend, TorrentResolver, TorrentResolverHandle, TorrentSettings,
};

#[derive(Debug, Clone)]
pub struct PlaybackStats {
    pub title: String,
    pub stats: MediaStats,
}

struct ActivePlayback {
    resource_id: String,
    title: String,
    is_torrent: bool,
}

#[derive(Default)]
struct PlaybackState {
    next_id: u64,
    active: Option<ActivePlayback>,
}

#[derive(Clone)]
pub struct MediaProxy {
    inner: Arc<nero_media_proxy::MediaProxy>,
    torrent_backend: Arc<DynamicTorrentBackend>,
    resolver: Arc<TorrentResolverHandle>,
    client: Client,
    playback: Arc<Mutex<PlaybackState>>,
}

impl MediaProxy {
    pub async fn new(client: Client, preferences: TorrentPreferences) -> Result<Self> {
        let settings = Arc::new(std::sync::RwLock::new(TorrentSettings {
            selection: preferences.selection,
            on_demand: preferences.on_demand,
            delete_on_stop: preferences.delete_on_stop,
        }));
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
            playback: Arc::new(Mutex::new(PlaybackState::default())),
        };

        proxy.configure(preferences).await?;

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
        let mut playback = self.playback.lock().await;
        let is_torrent = matches!(&resource, Resource::Torrent(_));

        if is_torrent && !self.torrent_backend.is_enabled().await {
            return Err(Error::TorrentDisabled);
        }

        if let Some(previous) = playback.active.take() {
            self.inner.unregister(&previous.resource_id).await;
        }

        playback.next_id += 1;
        let resource_id = format!("playback-{}", playback.next_id);
        let title = format!(
            "{} · Ep. {}",
            resolver.series.titles.canonical, resolver.episode_number
        );
        self.resolver.set(Arc::new(resolver)).await;
        let reference = self.inner.register(resource_id.clone(), resource).await;
        playback.active = Some(ActivePlayback {
            resource_id,
            title,
            is_torrent,
        });

        Ok(reference)
    }

    pub async fn unregister_playback(&self) {
        let mut playback = self.playback.lock().await;
        if let Some(active) = playback.active.take() {
            self.inner.unregister(&active.resource_id).await;
        }
    }

    pub async fn playback_stats(&self) -> Option<PlaybackStats> {
        let (resource_id, title) = {
            let playback = self.playback.lock().await;
            let active = playback.active.as_ref()?;
            (active.resource_id.clone(), active.title.clone())
        };
        let stats = self.inner.stats(&resource_id).await?;
        Some(PlaybackStats { title, stats })
    }

    pub async fn configure(&self, preferences: TorrentPreferences) -> Result<()> {
        let mut playback = self.playback.lock().await;

        let changed = self
            .torrent_backend
            .configure(
                &self.client,
                preferences.enabled,
                preferences.output_folder,
                preferences.session,
            )
            .await?;

        if changed
            && playback
                .active
                .as_ref()
                .is_some_and(|active| active.is_torrent)
        {
            if let Some(active) = playback.active.take() {
                self.inner.unregister(&active.resource_id).await;
            }
        }

        Ok(())
    }
}
