use std::sync::Arc;

use nero_media_proxy::resources::{MediaReference, Resource};
use nero_media_proxy::stats::MediaStats;
use nero_media_proxy::TorrentConfig;
use reqwest::Client;
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::error::{Error, Result};
use crate::preferences::TorrentPreferences;

use super::torrent::{
    DynamicTorrentBackend, TorrentResolver, TorrentResolverHandle, TorrentSettings,
};

#[derive(Clone)]
pub struct PlaybackStats {
    pub title: String,
    pub series_title: String,
    pub thumbnail: Option<iced::widget::image::Handle>,
    pub file_name: Option<String>,
    pub stats: Option<MediaStats>,
    pub error: Option<String>,
}

struct ActivePlayback {
    resource_id: String,
    title: String,
    series_title: String,
    thumbnail: Option<iced::widget::image::Handle>,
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
            active_playback: Arc::new(Mutex::new(None)),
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
        thumbnail: Option<iced::widget::image::Handle>,
    ) -> Result<MediaReference> {
        let mut active_playback = self.active_playback.lock().await;
        let is_torrent = matches!(&resource, Resource::Torrent(_));

        if is_torrent && !self.torrent_backend.is_enabled().await {
            return Err(Error::TorrentDisabled);
        }

        if let Some(previous) = active_playback.take() {
            self.inner.unregister(&previous.resource_id).await;
        }

        let resource_id = Uuid::new_v4().to_string();
        let series_title = resolver.series.titles.canonical.clone();
        let title = format!("{series_title} · Ep. {}", resolver.episode_number);
        self.resolver.set(Arc::new(resolver)).await;
        let reference = self.inner.register(resource_id.clone(), resource).await;
        *active_playback = Some(ActivePlayback {
            resource_id,
            title,
            series_title,
            thumbnail,
            is_torrent,
        });

        Ok(reference)
    }

    pub async fn unregister_playback(&self) {
        let mut active_playback = self.active_playback.lock().await;
        if let Some(active) = active_playback.take() {
            self.inner.unregister(&active.resource_id).await;
        }
    }

    pub fn clear_playback_error(&self) {
        self.resolver.clear_error();
    }

    pub async fn playback_stats(&self) -> Option<PlaybackStats> {
        let error = self.resolver.last_error();
        let active = {
            let active_playback = self.active_playback.lock().await;
            active_playback.as_ref().map(|a| {
                (
                    a.resource_id.clone(),
                    a.title.clone(),
                    a.series_title.clone(),
                    a.thumbnail.clone(),
                )
            })
        };
        let (resource_id, title, series_title, thumbnail) = match active {
            Some(info) => info,
            None => {
                let error = error?;
                return Some(PlaybackStats {
                    title: String::new(),
                    series_title: String::new(),
                    thumbnail: None,
                    file_name: None,
                    stats: None,
                    error: Some(error),
                });
            }
        };
        let stats = self.inner.stats(&resource_id).await;
        Some(PlaybackStats {
            title,
            series_title,
            thumbnail,
            file_name: self.resolver.selected_file(),
            stats,
            error,
        })
    }

    pub async fn configure(&self, preferences: TorrentPreferences) -> Result<()> {
        let mut active_playback = self.active_playback.lock().await;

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
            && active_playback
                .as_ref()
                .is_some_and(|active| active.is_torrent)
        {
            if let Some(active) = active_playback.take() {
                self.inner.unregister(&active.resource_id).await;
            }
        }

        Ok(())
    }
}
