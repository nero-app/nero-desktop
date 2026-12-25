use iced::task::Handle;
use iced::widget::{button, column, container, grid, radio, scrollable, sensor, space, text, Id};
use iced::{Element, Fill, Task};
use nero_extensions::types::{EntriesPage, WatchStatus};
use nero_extensions::Tracker as TrackerApi;
use rust_i18n::t;

use crate::components::layout::{scroll_padding, sidebar_layout, vertical_scroll};
use crate::components::styles;
use crate::components::typography::{self, TextExt};
use crate::error::{Error, Result};
use crate::extensions::{ExtensionId, LoadedExtension, Registry};
use crate::images::{self, Images};
use crate::pagination::{Paginated, LOAD_MORE_MARGIN};
use crate::screens::{Action, Route};
use crate::theme::PALETTE;
use crate::widgets::card::{series_card, SERIES_CARD_RATIO, SERIES_GRID_SPACING};
use crate::widgets::extension;

pub(super) const WATCH_STATUSES: [WatchStatus; 5] = [
    WatchStatus::Watching,
    WatchStatus::Completed,
    WatchStatus::OnHold,
    WatchStatus::Dropped,
    WatchStatus::PlanToWatch,
];

struct ExtensionTracker {
    extension: LoadedExtension,
    entries: Paginated<EntriesPage>,
    task: Option<Handle>,
}

impl ExtensionTracker {
    fn new(extension: LoadedExtension) -> Self {
        Self {
            extension,
            entries: Paginated::default(),
            task: None,
        }
    }

    fn load(&mut self, status: WatchStatus, load_id: Id, cursor: Option<String>) -> Task<Message> {
        let extension = self.extension.extension.clone();
        let extension_id = self.extension.id.clone();
        let task = Task::perform(
            async move {
                extension
                    .list_entries(status, cursor.as_deref())
                    .await
                    .map_err(|error| Error::extension("list tracked series", error))
            },
            move |result| Message::EntriesLoaded(load_id.clone(), extension_id.clone(), result),
        );
        let (task, handle) = task.abortable();
        self.task = Some(handle.abort_on_drop());

        task
    }
}

pub struct Tracker {
    status: WatchStatus,
    load_id: Id,
    extensions: Vec<ExtensionTracker>,
    images: Images,
}

#[derive(Clone)]
pub enum Message {
    LoadMore(Id),
    Retry(Id, ExtensionId),
    StatusSelected(WatchStatus),
    EntriesLoaded(Id, ExtensionId, Result<EntriesPage>),
    ImageVisible(nero_extensions::types::MediaResource),
    ImageHidden(nero_extensions::types::MediaResource),
    ImagesLoaded,
    Open(LoadedExtension, Box<nero_extensions::types::Series>),
}

impl Tracker {
    pub fn new(extensions: &Registry, images: Images) -> (Self, Task<Message>) {
        let mut tracker = Self {
            status: WatchStatus::Watching,
            load_id: Id::unique(),
            extensions: extensions
                .values()
                .into_iter()
                .filter(|extension| extension.extension.supports_tracker())
                .map(ExtensionTracker::new)
                .collect(),
            images,
        };
        let task = tracker.load();

        (tracker, task)
    }

    fn load(&mut self) -> Task<Message> {
        self.load_id = Id::unique();
        Task::batch(self.extensions.iter_mut().map(|extension| {
            extension.entries.reset();
            extension.load(self.status, self.load_id.clone(), None)
        }))
    }

    pub fn update(&mut self, message: Message) -> Action<Message> {
        match message {
            Message::LoadMore(load_id) => {
                if load_id != self.load_id {
                    return Action::None;
                }

                Action::run(Task::batch(self.extensions.iter_mut().filter_map(
                    |extension| {
                        let cursor = extension.entries.start_loading_more()?;
                        Some(extension.load(self.status, self.load_id.clone(), Some(cursor)))
                    },
                )))
            }
            Message::Retry(load_id, extension_id) => {
                if load_id != self.load_id {
                    return Action::None;
                }
                let Some(extension) = self
                    .extensions
                    .iter_mut()
                    .find(|extension| extension.extension.id == extension_id)
                else {
                    return Action::None;
                };
                let Some(cursor) = extension.entries.retry() else {
                    return Action::None;
                };

                Action::run(extension.load(self.status, self.load_id.clone(), cursor))
            }
            Message::ImageVisible(resource) => {
                Action::run(self.images.acquire(resource, Message::ImagesLoaded))
            }
            Message::ImageHidden(resource) => {
                self.images.release(&resource);
                Action::None
            }
            Message::ImagesLoaded => Action::None,
            Message::StatusSelected(status) => {
                if status == self.status {
                    return Action::None;
                }

                self.status = status;
                Action::run(self.load())
            }
            Message::EntriesLoaded(load_id, extension_id, result) => {
                if load_id != self.load_id {
                    return Action::None;
                }
                let Some(extension) = self
                    .extensions
                    .iter_mut()
                    .find(|extension| extension.extension.id == extension_id)
                else {
                    return Action::None;
                };

                extension.task = None;
                extension.entries.loaded(result);

                Action::None
            }
            Message::Open(extension, series) => Action::Navigate(Route::Series {
                extension: Box::new(extension),
                series,
            }),
        }
    }

    pub fn view(&self) -> Element<'_, Message> {
        sidebar_layout(self.results_view(), self.sidebar()).into()
    }

    fn results_view(&self) -> Element<'_, Message> {
        if self.extensions.is_empty() {
            return container(text(t!("tracker.no_extensions")).body())
                .center(Fill)
                .into();
        }

        let entries = self
            .extensions
            .iter()
            .flat_map(|extension| {
                extension
                    .entries
                    .items()
                    .map(move |entry| (&extension.extension, &entry.series))
            })
            .collect::<Vec<_>>();
        let loading = self
            .extensions
            .iter()
            .any(|extension| extension.entries.is_loading());
        let can_load_more = self
            .extensions
            .iter()
            .any(|extension| extension.entries.can_load_more());
        let item_count = entries.len();
        let footer = (loading || can_load_more).then(|| {
            let content = if loading {
                Element::from(
                    container(
                        text(t!("common.loading"))
                            .label()
                            .color(PALETTE.text_muted)
                            .center()
                            .width(Fill),
                    )
                    .width(Fill)
                    .padding([8, 0]),
                )
            } else {
                Element::from(space().height(1))
            };
            let load_id = self.load_id.clone();

            sensor(content)
                .key((self.load_id.clone(), item_count, loading))
                .anticipate(LOAD_MORE_MARGIN)
                .on_show(move |_| Message::LoadMore(load_id.clone()))
        });
        let errors = column(self.extensions.iter().filter_map(|extension| {
            extension.entries.error().map(|error| {
                column![
                    text(format!(
                        "{}: {error}",
                        extension::title(&extension.extension)
                    ))
                    .body(),
                    button(text(t!("common.retry")).label())
                        .on_press(Message::Retry(
                            self.load_id.clone(),
                            extension.extension.id.clone(),
                        ))
                        .padding(10)
                        .style(styles::outline_button),
                ]
                .spacing(8)
                .into()
            })
        }))
        .spacing(8);

        let content: Element<'_, Message> = if entries.is_empty() {
            let message =
                (!loading && !can_load_more).then(|| text(t!("tracker.no_results")).body());

            container(column![message, footer, errors].spacing(8))
                .center(Fill)
                .into()
        } else {
            let cards = grid(entries.into_iter().map(|(extension, series)| {
                let card = series_card(
                    series,
                    series
                        .poster_resource
                        .as_ref()
                        .and_then(|resource| self.images.handle(resource)),
                    Message::Open(extension.clone(), Box::new(series.clone())),
                );
                images::observed(
                    card,
                    series.poster_resource.as_ref(),
                    Message::ImageVisible,
                    Message::ImageHidden,
                )
            }))
            .columns(4)
            .spacing(SERIES_GRID_SPACING)
            .height(SERIES_CARD_RATIO);
            scrollable(
                column![cards, footer, errors]
                    .spacing(8)
                    .padding(scroll_padding()),
            )
            .direction(vertical_scroll())
            .style(styles::thin_scrollable)
            .width(Fill)
            .height(Fill)
            .into()
        };

        content
    }

    fn sidebar(&self) -> Element<'_, Message> {
        let statuses = column(WATCH_STATUSES.into_iter().map(|status| {
            radio(
                watch_status_label(status),
                status,
                Some(self.status),
                Message::StatusSelected,
            )
            .size(18.0)
            .text_size(typography::LABEL)
            .into()
        }))
        .spacing(6);

        let panel = column![text(t!("tracker.status")).heading(), statuses,]
            .spacing(16)
            .padding(scroll_padding());

        scrollable(panel)
            .direction(vertical_scroll())
            .style(styles::thin_scrollable)
            .width(Fill)
            .height(Fill)
            .into()
    }
}

pub(super) fn watch_status_label(status: WatchStatus) -> text::Fragment<'static> {
    match status {
        WatchStatus::Watching => t!("tracker.statuses.watching"),
        WatchStatus::Completed => t!("tracker.statuses.completed"),
        WatchStatus::OnHold => t!("tracker.statuses.on_hold"),
        WatchStatus::Dropped => t!("tracker.statuses.dropped"),
        WatchStatus::PlanToWatch => t!("tracker.statuses.plan_to_watch"),
    }
}
