use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use nero_extensions::{ExtensionOptions, WasmExtension, WasmHost, WasmHostConfig};
use percent_encoding::percent_decode_str;
use tokio::task::spawn_blocking;
use url::Url;

use crate::error::{Error, Result};
use crate::interactions;
use crate::preferences::ExtensionRuntimePreferences;

use super::keyvalue::FileStoreBackend;
use super::{CacheLimit, ExtensionId, ExtensionMetadata, Options, cache_key, portal};

#[derive(Debug, Clone)]
pub enum ExtensionSource {
    File(PathBuf),
    Url {
        url: Url,
        headers: Arc<reqwest::header::HeaderMap>,
    },
}

impl fmt::Display for ExtensionSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ExtensionSource::File(path) => write!(f, "{}", path.display()),
            ExtensionSource::Url { url, .. } => write!(f, "{url}"),
        }
    }
}

#[derive(Clone)]
pub struct LoadedExtension {
    pub id: ExtensionId,
    pub source: ExtensionSource,
    pub options: Options,
    pub extension: Arc<WasmExtension>,
    keyvalue_ttl: Arc<FileStoreBackend>,
    keyvalue: Arc<FileStoreBackend>,
    callbacks: Arc<portal::Callbacks>,
}

impl LoadedExtension {
    pub async fn clear_cache(&self) -> Result<()> {
        self.keyvalue_ttl.clear().await
    }

    pub async fn clear_data(&self) -> Result<()> {
        self.keyvalue.clear().await
    }
}

pub struct Registry {
    host: Arc<WasmHost>,
    transport: Arc<interactions::Transport>,
    max_memory_bytes: RwLock<Option<usize>>,
    loaded: RwLock<BTreeMap<ExtensionId, LoadedExtension>>,
}

impl Registry {
    pub fn new(
        transport: Arc<interactions::Transport>,
        runtime: ExtensionRuntimePreferences,
    ) -> Self {
        let host = WasmHost::new(WasmHostConfig {
            cache_enabled: runtime.compilation_cache,
        })
        .unwrap_or_else(|error| {
            tracing::warn!(%error, "falling back to default wasmtime host");
            WasmHost::default()
        });

        Self {
            host: Arc::new(host),
            transport,
            max_memory_bytes: RwLock::new(runtime.max_memory_bytes()),
            loaded: RwLock::default(),
        }
    }

    pub fn set_max_memory(&self, bytes: Option<usize>) {
        *self.max_memory_bytes.write().unwrap() = bytes;
    }

    pub async fn inspect(bytes: Arc<[u8]>) -> Result<Arc<ExtensionMetadata>> {
        let metadata = spawn_blocking(move || WasmHost::inspect(&bytes))
            .await
            .map_err(|error| Error::task("inspect component", error))?
            .map_err(|error| Error::extension("inspect component", error))?;

        ExtensionId::try_from(&metadata)?;

        Ok(Arc::new(metadata))
    }

    pub async fn add(
        &self,
        source: ExtensionSource,
        bytes: Arc<[u8]>,
        options: Options,
    ) -> Result<LoadedExtension> {
        let entry = self.build_entry(source, bytes, options, None).await?;
        let mut loaded = self.loaded.write().unwrap();
        if loaded.contains_key(&entry.id) {
            return Err(Error::ExtensionAlreadyLoaded(entry.id.to_string()));
        }
        loaded.insert(entry.id.clone(), entry.clone());
        Ok(entry)
    }

    pub async fn reload(
        &self,
        id: &ExtensionId,
        source: ExtensionSource,
        bytes: Arc<[u8]>,
        options: Options,
    ) -> Result<LoadedExtension> {
        let entry = self.build_entry(source, bytes, options, Some(id)).await?;
        let mut loaded = self.loaded.write().unwrap();
        loaded.remove(id);
        loaded.insert(entry.id.clone(), entry.clone());
        Ok(entry)
    }

    async fn build_entry(
        &self,
        source: ExtensionSource,
        bytes: Arc<[u8]>,
        options: Options,
        replacing: Option<&ExtensionId>,
    ) -> Result<LoadedExtension> {
        let inspect_bytes = bytes.clone();
        let metadata = spawn_blocking(move || {
            WasmHost::inspect(&inspect_bytes)
                .map_err(|error| Error::extension("inspect component", error))
        })
        .await
        .map_err(|error| Error::task("inspect component", error))??;
        let id = ExtensionId::try_from(&metadata)?;

        if replacing != Some(&id) && self.contains(&id) {
            return Err(Error::ExtensionAlreadyLoaded(id.to_string()));
        }

        let keyvalue_ttl = Arc::new(
            FileStoreBackend::new(
                options.cache_dir.join(cache_key(&id)),
                options.max_cache_size.map(CacheLimit::bytes),
            )
            .await?,
        );
        let keyvalue = Arc::new(
            FileStoreBackend::new(
                options.data_dir.join(cache_key(&id)),
                options.max_storage_size.map(CacheLimit::bytes),
            )
            .await?,
        );
        let interaction = Arc::new(portal::Interaction::new(id.clone(), self.transport.clone()));
        let opener = Arc::new(portal::Opener);
        let callbacks = Arc::new(portal::Callbacks::new(&id));
        let mut host_options = ExtensionOptions::default()
            .with_keyvalue_ttl(keyvalue_ttl.clone())
            .with_keyvalue(keyvalue.clone())
            .with_portal(interaction, opener, callbacks.clone());
        if let Some(max_memory) = *self.max_memory_bytes.read().unwrap() {
            host_options = host_options.with_max_memory(max_memory);
        }

        let host = self.host.clone();
        let extension = spawn_blocking(move || host.load_extension(&bytes, host_options))
            .await
            .map_err(|error| Error::task("load component", error))?
            .map_err(|error| Error::extension("load component", error))?;

        Ok(LoadedExtension {
            id,
            source,
            options,
            extension: Arc::new(extension),
            keyvalue_ttl,
            keyvalue,
            callbacks,
        })
    }

    pub fn remove(&self, id: &ExtensionId) -> Option<LoadedExtension> {
        self.loaded.write().unwrap().remove(id)
    }

    pub fn contains(&self, id: &ExtensionId) -> bool {
        self.loaded.read().unwrap().contains_key(id)
    }

    pub fn get(&self, id: &ExtensionId) -> Option<LoadedExtension> {
        self.loaded.read().unwrap().get(id).cloned()
    }

    pub fn values(&self) -> Vec<LoadedExtension> {
        self.loaded.read().unwrap().values().cloned().collect()
    }

    pub fn deliver_callback(&self, uri: String) -> Result<()> {
        let mut callback =
            Url::parse(&uri).map_err(|error| Error::InvalidCallbackUrl(error.to_string()))?;

        if callback.scheme() != "nero"
            || callback.host_str() != Some("callback")
            || !callback.username().is_empty()
            || callback.password().is_some()
            || callback.port().is_some()
        {
            return Err(Error::InvalidCallbackUrl(uri));
        }

        callback.set_query(None);
        callback.set_fragment(None);

        let address = callback.to_string();

        let mut segments = callback
            .path_segments()
            .ok_or_else(|| Error::InvalidCallbackUrl(uri.clone()))?;
        let segment = segments
            .next()
            .filter(|segment| !segment.is_empty())
            .ok_or_else(|| Error::InvalidCallbackUrl(uri.clone()))?;

        if segments.next().is_some() {
            return Err(Error::InvalidCallbackUrl(uri));
        }

        let id = ExtensionId(
            percent_decode_str(segment)
                .decode_utf8()
                .map_err(|error| Error::InvalidCallbackUrl(error.to_string()))?
                .into_owned(),
        );
        let callbacks = self
            .loaded
            .read()
            .unwrap()
            .get(&id)
            .map(|extension| extension.callbacks.clone())
            .ok_or_else(|| Error::CallbackNotPending(address.clone()))?;

        if callbacks.address != address {
            return Err(Error::CallbackNotPending(address));
        }

        callbacks.deliver(uri)
    }
}
