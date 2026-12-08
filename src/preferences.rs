use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use rust_i18n::t;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::extensions::{CacheLimit, ExtensionSource, LoadedExtension, Options};
use crate::i18n::Language;

const DEFAULT_IMAGE_CACHE_MB: u64 = 256;
const APP_DIR_NAME: &str = "nero";
const PREFERENCES_FILE_NAME: &str = "preferences.toml";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TorrentSelection {
    #[default]
    Single,
    Season,
    All,
}

impl TorrentSelection {
    pub const ALL: &'static [Self] = &[Self::Single, Self::Season, Self::All];
}

impl From<TorrentSelection> for &'static str {
    fn from(selection: TorrentSelection) -> Self {
        match selection {
            TorrentSelection::Single => "single",
            TorrentSelection::Season => "season",
            TorrentSelection::All => "all",
        }
    }
}

impl FromStr for TorrentSelection {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "single" => Ok(Self::Single),
            "season" => Ok(Self::Season),
            "all" => Ok(Self::All),
            _ => Err(()),
        }
    }
}

impl fmt::Display for TorrentSelection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TorrentSelection::Single => t!("settings.app.torrent.selection_single"),
            TorrentSelection::Season => t!("settings.app.torrent.selection_season"),
            TorrentSelection::All => t!("settings.app.torrent.selection_all"),
        }
        .fmt(f)
    }
}

#[derive(Debug, Clone)]
pub enum PreferenceAction {
    Language(Language),
    PlayerPath(PathBuf),
    TorrentEnabled(bool),
    TorrentOutputFolder(Option<PathBuf>),
    TorrentSelection(TorrentSelection),
    TorrentOnDemand(bool),
    ImageCacheLimit(Option<CacheLimit>),
}

#[derive(Debug, Clone)]
pub struct ExtensionPreference {
    pub source: ExtensionSource,
    pub options: Options,
}

impl From<&LoadedExtension> for ExtensionPreference {
    fn from(loaded: &LoadedExtension) -> Self {
        Self {
            source: loaded.source.clone(),
            options: loaded.options.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Preferences {
    language: Language,
    player_path: Option<PathBuf>,
    media_proxy: MediaProxyPreferences,
    image_cache_limit: Option<CacheLimit>,
    extensions: Vec<ExtensionPreference>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            language: Language::default(),
            player_path: None,
            media_proxy: MediaProxyPreferences::default(),
            image_cache_limit: Some(CacheLimit::from_megabytes(DEFAULT_IMAGE_CACHE_MB)),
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

        if let Some(parent) = path.parent() {
            if let Err(error) = fs::create_dir_all(parent) {
                tracing::warn!(%error, path = %parent.display(), "failed to create config directory");
                return;
            }
        }

        let stored = StoredPreferences::from(self);
        let serialized = match toml::to_string_pretty(&stored) {
            Ok(serialized) => serialized,
            Err(error) => {
                tracing::warn!(%error, "failed to serialize preferences");
                return;
            }
        };

        let tmp_path = path.with_extension("toml.tmp");
        if let Err(error) = fs::write(&tmp_path, serialized) {
            tracing::warn!(%error, path = %tmp_path.display(), "failed to write temporary preferences file");
            return;
        }

        if let Err(error) = fs::rename(&tmp_path, &path) {
            tracing::warn!(%error, path = %path.display(), "failed to replace preferences file");
            let _ = fs::remove_file(&tmp_path);
        }
    }

    pub fn player_path(&self) -> Option<&Path> {
        self.player_path.as_deref()
    }

    pub fn language(&self) -> Language {
        self.language
    }

    pub fn media_proxy(&self) -> &MediaProxyPreferences {
        &self.media_proxy
    }

    pub fn image_cache_limit(&self) -> Option<CacheLimit> {
        self.image_cache_limit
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
            PreferenceAction::TorrentEnabled(enabled) => {
                self.media_proxy.torrent_enabled = enabled;
                None
            }
            PreferenceAction::TorrentOutputFolder(folder) => {
                self.media_proxy.torrent_output_folder = folder;
                None
            }
            PreferenceAction::TorrentSelection(selection) => {
                self.media_proxy.torrent_selection = selection;
                None
            }
            PreferenceAction::TorrentOnDemand(enabled) => {
                self.media_proxy.torrent_on_demand = enabled;
                None
            }
            PreferenceAction::ImageCacheLimit(limit) => {
                self.image_cache_limit = limit;
                None
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct MediaProxyPreferences {
    pub torrent_enabled: bool,
    pub torrent_output_folder: Option<PathBuf>,
    pub torrent_selection: TorrentSelection,
    pub torrent_on_demand: bool,
}

impl Default for MediaProxyPreferences {
    fn default() -> Self {
        Self {
            torrent_enabled: true,
            torrent_output_folder: None,
            torrent_selection: TorrentSelection::default(),
            torrent_on_demand: true,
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

fn default_torrent_enabled() -> bool {
    true
}

#[derive(Debug, Serialize, Deserialize)]
struct StoredPreferences {
    #[serde(default = "default_language_code")]
    language: String,
    #[serde(default)]
    player_path: Option<PathBuf>,
    #[serde(default = "default_image_cache_mb")]
    image_cache_mb: u64,
    #[serde(default)]
    media_proxy: StoredMediaProxyPreferences,
    #[serde(default)]
    extensions: Vec<StoredExtension>,
}

#[derive(Debug, Serialize, Deserialize)]
struct StoredExtension {
    #[serde(default)]
    file: Option<PathBuf>,
    #[serde(default)]
    url: Option<String>,
    cache_dir: PathBuf,
    #[serde(default)]
    max_cache_mb: Option<u64>,
}

fn default_torrent_selection() -> String {
    <&str>::from(TorrentSelection::default()).to_owned()
}

fn default_torrent_on_demand() -> bool {
    true
}

#[derive(Debug, Serialize, Deserialize)]
struct StoredMediaProxyPreferences {
    #[serde(default = "default_torrent_enabled")]
    torrent_enabled: bool,
    #[serde(default)]
    torrent_output_folder: Option<PathBuf>,
    #[serde(default = "default_torrent_selection")]
    torrent_selection: String,
    #[serde(default = "default_torrent_on_demand")]
    torrent_on_demand: bool,
}

impl Default for StoredMediaProxyPreferences {
    fn default() -> Self {
        Self {
            torrent_enabled: default_torrent_enabled(),
            torrent_output_folder: None,
            torrent_selection: default_torrent_selection(),
            torrent_on_demand: default_torrent_on_demand(),
        }
    }
}

impl From<&Preferences> for StoredPreferences {
    fn from(preferences: &Preferences) -> Self {
        Self {
            language: <&str>::from(preferences.language).to_owned(),
            player_path: preferences.player_path.clone(),
            image_cache_mb: preferences
                .image_cache_limit
                .map_or(0, CacheLimit::megabytes),
            media_proxy: StoredMediaProxyPreferences {
                torrent_enabled: preferences.media_proxy.torrent_enabled,
                torrent_output_folder: preferences.media_proxy.torrent_output_folder.clone(),
                torrent_selection: <&str>::from(preferences.media_proxy.torrent_selection)
                    .to_owned(),
                torrent_on_demand: preferences.media_proxy.torrent_on_demand,
            },
            extensions: preferences
                .extensions
                .iter()
                .map(|entry| {
                    let (file, url) = match &entry.source {
                        ExtensionSource::File(path) => (Some(path.clone()), None),
                        ExtensionSource::Url(url) => (None, Some(url.to_string())),
                    };
                    StoredExtension {
                        file,
                        url,
                        cache_dir: entry.options.cache_dir.clone(),
                        max_cache_mb: entry.options.max_cache_size.map(CacheLimit::megabytes),
                    }
                })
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
            .filter_map(|entry| {
                let source = match (entry.file, entry.url) {
                    (Some(path), _) => ExtensionSource::File(path),
                    (None, Some(raw)) => match Url::parse(&raw) {
                        Ok(url) => ExtensionSource::Url(url),
                        Err(error) => {
                            tracing::warn!(%error, url = %raw, "ignoring invalid saved extension URL");
                            return None;
                        }
                    },
                    (None, None) => return None,
                };
                let max_cache_size = entry.max_cache_mb.and_then(|mb| {
                    if mb == 0 {
                        None
                    } else {
                        Some(CacheLimit::from_megabytes(mb.min(CacheLimit::MAX.megabytes())))
                    }
                });
                Some(ExtensionPreference {
                    source,
                    options: Options {
                        cache_dir: entry.cache_dir,
                        max_cache_size,
                    },
                })
            })
            .collect();

        Self {
            language,
            player_path: stored.player_path,
            media_proxy: MediaProxyPreferences {
                torrent_enabled: stored.media_proxy.torrent_enabled,
                torrent_output_folder: stored.media_proxy.torrent_output_folder,
                torrent_selection: stored
                    .media_proxy
                    .torrent_selection
                    .parse()
                    .unwrap_or_default(),
                torrent_on_demand: stored.media_proxy.torrent_on_demand,
            },
            image_cache_limit,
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
        prefs.update(PreferenceAction::TorrentEnabled(false));
        prefs.update(PreferenceAction::TorrentOutputFolder(Some(PathBuf::from(
            "/tmp/downloads",
        ))));
        prefs.update(PreferenceAction::ImageCacheLimit(None));

        let serialized = toml::to_string_pretty(&StoredPreferences::from(&prefs)).unwrap();
        let parsed: Preferences = toml::from_str::<StoredPreferences>(&serialized)
            .unwrap()
            .into();

        assert_eq!(parsed.language(), Language::English);
        assert_eq!(parsed.player_path(), Some(Path::new("/usr/bin/mpv")));
        assert!(!parsed.media_proxy().torrent_enabled);
        assert_eq!(
            parsed.media_proxy().torrent_output_folder.as_deref(),
            Some(Path::new("/tmp/downloads"))
        );
        assert_eq!(parsed.image_cache_limit(), None);
    }

    #[test]
    fn empty_toml_uses_defaults() {
        let parsed: Preferences = toml::from_str::<StoredPreferences>("").unwrap().into();

        assert_eq!(parsed.language(), Language::English);
        assert_eq!(parsed.player_path(), None);
        assert!(parsed.media_proxy().torrent_enabled);
        assert_eq!(parsed.media_proxy().torrent_output_folder, None);
        assert_eq!(
            parsed.image_cache_limit(),
            Some(CacheLimit::from_megabytes(DEFAULT_IMAGE_CACHE_MB))
        );
    }
}
