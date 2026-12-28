mod extensions;
mod torrent;

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::extensions::CacheLimit;
use crate::i18n::Language;

pub use self::extensions::{ExtensionPreference, ExtensionRuntimePreferences};
pub use self::torrent::{
    TorrentPreferenceAction, TorrentPreferences, TorrentSelection, TorrentSessionPreferences,
};

use self::extensions::{StoredExtension, StoredExtensionRuntimePreferences};
use self::torrent::StoredTorrentPreferences;

const DEFAULT_IMAGE_CACHE_MB: u64 = 100;
const APP_DIR_NAME: &str = "nero";
const PREFERENCES_FILE_NAME: &str = "preferences.toml";

#[derive(Debug, Clone)]
pub enum PreferenceAction {
    Language(Language),
    PlayerPath(PathBuf),
    PlayerArgs(String),
    Torrent(TorrentPreferenceAction),
    ExtensionRuntime(ExtensionRuntimePreferences),
    ImageCacheLimit(Option<CacheLimit>),
    BlurUnwatchedThumbnails(bool),
}

#[derive(Debug, Clone)]
pub struct Preferences {
    language: Language,
    player_path: Option<PathBuf>,
    player_args: String,
    torrent: TorrentPreferences,
    extension_runtime: ExtensionRuntimePreferences,
    image_cache_limit: Option<CacheLimit>,
    blur_unwatched_thumbnails: bool,
    extensions: Vec<ExtensionPreference>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            language: Language::default(),
            player_path: None,
            player_args: String::new(),
            torrent: TorrentPreferences::default(),
            extension_runtime: ExtensionRuntimePreferences::default(),
            image_cache_limit: Some(CacheLimit::from_megabytes(DEFAULT_IMAGE_CACHE_MB)),
            blur_unwatched_thumbnails: false,
            extensions: Vec::new(),
        }
    }
}

impl Preferences {
    pub fn load() -> Self {
        let Some(path) = preferences_path() else {
            tracing::warn!("could not determine config directory; using default preferences");
            return Self::default();
        };

        let contents = match fs::read_to_string(&path) {
            Ok(contents) => contents,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Self::default();
            }
            Err(error) => {
                tracing::warn!(%error, path = %path.display(), "failed to read preferences; using defaults");
                return Self::default();
            }
        };

        match toml::from_str::<StoredPreferences>(&contents) {
            Ok(stored) => stored.into(),
            Err(error) => {
                tracing::warn!(%error, path = %path.display(), "failed to parse preferences; using defaults");
                Self::default()
            }
        }
    }

    pub fn save(&self) {
        let Some(path) = preferences_path() else {
            tracing::warn!("could not determine config directory; skipping preferences save");
            return;
        };

        if let Some(parent) = path.parent()
            && let Err(error) = fs::create_dir_all(parent)
        {
            tracing::warn!(%error, path = %parent.display(), "failed to create preferences directory");
            return;
        }

        let stored = StoredPreferences::from(self);
        let serialized = match toml::to_string_pretty(&stored) {
            Ok(serialized) => serialized,
            Err(error) => {
                tracing::warn!(%error, "failed to serialize preferences");
                return;
            }
        };

        let temp_path = path.with_extension("toml.tmp");
        if let Err(error) = fs::write(&temp_path, serialized) {
            tracing::warn!(%error, path = %temp_path.display(), "failed to write temporary preferences file");
            return;
        }
        if let Err(error) = fs::rename(&temp_path, &path) {
            tracing::warn!(%error, path = %path.display(), "failed to replace preferences file");
            let _ = fs::remove_file(&temp_path);
        }
    }

    pub fn player_path(&self) -> Option<&Path> {
        self.player_path.as_deref()
    }

    pub fn player_args(&self) -> &str {
        &self.player_args
    }

    pub fn language(&self) -> Language {
        self.language
    }

    pub fn torrent(&self) -> &TorrentPreferences {
        &self.torrent
    }

    pub fn extension_runtime(&self) -> ExtensionRuntimePreferences {
        self.extension_runtime
    }

    pub fn image_cache_limit(&self) -> Option<CacheLimit> {
        self.image_cache_limit
    }

    pub fn blur_unwatched_thumbnails(&self) -> bool {
        self.blur_unwatched_thumbnails
    }

    pub fn extensions(&self) -> &[ExtensionPreference] {
        &self.extensions
    }

    pub fn set_extensions(&mut self, extensions: Vec<ExtensionPreference>) {
        self.extensions = extensions;
    }

    pub fn update(&mut self, action: PreferenceAction) -> Option<Language> {
        match action {
            PreferenceAction::Language(language) => {
                self.language = language;
                Some(language)
            }
            PreferenceAction::PlayerPath(path) => {
                self.player_path = Some(path);
                None
            }
            PreferenceAction::PlayerArgs(args) => {
                self.player_args = args;
                None
            }
            PreferenceAction::Torrent(action) => {
                self.torrent.update(action);
                None
            }
            PreferenceAction::ExtensionRuntime(runtime) => {
                self.extension_runtime = runtime;
                None
            }
            PreferenceAction::ImageCacheLimit(limit) => {
                self.image_cache_limit = limit;
                None
            }
            PreferenceAction::BlurUnwatchedThumbnails(enabled) => {
                self.blur_unwatched_thumbnails = enabled;
                None
            }
        }
    }
}

fn preferences_path() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join(APP_DIR_NAME).join(PREFERENCES_FILE_NAME))
}

fn default_language_code() -> String {
    <&str>::from(Language::default()).to_owned()
}

fn default_image_cache_mb() -> u64 {
    DEFAULT_IMAGE_CACHE_MB
}

#[derive(Debug, Serialize, Deserialize)]
struct StoredPreferences {
    #[serde(default = "default_language_code")]
    language: String,
    #[serde(default)]
    player_path: Option<PathBuf>,
    #[serde(default)]
    player_args: String,
    #[serde(default = "default_image_cache_mb")]
    image_cache_mb: u64,
    #[serde(default)]
    blur_unwatched_thumbnails: bool,
    #[serde(default, alias = "media_proxy")]
    torrent: StoredTorrentPreferences,
    #[serde(default)]
    extension_runtime: StoredExtensionRuntimePreferences,
    #[serde(default)]
    extensions: Vec<StoredExtension>,
}

impl From<&Preferences> for StoredPreferences {
    fn from(preferences: &Preferences) -> Self {
        Self {
            language: <&str>::from(preferences.language).to_owned(),
            player_path: preferences.player_path.clone(),
            player_args: preferences.player_args.clone(),
            image_cache_mb: preferences
                .image_cache_limit
                .map_or(0, CacheLimit::megabytes),
            blur_unwatched_thumbnails: preferences.blur_unwatched_thumbnails,
            torrent: StoredTorrentPreferences::from(&preferences.torrent),
            extension_runtime: StoredExtensionRuntimePreferences::from(
                &preferences.extension_runtime,
            ),
            extensions: preferences
                .extensions
                .iter()
                .map(StoredExtension::from)
                .collect(),
        }
    }
}

impl From<StoredPreferences> for Preferences {
    fn from(stored: StoredPreferences) -> Self {
        let language = stored.language.parse().unwrap_or_default();
        let image_cache_limit = if stored.image_cache_mb == 0 {
            None
        } else {
            Some(CacheLimit::from_megabytes(
                stored.image_cache_mb.min(CacheLimit::MAX.megabytes()),
            ))
        };
        let extensions = stored
            .extensions
            .into_iter()
            .filter_map(StoredExtension::into_preference)
            .collect();

        Self {
            language,
            player_path: stored.player_path,
            player_args: stored.player_args,
            torrent: stored.torrent.into(),
            extension_runtime: stored.extension_runtime.into(),
            image_cache_limit,
            blur_unwatched_thumbnails: stored.blur_unwatched_thumbnails,
            extensions,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_toml_preferences() {
        let mut prefs = Preferences::default();
        prefs.update(PreferenceAction::PlayerPath(PathBuf::from("/usr/bin/mpv")));
        prefs.update(PreferenceAction::Torrent(TorrentPreferenceAction::Enabled(
            false,
        )));
        prefs.update(PreferenceAction::Torrent(
            TorrentPreferenceAction::OutputFolder(Some(PathBuf::from("/tmp/downloads"))),
        ));
        prefs.update(PreferenceAction::ImageCacheLimit(None));

        let serialized = toml::to_string_pretty(&StoredPreferences::from(&prefs)).unwrap();
        let parsed: Preferences = toml::from_str::<StoredPreferences>(&serialized)
            .unwrap()
            .into();

        assert_eq!(parsed.language(), Language::English);
        assert_eq!(parsed.player_path(), Some(Path::new("/usr/bin/mpv")));
        assert!(!parsed.torrent().enabled);
        assert_eq!(
            parsed.torrent().output_folder.as_deref(),
            Some(Path::new("/tmp/downloads"))
        );
        assert_eq!(parsed.image_cache_limit(), None);
    }

    #[test]
    fn empty_toml_uses_defaults() {
        let parsed: Preferences = toml::from_str::<StoredPreferences>("").unwrap().into();

        assert_eq!(parsed.language(), Language::English);
        assert_eq!(parsed.player_path(), None);
        assert!(parsed.torrent().enabled);
        assert_eq!(parsed.torrent().output_folder, None);
        assert_eq!(
            parsed.image_cache_limit(),
            Some(CacheLimit::from_megabytes(DEFAULT_IMAGE_CACHE_MB))
        );
    }
}
