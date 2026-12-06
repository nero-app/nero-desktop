use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use blake3::{Hash, Hasher};
use iced::widget::image;
use iced::Task;
use nero_extensions::types::MediaResource;
use reqwest::header::CACHE_CONTROL;
use reqwest::Client;

use crate::error::{Error, Result};
use crate::file_store::FileStore;

const DEFAULT_TTL_MS: u32 = 7 * 24 * 60 * 60 * 1000;
const MAX_TTL_MS: u32 = 30 * 24 * 60 * 60 * 1000;

#[derive(Clone)]
struct DiskCache {
    store: Arc<FileStore>,
}

impl DiskCache {
    async fn new(cache_dir: PathBuf, max_bytes: Option<u64>) -> Result<Self> {
        let store = tokio::task::spawn_blocking(move || {
            FileStore::new(cache_dir, max_bytes).map(FileStore::with_eviction)
        })
        .await
        .map_err(|error| Error::task("open image cache", error))?
        .map_err(|error| Error::storage("open image cache", error))?;

        Ok(Self {
            store: Arc::new(store),
        })
    }

    fn set_max_bytes(&self, max_bytes: Option<u64>) {
        self.store.set_max_bytes(max_bytes);
    }

    async fn clear(&self) -> Result<()> {
        let store = self.store.clone();
        tokio::task::spawn_blocking(move || store.clear())
            .await
            .map_err(|error| Error::task("clear image cache", error))?
            .map_err(|error| Error::storage("clear image cache", error))
    }

    async fn get(&self, hash: Hash) -> Option<Vec<u8>> {
        let store = self.store.clone();
        let key = hash.to_hex().to_string();

        match tokio::task::spawn_blocking(move || store.get(&key)).await {
            Ok(Ok(bytes)) => bytes,
            Ok(Err(error)) => {
                tracing::warn!(%error, "failed to read image from disk cache");
                None
            }
            Err(error) => {
                tracing::warn!(%error, "image disk cache task failed");
                None
            }
        }
    }

    async fn insert(&self, hash: Hash, bytes: Vec<u8>, ttl_ms: u32) {
        let store = self.store.clone();
        let key = hash.to_hex().to_string();
        let write = tokio::task::spawn_blocking(move || store.set(&key, bytes, Some(ttl_ms))).await;

        match write {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                tracing::warn!(%error, "failed to write image to disk cache");
            }
            Err(error) => {
                tracing::warn!(%error, "image disk cache task failed");
            }
        }
    }
}

#[derive(Clone)]
pub struct Images {
    client: Client,
    cache: DiskCache,
    entries: Arc<Mutex<HashMap<Hash, Entry>>>,
}

enum Entry {
    Loading,
    Loaded(image::Handle),
    Failed,
}

impl Images {
    pub async fn new(client: Client, cache_dir: PathBuf, max_bytes: Option<u64>) -> Result<Self> {
        Ok(Self {
            client,
            cache: DiskCache::new(cache_dir, max_bytes).await?,
            entries: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    pub fn set_max_cache_size(&self, max_bytes: Option<u64>) {
        self.cache.set_max_bytes(max_bytes);
    }

    pub async fn clear_cache(&self) -> Result<()> {
        self.cache.clear().await?;
        self.entries
            .lock()
            .expect("image cache lock poisoned")
            .clear();
        Ok(())
    }

    pub fn load<Message>(&self, resource: MediaResource, loaded: Message) -> Task<Message>
    where
        Message: Clone + Send + 'static,
    {
        self.load_all([resource], loaded)
    }

    pub fn load_all<Message>(
        &self,
        resources: impl IntoIterator<Item = MediaResource>,
        loaded: Message,
    ) -> Task<Message>
    where
        Message: Clone + Send + 'static,
    {
        Task::batch(resources.into_iter().filter_map(|resource| {
            self.start(resource).map(|task| {
                let loaded = loaded.clone();
                task.map(move |_| loaded.clone())
            })
        }))
    }

    pub fn handle(&self, resource: &MediaResource) -> Option<image::Handle> {
        let hash = hash(resource)?;
        let entries = self.entries.lock().expect("image cache lock poisoned");

        match entries.get(&hash) {
            Some(Entry::Loaded(handle)) => Some(handle.clone()),
            _ => None,
        }
    }

    fn start(&self, resource: MediaResource) -> Option<Task<()>> {
        let hash = hash(&resource)?;

        {
            let mut entries = self.entries.lock().expect("image cache lock poisoned");

            if entries.contains_key(&hash) {
                return None;
            }

            entries.insert(hash, Entry::Loading);
        }

        let client = self.client.clone();
        let cache = self.cache.clone();
        let entries = self.entries.clone();
        let task = Task::perform(
            async move {
                let entry = match load_image(&client, &cache, resource, hash).await {
                    Ok(handle) => Entry::Loaded(handle),
                    Err(error) => {
                        tracing::warn!(%hash, %error, "failed to load image");
                        Entry::Failed
                    }
                };

                entries
                    .lock()
                    .expect("image cache lock poisoned")
                    .insert(hash, entry);
            },
            |_| (),
        );

        Some(task)
    }
}

async fn load_image(
    client: &Client,
    cache: &DiskCache,
    resource: MediaResource,
    hash: Hash,
) -> Result<image::Handle> {
    if let Some(bytes) = cache.get(hash).await {
        return Ok(image::Handle::from_bytes(bytes));
    }

    let (bytes, ttl_ms) = fetch(client, resource).await?;
    if let Some(ttl_ms) = ttl_ms {
        cache.insert(hash, bytes.clone(), ttl_ms).await;
    }

    Ok(image::Handle::from_bytes(bytes))
}

async fn fetch(client: &Client, resource: MediaResource) -> Result<(Vec<u8>, Option<u32>)> {
    let MediaResource::HttpRequest(request) = resource else {
        return Err(Error::UnsupportedImageResource);
    };
    let (parts, body) = request.into_parts();
    let mut request = client
        .request(parts.method, parts.uri.to_string())
        .headers(parts.headers);

    if let Some(body) = body {
        request = request.body(body);
    }

    let response = request
        .send()
        .await
        .map_err(|error| Error::http("fetching an image", error))?
        .error_for_status()
        .map_err(|error| Error::http("fetching an image", error))?;
    let ttl_ms = parse_cache_ttl(response.headers());
    let bytes = response
        .bytes()
        .await
        .map_err(|error| Error::http("reading an image response", error))?
        .to_vec();
    Ok((bytes, ttl_ms))
}

fn parse_cache_ttl(headers: &reqwest::header::HeaderMap) -> Option<u32> {
    let directives = headers
        .get_all(CACHE_CONTROL)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|header| header.split(','))
        .map(str::trim);

    let mut max_age = None;
    for directive in directives {
        if directive.eq_ignore_ascii_case("no-store") {
            return None;
        }
        if let Some(ms) = parse_max_age(directive) {
            max_age = Some(ms);
        }
    }

    Some(max_age.unwrap_or(DEFAULT_TTL_MS))
}

fn parse_max_age(directive: &str) -> Option<u32> {
    let (name, value) = directive.split_once('=')?;
    if !name.trim().eq_ignore_ascii_case("max-age") {
        return None;
    }
    let seconds: u64 = value.trim().parse().ok()?;
    (seconds > 0).then(|| seconds.saturating_mul(1000).min(u64::from(MAX_TTL_MS)) as u32)
}

fn hash(resource: &MediaResource) -> Option<Hash> {
    let MediaResource::HttpRequest(request) = resource else {
        return None;
    };
    let method = request.method().as_str().as_bytes();
    let uri = request.uri().to_string();
    let version = format!("{:?}", request.version());
    let mut headers = request.headers().iter().collect::<Vec<_>>();
    headers.sort_unstable_by(|(left_name, left_value), (right_name, right_value)| {
        left_name
            .as_str()
            .cmp(right_name.as_str())
            .then_with(|| left_value.as_bytes().cmp(right_value.as_bytes()))
    });

    let mut hasher = Hasher::new();
    hasher.update(&(method.len() as u64).to_le_bytes());
    hasher.update(method);
    hasher.update(&(uri.len() as u64).to_le_bytes());
    hasher.update(uri.as_bytes());
    hasher.update(&(version.len() as u64).to_le_bytes());
    hasher.update(version.as_bytes());
    hasher.update(&(headers.len() as u64).to_le_bytes());

    for (name, value) in headers {
        hasher.update(&(name.as_str().len() as u64).to_le_bytes());
        hasher.update(name.as_str().as_bytes());
        hasher.update(&(value.as_bytes().len() as u64).to_le_bytes());
        hasher.update(value.as_bytes());
    }

    match request.body() {
        Some(body) => {
            hasher.update(&[1]);
            hasher.update(&(body.len() as u64).to_le_bytes());
            hasher.update(body);
        }
        None => {
            hasher.update(&[0]);
        }
    }

    Some(hasher.finalize())
}
