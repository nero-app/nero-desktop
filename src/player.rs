use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use nero_extensions::types::{MediaResource, Series};
use nero_media_proxy::resources::Resource;
use nero_media_proxy::torrent::TorrentSource;
use tokio::process::Command;
use tokio::sync::oneshot;
use url::Url;

use crate::error::{Error, Result};
use crate::media::{ExtensionSearcher, MediaProxy, TorrentResolver};

#[derive(Clone)]
pub struct Playback {
    player: Arc<Player>,
    media_proxy: MediaProxy,
    proxy_base: Url,
    player_args: Arc<std::sync::RwLock<String>>,
}

impl Playback {
    pub fn new(media_proxy: MediaProxy, proxy_base: Url, player_args: String) -> Self {
        Self {
            player: Arc::new(Player::default()),
            media_proxy,
            proxy_base,
            player_args: Arc::new(std::sync::RwLock::new(player_args)),
        }
    }

    pub fn set_player_args(&self, args: String) {
        *self
            .player_args
            .write()
            .unwrap_or_else(|error| error.into_inner()) = args;
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn play(
        &self,
        player_path: PathBuf,
        media: MediaResource,
        extension: crate::extensions::LoadedExtension,
        series: Series,
        episode_number: u32,
        thumbnail: Option<iced::widget::image::Handle>,
        max_episode: Option<u32>,
    ) -> Result<()> {
        let resource = match media {
            MediaResource::MagnetUri(uri) => Resource::Torrent(TorrentSource::MagnetUri(uri)),
            MediaResource::HttpRequest(request) => Resource::Http(request),
        };

        let resolver = TorrentResolver {
            searcher: ExtensionSearcher(extension.extension.clone()),
            series: series.clone(),
            episode_number,
            max_episode,
        };

        let reference = self
            .media_proxy
            .register_playback(resource, resolver, thumbnail)
            .await?;
        let url = reference
            .resolve(&self.proxy_base)
            .map_err(|error| Error::Url(error.to_string()))?;

        let args = self
            .player_args
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .clone();

        if let Err(error) =
            self.player
                .play(&player_path, &args, url.as_str(), self.media_proxy.clone())
        {
            self.media_proxy.unregister_playback().await;
            return Err(error);
        }

        Ok(())
    }

    pub async fn stop(&self) {
        if let Ok(mut current) = self.player.current.lock() {
            if let Some(cancel) = current.take() {
                let _ = cancel.send(());
            }
        }
        self.media_proxy.unregister_playback().await;
    }
}

#[derive(Default)]
pub struct Player {
    current: Mutex<Option<oneshot::Sender<()>>>,
}

impl Player {
    fn play(
        &self,
        player_path: &Path,
        args: &str,
        url: &str,
        media_proxy: MediaProxy,
    ) -> Result<()> {
        let mut current = self.current.lock().map_err(|_| Error::PlayerLockPoisoned)?;

        if let Some(cancel) = current.take() {
            let _ = cancel.send(());
        }

        let mut child = Command::new(executable(player_path))
            .args(args.split_whitespace())
            .arg(url)
            .spawn()
            .map_err(|error| Error::PlayerSpawn(error.to_string()))?;

        let (cancel_tx, cancel_rx) = oneshot::channel();
        *current = Some(cancel_tx);

        tokio::spawn(async move {
            tokio::select! {
                status = child.wait() => {
                    tracing::debug!(?status, "video player exited; stopping playback");
                    media_proxy.unregister_playback().await;
                }
                _ = cancel_rx => {
                    let _ = child.kill().await;
                }
            }
        });

        Ok(())
    }
}

#[cfg(target_os = "macos")]
fn executable(player_path: &Path) -> PathBuf {
    let is_bundle = player_path
        .extension()
        .is_some_and(|extension| extension == "app");

    match (is_bundle, player_path.file_stem()) {
        (true, Some(name)) => player_path.join("Contents/MacOS").join(name),
        _ => player_path.to_path_buf(),
    }
}

#[cfg(not(target_os = "macos"))]
fn executable(player_path: &Path) -> PathBuf {
    player_path.to_path_buf()
}
