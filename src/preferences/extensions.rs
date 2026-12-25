use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::extensions::{CacheLimit, ExtensionSource, LoadedExtension, Options};

const DEFAULT_MAX_MEMORY_MB: u64 = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtensionRuntimePreferences {
    pub max_memory_mb: Option<u64>,
    pub compilation_cache: bool,
}

impl Default for ExtensionRuntimePreferences {
    fn default() -> Self {
        Self {
            max_memory_mb: Some(DEFAULT_MAX_MEMORY_MB),
            compilation_cache: true,
        }
    }
}

impl ExtensionRuntimePreferences {
    pub fn max_memory_bytes(self) -> Option<usize> {
        self.max_memory_mb
            .and_then(|mb| usize::try_from(mb.saturating_mul(1024 * 1024)).ok())
    }
}

fn default_max_memory_mb() -> Option<u64> {
    Some(DEFAULT_MAX_MEMORY_MB)
}

fn default_compilation_cache() -> bool {
    true
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct StoredExtensionRuntimePreferences {
    #[serde(default = "default_max_memory_mb")]
    max_memory_mb: Option<u64>,
    #[serde(default = "default_compilation_cache")]
    compilation_cache: bool,
}

impl Default for StoredExtensionRuntimePreferences {
    fn default() -> Self {
        Self {
            max_memory_mb: default_max_memory_mb(),
            compilation_cache: default_compilation_cache(),
        }
    }
}

impl From<&ExtensionRuntimePreferences> for StoredExtensionRuntimePreferences {
    fn from(preferences: &ExtensionRuntimePreferences) -> Self {
        Self {
            max_memory_mb: preferences.max_memory_mb,
            compilation_cache: preferences.compilation_cache,
        }
    }
}

impl From<StoredExtensionRuntimePreferences> for ExtensionRuntimePreferences {
    fn from(stored: StoredExtensionRuntimePreferences) -> Self {
        Self {
            max_memory_mb: stored.max_memory_mb.filter(|&mb| mb > 0),
            compilation_cache: stored.compilation_cache,
        }
    }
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

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct StoredExtension {
    #[serde(default)]
    file: Option<PathBuf>,
    #[serde(default)]
    url: Option<String>,
    cache_dir: PathBuf,
    #[serde(default)]
    max_cache_mb: Option<u64>,
    #[serde(default)]
    data_dir: Option<PathBuf>,
    #[serde(default)]
    max_storage_mb: Option<u64>,
}

impl From<&ExtensionPreference> for StoredExtension {
    fn from(entry: &ExtensionPreference) -> Self {
        let (file, url) = match &entry.source {
            ExtensionSource::File(path) => (Some(path.clone()), None),
            ExtensionSource::Url(url) => (None, Some(url.to_string())),
        };
        Self {
            file,
            url,
            cache_dir: entry.options.cache_dir.clone(),
            max_cache_mb: entry.options.max_cache_size.map(CacheLimit::megabytes),
            data_dir: Some(entry.options.data_dir.clone()),
            max_storage_mb: entry.options.max_storage_size.map(CacheLimit::megabytes),
        }
    }
}

impl StoredExtension {
    pub(super) fn into_preference(self) -> Option<ExtensionPreference> {
        let source = match (self.file, self.url) {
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
        let defaults = Options::default();
        let max_cache_size = self.max_cache_mb.and_then(|mb| {
            if mb == 0 {
                None
            } else {
                Some(CacheLimit::from_megabytes(
                    mb.min(CacheLimit::MAX.megabytes()),
                ))
            }
        });
        let max_storage_size = match self.max_storage_mb {
            Some(0) => None,
            Some(mb) => Some(CacheLimit::from_megabytes(
                mb.min(CacheLimit::MAX.megabytes()),
            )),
            None => defaults.max_storage_size,
        };
        Some(ExtensionPreference {
            source,
            options: Options {
                cache_dir: self.cache_dir,
                max_cache_size,
                data_dir: self.data_dir.unwrap_or(defaults.data_dir),
                max_storage_size,
            },
        })
    }
}
