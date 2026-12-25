use std::{path::PathBuf, sync::Arc};

use nero_extensions::keyvalue::{Bucket, Error as StoreError, KeyResponse, Store};
use nero_extensions::keyvalue_ttl::{
    Bucket as TtlBucket, Error as TtlStoreError, KeyResponse as TtlKeyResponse, Store as TtlStore,
};
use tokio::task::spawn_blocking;

use crate::error::{Error, Result};
use crate::file_store::{Error as FileStoreError, FileStore};

pub struct FileStoreBackend {
    store: Arc<FileStore>,
}

impl FileStoreBackend {
    pub async fn new(root: PathBuf, max_bytes: Option<u64>) -> Result<Self> {
        let store = spawn_blocking(move || FileStore::new(root, max_bytes))
            .await
            .map_err(|error| Error::task("open extension cache", error))?
            .map_err(|error| Error::storage("open extension cache", error))?;

        Ok(Self {
            store: Arc::new(store),
        })
    }

    pub async fn clear(&self) -> Result<()> {
        let store = self.store.clone();
        spawn_blocking(move || store.clear())
            .await
            .map_err(|error| Error::task("clear extension cache", error))?
            .map_err(|error| Error::storage("clear extension cache", error))
    }
}

#[async_trait::async_trait]
impl TtlStore for FileStoreBackend {
    async fn open(
        &self,
        identifier: &str,
    ) -> std::result::Result<Arc<dyn TtlBucket>, TtlStoreError> {
        if !identifier.is_empty() {
            return Err(TtlStoreError::NoSuchBucket);
        }

        Ok(Arc::new(FileStoreBucket {
            store: self.store.clone(),
        }))
    }
}

struct FileStoreBucket {
    store: Arc<FileStore>,
}

#[async_trait::async_trait]
impl TtlBucket for FileStoreBucket {
    async fn get(&self, key: &str) -> std::result::Result<Option<Vec<u8>>, TtlStoreError> {
        let store = self.store.clone();
        let key = key.to_owned();
        blocking(move || store.get(&key)).await
    }

    async fn set(
        &self,
        key: &str,
        value: Vec<u8>,
        ttl_ms: Option<u32>,
    ) -> std::result::Result<(), TtlStoreError> {
        let store = self.store.clone();
        let key = key.to_owned();
        blocking(move || store.set(&key, value, ttl_ms)).await
    }

    async fn delete(&self, key: &str) -> std::result::Result<(), TtlStoreError> {
        let store = self.store.clone();
        let key = key.to_owned();
        blocking(move || store.delete(&key)).await
    }

    async fn exists(&self, key: &str) -> std::result::Result<bool, TtlStoreError> {
        let store = self.store.clone();
        let key = key.to_owned();
        blocking(move || store.exists(&key)).await
    }

    async fn list_keys(
        &self,
        cursor: Option<&str>,
    ) -> std::result::Result<TtlKeyResponse, TtlStoreError> {
        let store = self.store.clone();
        let cursor = cursor.map(str::to_owned);
        blocking(move || store.list_keys(cursor.as_deref()))
            .await
            .map(|(keys, cursor)| TtlKeyResponse { keys, cursor })
    }
}

#[async_trait::async_trait]
impl Store for FileStoreBackend {
    async fn open(&self, identifier: &str) -> std::result::Result<Arc<dyn Bucket>, StoreError> {
        if !identifier.is_empty() {
            return Err(StoreError::NoSuchStore);
        }

        Ok(Arc::new(FileStoreBucket {
            store: self.store.clone(),
        }))
    }
}

#[async_trait::async_trait]
impl Bucket for FileStoreBucket {
    async fn get(&self, key: &str) -> std::result::Result<Option<Vec<u8>>, StoreError> {
        let store = self.store.clone();
        let key = key.to_owned();
        blocking(move || store.get(&key)).await
    }

    async fn set(&self, key: &str, value: Vec<u8>) -> std::result::Result<(), StoreError> {
        let store = self.store.clone();
        let key = key.to_owned();
        blocking(move || store.set(&key, value, None)).await
    }

    async fn delete(&self, key: &str) -> std::result::Result<(), StoreError> {
        let store = self.store.clone();
        let key = key.to_owned();
        blocking(move || store.delete(&key)).await
    }

    async fn exists(&self, key: &str) -> std::result::Result<bool, StoreError> {
        let store = self.store.clone();
        let key = key.to_owned();
        blocking(move || store.exists(&key)).await
    }

    async fn list_keys(
        &self,
        cursor: Option<&str>,
    ) -> std::result::Result<KeyResponse, StoreError> {
        let store = self.store.clone();
        let cursor = cursor.map(str::to_owned);
        blocking(move || store.list_keys(cursor.as_deref()))
            .await
            .map(|(keys, cursor)| KeyResponse { keys, cursor })
    }
}

trait FromFileStoreError {
    fn from_file_store(error: FileStoreError) -> Self;
    fn from_join(error: tokio::task::JoinError) -> Self;
}

impl FromFileStoreError for TtlStoreError {
    fn from_file_store(error: FileStoreError) -> Self {
        match error {
            FileStoreError::StorageLimitExceeded => Self::StorageLimitExceeded,
            FileStoreError::Io(error) => Self::Other(error.to_string()),
            FileStoreError::Corrupt(message) => Self::Other(message),
        }
    }

    fn from_join(error: tokio::task::JoinError) -> Self {
        Self::Other(error.to_string())
    }
}

impl FromFileStoreError for StoreError {
    fn from_file_store(error: FileStoreError) -> Self {
        match error {
            FileStoreError::StorageLimitExceeded => {
                Self::Other("storage limit exceeded".to_owned())
            }
            FileStoreError::Io(error) => Self::Other(error.to_string()),
            FileStoreError::Corrupt(message) => Self::Other(message),
        }
    }

    fn from_join(error: tokio::task::JoinError) -> Self {
        Self::Other(error.to_string())
    }
}

async fn blocking<T, E, F>(operation: F) -> std::result::Result<T, E>
where
    E: FromFileStoreError,
    F: FnOnce() -> std::result::Result<T, FileStoreError> + Send + 'static,
    T: Send + 'static,
{
    match spawn_blocking(operation).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => Err(E::from_file_store(error)),
        Err(error) => Err(E::from_join(error)),
    }
}
