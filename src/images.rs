use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use blake3::{Hash, Hasher};
use iced::widget::{image, sensor};
use iced::{Element, Pixels, Task};
use nero_extensions::types::MediaResource;
use reqwest::Client;
use reqwest::header::CACHE_CONTROL;
use tokio::sync::Semaphore;

use crate::error::{Error, Result};
use crate::file_store::FileStore;

const DEFAULT_TTL_MS: u32 = 7 * 24 * 60 * 60 * 1000;
const MAX_TTL_MS: u32 = 30 * 24 * 60 * 60 * 1000;
const MAX_CONCURRENT_LOADS: usize = 6;
const SENSOR_ANTICIPATE_PX: f32 = 200.0;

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

    async fn get_decoded(&self, hash: Hash) -> Option<image::Handle> {
        let store = self.store.clone();
        let key = hash.to_hex().to_string();

        match tokio::task::spawn_blocking(move || {
            store.get(&key).map(|opt| opt.map(decode_to_handle))
        })
        .await
        {
            Ok(Ok(handle)) => handle,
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

    async fn insert_and_decode(
        &self,
        hash: Hash,
        bytes: Vec<u8>,
        ttl_ms: Option<u32>,
    ) -> image::Handle {
        let store = self.store.clone();
        let key = hash.to_hex().to_string();
        match tokio::task::spawn_blocking(move || {
            let handle = decode_to_handle(bytes.clone());
            if let Some(ttl_ms) = ttl_ms
                && let Err(error) = store.set(&key, bytes, Some(ttl_ms))
            {
                tracing::warn!(%error, "failed to write image to disk cache");
            }
            handle
        })
        .await
        {
            Ok(handle) => handle,
            Err(error) => {
                tracing::warn!(%error, "image decode task failed");
                image::Handle::from_bytes(Vec::new())
            }
        }
    }
}

#[derive(Clone)]
pub struct Images {
    client: Client,
    cache: DiskCache,
    entries: Arc<Mutex<HashMap<Hash, Entry>>>,
    permits: Arc<Semaphore>,
}

struct Entry {
    refs: usize,
    state: EntryState,
}

enum EntryState {
    Loading,
    Loaded {
        handle: image::Handle,
        blurred: Option<image::Handle>,
    },
    Failed,
}

pub fn observed<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    resource: Option<&MediaResource>,
    on_show: impl Fn(MediaResource) -> Message + 'a,
    on_hide: impl Fn(MediaResource) -> Message + 'a,
) -> Element<'a, Message> {
    let Some(resource) = resource else {
        return content.into();
    };
    let Some(key) = hash(resource) else {
        return content.into();
    };
    let show_resource = resource.clone();
    let hide_message = on_hide(resource.clone());

    sensor(content)
        .key(key)
        .anticipate(Pixels(SENSOR_ANTICIPATE_PX))
        .on_show(move |_| on_show(show_resource.clone()))
        .on_hide(hide_message)
        .into()
}

impl Images {
    pub async fn new(client: Client, cache_dir: PathBuf, max_bytes: Option<u64>) -> Result<Self> {
        Ok(Self {
            client,
            cache: DiskCache::new(cache_dir, max_bytes).await?,
            entries: Arc::new(Mutex::new(HashMap::new())),
            permits: Arc::new(Semaphore::new(MAX_CONCURRENT_LOADS)),
        })
    }

    pub fn set_max_cache_size(&self, max_bytes: Option<u64>) {
        self.cache.set_max_bytes(max_bytes);
    }

    pub fn clear_memory(&self) {
        self.entries
            .lock()
            .expect("image cache lock poisoned")
            .clear();
    }

    pub async fn clear_cache(&self) -> Result<()> {
        self.cache.clear().await?;
        self.clear_memory();
        Ok(())
    }

    pub fn load<Message>(&self, resource: MediaResource, loaded: Message) -> Task<Message>
    where
        Message: Clone + Send + 'static,
    {
        self.acquire(resource, loaded)
    }

    pub fn acquire<Message>(&self, resource: MediaResource, loaded: Message) -> Task<Message>
    where
        Message: Clone + Send + 'static,
    {
        match self.start(resource) {
            Some(task) => task.map(move |_| loaded.clone()),
            None => Task::none(),
        }
    }

    pub fn release(&self, resource: &MediaResource) {
        let Some(hash) = hash(resource) else {
            return;
        };
        let mut entries = self.entries.lock().expect("image cache lock poisoned");
        if let Some(entry) = entries.get_mut(&hash) {
            entry.refs = entry.refs.saturating_sub(1);
            if entry.refs == 0 {
                entries.remove(&hash);
            }
        }
    }

    pub fn handle(&self, resource: &MediaResource) -> Option<image::Handle> {
        let hash = hash(resource)?;
        let entries = self.entries.lock().expect("image cache lock poisoned");

        match entries.get(&hash) {
            Some(Entry {
                state: EntryState::Loaded { handle, .. },
                ..
            }) => Some(handle.clone()),
            _ => None,
        }
    }

    pub fn blurred_handle(&self, resource: &MediaResource) -> Option<image::Handle> {
        let hash = hash(resource)?;
        let mut entries = self.entries.lock().expect("image cache lock poisoned");

        match entries.get_mut(&hash) {
            Some(Entry {
                state: EntryState::Loaded { handle, blurred },
                ..
            }) => {
                let blurred = blurred.get_or_insert_with(|| blur_handle(handle));
                Some(blurred.clone())
            }
            _ => None,
        }
    }

    fn start(&self, resource: MediaResource) -> Option<Task<()>> {
        let hash = hash(&resource)?;

        {
            let mut entries = self.entries.lock().expect("image cache lock poisoned");

            if let Some(entry) = entries.get_mut(&hash) {
                entry.refs = entry.refs.saturating_add(1);
                return None;
            }

            entries.insert(
                hash,
                Entry {
                    refs: 1,
                    state: EntryState::Loading,
                },
            );
        }

        let client = self.client.clone();
        let cache = self.cache.clone();
        let entries = self.entries.clone();
        let permits = self.permits.clone();
        let task = Task::perform(
            async move {
                let Ok(_permit) = permits.acquire_owned().await else {
                    return;
                };
                // Skip loading if the card already left the viewport while queued.
                if !entries
                    .lock()
                    .expect("image cache lock poisoned")
                    .contains_key(&hash)
                {
                    return;
                }
                let state = match load_image(&client, &cache, resource, hash).await {
                    Ok(handle) => EntryState::Loaded {
                        handle,
                        blurred: None,
                    },
                    Err(error) => {
                        tracing::warn!(%hash, %error, "failed to load image");
                        EntryState::Failed
                    }
                };

                let mut entries = entries.lock().expect("image cache lock poisoned");
                if let Some(entry) = entries.get_mut(&hash) {
                    entry.state = state;
                }
            },
            |_| (),
        );

        Some(task)
    }
}

fn decode_to_handle(bytes: Vec<u8>) -> image::Handle {
    match ::image::load_from_memory(&bytes) {
        Ok(img) => {
            let rgba = img.into_rgba8();
            let (width, height) = rgba.dimensions();
            image::Handle::from_rgba(width, height, rgba.into_raw())
        }
        Err(_) => image::Handle::from_bytes(bytes),
    }
}

fn blur_handle(handle: &image::Handle) -> image::Handle {
    let image::Handle::Rgba {
        width,
        height,
        pixels,
        ..
    } = handle
    else {
        return handle.clone();
    };

    let Some(img) =
        ::image::ImageBuffer::<::image::Rgba<u8>, _>::from_raw(*width, *height, pixels.as_ref())
    else {
        return handle.clone();
    };

    let (bw, bh) = if *width >= *height {
        let bh = (u64::from(*height) * 64 / u64::from(*width).max(1)).max(1) as u32;
        (64, bh)
    } else {
        let bw = (u64::from(*width) * 64 / u64::from(*height).max(1)).max(1) as u32;
        (bw, 64)
    };

    let small = ::image::imageops::resize(&img, bw, bh, ::image::imageops::FilterType::Triangle);
    let blurred = ::image::imageops::fast_blur(&small, 3.0);
    image::Handle::from_rgba(bw, bh, blurred.into_raw())
}

async fn load_image(
    client: &Client,
    cache: &DiskCache,
    resource: MediaResource,
    hash: Hash,
) -> Result<image::Handle> {
    if let Some(handle) = cache.get_decoded(hash).await {
        return Ok(handle);
    }

    let (bytes, ttl_ms) = fetch(client, resource).await?;
    Ok(cache.insert_and_decode(hash, bytes, ttl_ms).await)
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
