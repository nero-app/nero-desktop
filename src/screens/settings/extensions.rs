use std::path::PathBuf;
use std::sync::Arc;

use iced::task::Handle;
use iced::widget::{button, column, container, row, text, text_input, toggler};
use iced::{Center, Element, Fill, Task};
use rust_i18n::t;

use crate::components::dialog::overlay;
use crate::components::divider;
use crate::components::styles;
use crate::components::typography::{self, TextExt};
use crate::error::{Error, Result};
use crate::extensions::{
    CacheLimit, ExtensionId, ExtensionMetadata, ExtensionSource, Options, Registry,
};
use crate::fetch::Fetch;
use crate::icons;
use crate::picker;
use crate::preferences::{ExtensionRuntimePreferences, PreferenceAction};
use crate::theme::PALETTE;
use crate::widgets::extension;

use super::Action;

struct LoadForm {
    source: ExtensionSource,
    bytes: Arc<[u8]>,
    metadata: Fetch<Arc<ExtensionMetadata>>,
    cache_dir: PathBuf,
    max_cache_size: u64,
    max_storage_size: u64,
    problem: Option<Error>,
    operation: Option<Handle>,
}

struct UrlForm {
    url: String,
    headers: Vec<(String, String)>,
    problem: Option<Error>,
    operation: Option<Handle>,
}

enum Dialog {
    None,
    Info(ExtensionId),
    Load(Box<LoadForm>),
    Url(UrlForm),
}

pub struct Extensions {
    registry: Arc<Registry>,
    dialog: Dialog,
    max_memory_mb: String,
}

#[derive(Debug, Clone)]
pub enum Message {
    MetadataLoaded(Result<Arc<ExtensionMetadata>>),
    Pick,
    Picked(Option<PathBuf>),
    OpenUrlDialog,
    UrlChanged(String),
    AddUrlHeader,
    UrlHeaderNameChanged(usize, String),
    UrlHeaderValueChanged(usize, String),
    RemoveUrlHeader(usize),
    ConfirmUrl,
    SourceReady(Result<(ExtensionSource, Arc<[u8]>)>),
    MaxCacheSizeChanged(u64),
    MaxStorageSizeChanged(u64),
    ConfirmLoad,
    LoadFinished(Result<()>),
    Open(ExtensionId),
    Reload(ExtensionId),
    ReloadFinished(Result<ExtensionId>),
    ClearCache(ExtensionId),
    CacheCleared(Result<()>),
    ClearData(ExtensionId),
    DataCleared(Result<()>),
    Unload(ExtensionId),
    MaxMemoryChanged(String),
    ApplyMaxMemory,
    ToggleCompilationCache(bool),
    CloseDialog,
}

impl Extensions {
    pub fn new(registry: Arc<Registry>, runtime: ExtensionRuntimePreferences) -> Self {
        Self {
            registry,
            dialog: Dialog::None,
            max_memory_mb: runtime
                .max_memory_mb
                .map_or_else(|| String::from("0"), |mb| mb.to_string()),
        }
    }

    pub fn update(
        &mut self,
        message: Message,
        runtime: ExtensionRuntimePreferences,
    ) -> Action<Message> {
        match message {
            Message::MetadataLoaded(result) => {
                if let Dialog::Load(form) = &mut self.dialog {
                    form.operation = None;
                    form.metadata = result.into();
                }
                Action::None
            }
            Message::Pick => Action::run(Task::perform(picker::extension(), Message::Picked)),
            Message::Picked(Some(file_path)) => Action::run(Task::perform(
                read_extension_file(file_path),
                Message::SourceReady,
            )),
            Message::Picked(None) => Action::None,
            Message::OpenUrlDialog => {
                self.dialog = Dialog::Url(UrlForm {
                    url: String::new(),
                    headers: Vec::new(),
                    problem: None,
                    operation: None,
                });
                Action::None
            }
            Message::UrlChanged(url) => {
                if let Dialog::Url(form) = &mut self.dialog {
                    form.url = url;
                    form.problem = None;
                }
                Action::None
            }
            Message::AddUrlHeader => {
                if let Dialog::Url(form) = &mut self.dialog {
                    form.headers.push((String::new(), String::new()));
                    form.problem = None;
                }
                Action::None
            }
            Message::UrlHeaderNameChanged(index, name) => {
                if let Dialog::Url(form) = &mut self.dialog {
                    if let Some(header) = form.headers.get_mut(index) {
                        header.0 = name;
                        form.problem = None;
                    }
                }
                Action::None
            }
            Message::UrlHeaderValueChanged(index, value) => {
                if let Dialog::Url(form) = &mut self.dialog {
                    if let Some(header) = form.headers.get_mut(index) {
                        header.1 = value;
                        form.problem = None;
                    }
                }
                Action::None
            }
            Message::RemoveUrlHeader(index) => {
                if let Dialog::Url(form) = &mut self.dialog {
                    if index < form.headers.len() {
                        form.headers.remove(index);
                        form.problem = None;
                    }
                }
                Action::None
            }
            Message::ConfirmUrl => {
                let Dialog::Url(form) = &mut self.dialog else {
                    return Action::None;
                };
                if form.operation.is_some() {
                    return Action::None;
                }
                let raw = form.url.trim().to_string();
                let url = match url::Url::parse(&raw) {
                    Ok(url) if matches!(url.scheme(), "http" | "https") => url,
                    _ => {
                        form.problem = Some(Error::Url(format!("invalid URL: {raw}")));
                        return Action::None;
                    }
                };
                let mut headers = reqwest::header::HeaderMap::new();
                for (raw_name, raw_value) in &form.headers {
                    let name = raw_name.trim();
                    let value = raw_value.trim();
                    if name.is_empty() && value.is_empty() {
                        continue;
                    }
                    let Ok(header_name) = reqwest::header::HeaderName::from_bytes(name.as_bytes())
                    else {
                        form.problem = Some(Error::Url(format!("invalid header name: {name}")));
                        return Action::None;
                    };
                    let Ok(header_value) = reqwest::header::HeaderValue::from_str(value) else {
                        form.problem = Some(Error::Url(format!("invalid header value for {name}")));
                        return Action::None;
                    };
                    headers.append(header_name, header_value);
                }
                form.problem = None;
                let (download, handle) =
                    Task::perform(download_extension(url, headers), Message::SourceReady)
                        .abortable();
                form.operation = Some(handle.abort_on_drop());
                Action::run(download)
            }
            Message::SourceReady(Ok((source, bytes))) => {
                let Options {
                    cache_dir,
                    max_cache_size,
                    max_storage_size,
                    ..
                } = Options::default();
                let inspect =
                    Task::perform(Registry::inspect(bytes.clone()), Message::MetadataLoaded);
                let (inspect, handle) = inspect.abortable();

                self.dialog = Dialog::Load(Box::new(LoadForm {
                    source,
                    bytes,
                    metadata: Fetch::Loading,
                    cache_dir,
                    max_cache_size: max_cache_size.map_or(0, CacheLimit::megabytes),
                    max_storage_size: max_storage_size.map_or(0, CacheLimit::megabytes),
                    problem: None,
                    operation: Some(handle.abort_on_drop()),
                }));

                Action::run(inspect)
            }
            Message::SourceReady(Err(error)) => {
                if let Dialog::Url(form) = &mut self.dialog {
                    form.operation = None;
                    form.problem = Some(error);
                } else {
                    tracing::error!(%error, "failed to read extension");
                }
                Action::None
            }
            Message::MaxCacheSizeChanged(input) => {
                if let Dialog::Load(form) = &mut self.dialog {
                    form.max_cache_size = input;
                    form.problem = None;
                }
                Action::None
            }
            Message::MaxStorageSizeChanged(input) => {
                if let Dialog::Load(form) = &mut self.dialog {
                    form.max_storage_size = input;
                    form.problem = None;
                }
                Action::None
            }
            Message::ConfirmLoad => {
                let Dialog::Load(form) = &mut self.dialog else {
                    return Action::None;
                };
                if form.operation.is_some() {
                    return Action::None;
                }

                let max_cache_size = (form.max_cache_size > 0)
                    .then(|| CacheLimit::from_megabytes(form.max_cache_size));
                let max_storage_size = (form.max_storage_size > 0)
                    .then(|| CacheLimit::from_megabytes(form.max_storage_size));

                form.problem = None;

                let options = Options {
                    cache_dir: form.cache_dir.clone(),
                    max_cache_size,
                    max_storage_size,
                    ..Options::default()
                };

                let registry = self.registry.clone();
                let source = form.source.clone();
                let bytes = form.bytes.clone();

                let load = Task::perform(
                    async move { registry.add(source, bytes, options).await.map(|_| ()) },
                    Message::LoadFinished,
                );
                let (load, handle) = load.abortable();
                form.operation = Some(handle.abort_on_drop());

                Action::run(load)
            }
            Message::LoadFinished(Ok(())) => {
                self.dialog = Dialog::None;
                Action::Emit(super::Output::ExtensionsChanged)
            }
            Message::LoadFinished(Err(error)) => {
                if let Dialog::Load(form) = &mut self.dialog {
                    form.operation = None;
                    form.problem = Some(error);
                }
                Action::None
            }
            Message::Open(id) => {
                self.dialog = Dialog::Info(id);
                Action::None
            }
            Message::Reload(id) => {
                let Some(extension) = self.registry.get(&id) else {
                    return Action::None;
                };
                let registry = self.registry.clone();
                let source = extension.source.clone();
                let options = extension.options.clone();
                Action::run(Task::perform(
                    async move {
                        let (_, bytes) = match &source {
                            ExtensionSource::File(path) => {
                                read_extension_file(path.clone()).await?
                            }
                            ExtensionSource::Url { url, headers } => {
                                download_extension(url.clone(), (**headers).clone()).await?
                            }
                        };
                        let reloaded = registry.reload(&id, source, bytes, options).await?;
                        Ok(reloaded.id)
                    },
                    Message::ReloadFinished,
                ))
            }
            Message::ReloadFinished(Ok(id)) => {
                if matches!(self.dialog, Dialog::Info(_)) {
                    self.dialog = Dialog::Info(id);
                }
                Action::Emit(super::Output::ExtensionsChanged)
            }
            Message::ReloadFinished(Err(error)) => {
                tracing::error!(%error, "failed to reload extension");
                Action::None
            }
            Message::ClearCache(id) => {
                let Some(extension) = self.registry.get(&id) else {
                    return Action::None;
                };
                Action::run(Task::perform(
                    async move { extension.clear_cache().await },
                    Message::CacheCleared,
                ))
            }
            Message::CacheCleared(Ok(())) => Action::None,
            Message::CacheCleared(Err(error)) => {
                tracing::error!(%error, "failed to clear extension cache");
                Action::None
            }
            Message::ClearData(id) => {
                let Some(extension) = self.registry.get(&id) else {
                    return Action::None;
                };
                Action::run(Task::perform(
                    async move { extension.clear_data().await },
                    Message::DataCleared,
                ))
            }
            Message::DataCleared(Ok(())) => Action::None,
            Message::DataCleared(Err(error)) => {
                tracing::error!(%error, "failed to clear extension data");
                Action::None
            }
            Message::Unload(id) => {
                if self.registry.remove(&id).is_none() {
                    tracing::warn!(%id, "asked to unload an extension that is not loaded");
                    return Action::None;
                }
                Action::Emit(super::Output::ExtensionsChanged)
            }
            Message::MaxMemoryChanged(value) => {
                if value.chars().all(|c| c.is_ascii_digit()) {
                    self.max_memory_mb = value;
                }
                Action::None
            }
            Message::ApplyMaxMemory => {
                let max_memory_mb = self
                    .max_memory_mb
                    .trim()
                    .parse::<u64>()
                    .ok()
                    .filter(|&mb| mb > 0);
                Action::emit(super::Output::Preference(
                    PreferenceAction::ExtensionRuntime(ExtensionRuntimePreferences {
                        max_memory_mb,
                        ..runtime
                    }),
                ))
            }
            Message::ToggleCompilationCache(enabled) => Action::emit(super::Output::Preference(
                PreferenceAction::ExtensionRuntime(ExtensionRuntimePreferences {
                    compilation_cache: enabled,
                    ..runtime
                }),
            )),
            Message::CloseDialog => {
                self.dialog = Dialog::None;
                Action::None
            }
        }
    }

    pub fn overlay(&self) -> Option<Element<'_, Message>> {
        let dialog = match &self.dialog {
            Dialog::None => return None,
            Dialog::Info(id) => {
                let extension = self.registry.get(id)?;

                Element::from(extension::info_dialog(
                    &extension,
                    Some(Message::Reload(id.clone())),
                    Some(Message::ClearCache(id.clone())),
                    Some(Message::ClearData(id.clone())),
                    Message::CloseDialog,
                ))
            }
            Dialog::Load(form) => load_dialog(form),
            Dialog::Url(form) => url_dialog(form),
        };

        Some(overlay(dialog, Message::CloseDialog))
    }

    pub fn view(&self, runtime: ExtensionRuntimePreferences) -> Element<'_, Message> {
        let extensions = self.registry.values();
        let content = if extensions.is_empty() {
            Element::from(
                row![
                    icons::blocks().size(24).color(PALETTE.border),
                    text(t!("settings.extensions.status_idle"))
                        .body()
                        .color(PALETTE.text_muted),
                ]
                .align_y(Center)
                .spacing(8),
            )
        } else {
            Element::from(
                column(extensions.iter().map(|extension| {
                    extension::card(
                        extension,
                        Message::Open(extension.id.clone()),
                        Message::Unload(extension.id.clone()),
                    )
                }))
                .spacing(4),
            )
        };

        let parsed_mb = self
            .max_memory_mb
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|&mb| mb > 0);
        let apply_memory = (parsed_mb != runtime.max_memory_mb).then(|| {
            button(text(t!("settings.app.torrent.apply")).label())
                .on_press(Message::ApplyMaxMemory)
                .style(styles::outline_button)
        });

        let memory_row = row![
            column![
                text(t!("settings.extensions.runtime_memory_label")).section(),
                text(t!("settings.extensions.runtime_memory_description"))
                    .label()
                    .color(PALETTE.text_muted),
            ]
            .spacing(4)
            .width(Fill),
            text_input("0", &self.max_memory_mb)
                .on_input(Message::MaxMemoryChanged)
                .on_submit(Message::ApplyMaxMemory)
                .size(typography::LABEL)
                .padding([8, 12])
                .width(120)
                .style(styles::text_field),
            apply_memory,
        ]
        .align_y(Center)
        .spacing(12);

        let cache_row = row![
            column![
                text(t!("settings.extensions.runtime_cache_label")).section(),
                text(t!("settings.extensions.runtime_cache_description"))
                    .label()
                    .color(PALETTE.text_muted),
            ]
            .spacing(4)
            .width(Fill),
            toggler(runtime.compilation_cache)
                .on_toggle(Message::ToggleCompilationCache)
                .size(24.0)
                .style(styles::toggle),
        ]
        .align_y(Center)
        .spacing(16);

        column![
            row![
                text(t!("settings.extensions.loaded_label"))
                    .section()
                    .width(Fill),
                button(text(t!("settings.extensions.load_url")).label())
                    .on_press(Message::OpenUrlDialog)
                    .style(styles::outline_button),
                button(text(t!("settings.extensions.load")).label())
                    .on_press(Message::Pick)
                    .style(styles::outline_button)
            ]
            .align_y(Center)
            .spacing(8),
            divider(),
            content,
            divider(),
            memory_row,
            divider(),
            cache_row,
        ]
        .spacing(16)
        .into()
    }
}

fn url_dialog(form: &UrlForm) -> Element<'_, Message> {
    let busy = form.operation.is_some();
    let placeholder = match t!("settings.extensions.load_url_placeholder") {
        std::borrow::Cow::Borrowed(text) => text,
        std::borrow::Cow::Owned(_) => "https://...",
    };

    let input = text_input(placeholder, &form.url)
        .on_input(Message::UrlChanged)
        .on_submit(Message::ConfirmUrl)
        .padding([8, 12])
        .style(styles::text_field);

    let header_rows = form.headers.iter().enumerate().fold(
        column![].spacing(8),
        |col, (index, (name, value))| {
            let name_placeholder = match t!("settings.extensions.load_url_header_name") {
                std::borrow::Cow::Borrowed(text) => text,
                std::borrow::Cow::Owned(_) => "Header",
            };
            let value_placeholder = match t!("settings.extensions.load_url_header_value") {
                std::borrow::Cow::Borrowed(text) => text,
                std::borrow::Cow::Owned(_) => "Value",
            };
            col.push(
                row![
                    text_input(name_placeholder, name)
                        .on_input(move |v| Message::UrlHeaderNameChanged(index, v))
                        .padding([6, 10])
                        .width(iced::FillPortion(2))
                        .style(styles::text_field),
                    text_input(value_placeholder, value)
                        .on_input(move |v| Message::UrlHeaderValueChanged(index, v))
                        .padding([6, 10])
                        .width(iced::FillPortion(3))
                        .style(styles::text_field),
                    button(crate::icons::x().size(14).color(PALETTE.text))
                        .padding(6)
                        .style(styles::bare_button)
                        .on_press(Message::RemoveUrlHeader(index)),
                ]
                .spacing(6)
                .align_y(iced::Alignment::Center),
            )
        },
    );

    let headers_list: Element<'_, Message> = if form.headers.is_empty() {
        column![].into()
    } else if form.headers.len() > 4 {
        iced::widget::scrollable(header_rows)
            .height(168)
            .direction(crate::components::layout::vertical_scroll())
            .style(styles::thin_scrollable)
            .into()
    } else {
        header_rows.into()
    };

    let headers_section = column![
        row![
            text(t!("settings.extensions.load_url_headers")).hint(),
            iced::widget::space::horizontal(),
            button(text(t!("settings.extensions.load_url_add_header")).hint())
                .padding([4, 8])
                .style(styles::outline_button)
                .on_press_maybe((!busy).then_some(Message::AddUrlHeader)),
        ]
        .align_y(iced::Alignment::Center),
        headers_list,
    ]
    .spacing(8);

    let problem = form.problem.as_ref().map(|error| {
        text(error.to_string())
            .caption()
            .color(iced::Color::from_rgb(0.80, 0.18, 0.18))
    });

    let confirm_label = if busy {
        t!("settings.extensions.downloading")
    } else {
        t!("common.continue")
    };

    let actions = row![
        button(text(t!("common.cancel")).label())
            .on_press(Message::CloseDialog)
            .style(styles::outline_button),
        button(text(confirm_label).label())
            .on_press_maybe((!busy && !form.url.trim().is_empty()).then_some(Message::ConfirmUrl))
            .style(styles::primary_button),
    ]
    .spacing(8);

    container(
        column![
            text(t!("settings.extensions.load_url_title")).section(),
            input,
            headers_section,
            problem,
            container(actions).align_right(Fill),
        ]
        .spacing(16),
    )
    .width(460)
    .padding(24)
    .style(|_| container::Style {
        background: Some(PALETTE.surface.into()),
        border: iced::border::rounded(12).width(1).color(PALETTE.border),
        ..container::Style::default()
    })
    .into()
}

async fn read_extension_file(file_path: PathBuf) -> Result<(ExtensionSource, Arc<[u8]>)> {
    let canonical = tokio::fs::canonicalize(&file_path)
        .await
        .map_err(|error| Error::storage("resolve extension path", error))?;
    let bytes = tokio::fs::read(&canonical)
        .await
        .map_err(|error| Error::storage("read extension file", error))?;

    Ok((ExtensionSource::File(canonical), Arc::from(bytes)))
}

async fn download_extension(
    url: url::Url,
    headers: reqwest::header::HeaderMap,
) -> Result<(ExtensionSource, Arc<[u8]>)> {
    let response = reqwest::Client::new()
        .get(url.as_str())
        .headers(headers.clone())
        .send()
        .await
        .map_err(|error| Error::http("downloading extension", error))?
        .error_for_status()
        .map_err(|error| Error::http("downloading extension", error))?;

    let bytes = response
        .bytes()
        .await
        .map_err(|error| Error::http("reading extension download", error))?;

    Ok((
        ExtensionSource::Url {
            url,
            headers: Arc::new(headers),
        },
        Arc::from(bytes.as_ref()),
    ))
}

fn load_dialog(form: &LoadForm) -> Element<'_, Message> {
    let hint = match &form.problem {
        Some(problem) => text(problem.to_string()).hint().color(PALETTE.text),
        None => text(t!(
            "settings.extensions.options.max_cache_size_hint",
            max = CacheLimit::MAX.to_string()
        ))
        .hint(),
    };

    let size_field = column![
        text_input("", form.max_cache_size.to_string())
            .on_input(move |value| {
                Message::MaxCacheSizeChanged(
                    value
                        .parse()
                        .ok()
                        .filter(|value| *value <= CacheLimit::MAX.megabytes())
                        .unwrap_or(form.max_cache_size),
                )
            })
            .size(typography::LABEL)
            .padding([8, 12])
            .style(styles::text_field)
            .width(Fill),
        hint,
    ]
    .spacing(4)
    .into();

    let title = match form
        .metadata
        .loaded()
        .and_then(|metadata| metadata.name.clone())
    {
        Some(title) => text::Fragment::Owned(title),
        None => t!("settings.extensions.meta.fallback_title"),
    };

    let panel = match &form.metadata {
        Fetch::Loading => container(text(t!("common.loading")).body())
            .center(Fill)
            .into(),
        Fetch::Failed(error) => container(text(error.to_string()).body())
            .center(Fill)
            .into(),
        Fetch::Loaded(metadata) => extension::meta_panel(&form.source, metadata.as_ref()),
    };

    let storage_size_field = text_input("", form.max_storage_size.to_string())
        .on_input(move |value| {
            Message::MaxStorageSizeChanged(
                value
                    .parse()
                    .ok()
                    .filter(|value| *value <= CacheLimit::MAX.megabytes())
                    .unwrap_or(form.max_storage_size),
            )
        })
        .size(typography::LABEL)
        .padding([8, 12])
        .style(styles::text_field)
        .width(Fill)
        .into();

    extension::load_dialog(
        title,
        panel,
        text_input(
            t!("settings.extensions.options.cache_dir_placeholder"),
            form.cache_dir.to_string_lossy(),
        )
        .size(typography::LABEL)
        .padding([8, 12])
        .style(styles::text_field)
        .into(),
        size_field,
        storage_size_field,
        (form.operation.is_none() && form.metadata.loaded().is_some())
            .then_some(Message::ConfirmLoad),
        Message::CloseDialog,
    )
    .into()
}
