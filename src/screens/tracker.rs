use iced::task::Handle;
use iced::widget::{button, column, container, grid, radio, scrollable, sensor, space, text, Id};
use iced::{padding, Element, Fill, Task};
use nero_extensions::types::{EntriesPage, WatchStatus};
use nero_extensions::Tracker as TrackerApi;
use rust_i18n::t;

use crate::components::layout::sidebar_layout;
use crate::components::styles;
use crate::components::typography::{self, TextExt};
use crate::error::{Error, Result};
use crate::extensions::{ExtensionId, LoadedExtension, Registry};
use crate::fetch::Fetch;
use crate::images::Images;
use crate::pagination::LOAD_MORE_MARGIN;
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

#[derive(Default)]
struct TrackedEntries {
    data: Fetch<EntriesPage>,
    loading_more: bool,
    error: Option<Error>,
}

impl TrackedEntries {
    fn is_loading(&self) -> bool {
        self.loading_more || matches!(self.data, Fetch::Loading)
    }

    fn can_load_more(&self) -> bool {
        !self.is_loading()
            && self.error.is_none()
            && self.data.loaded().is_some_and(|page| page.cursor.is_some())
    }

    fn start_loading_more(&mut self) -> Option<String> {
        if !self.can_load_more() {
            return None;
        }

        let cursor = self.data.loaded()?.cursor.clone()?;
        self.loading_more = true;
        Some(cursor)
    }

    fn error(&self) -> Option<&Error> {
        match &self.data {
            Fetch::Failed(error) => Some(error),
            _ => self.error.as_ref(),
        }
    }

    fn retry(&mut self) -> Option<Option<String>> {
        self.error()?;
        self.error = None;

        if matches!(self.data, Fetch::Failed(_)) {
            self.data = Fetch::Loading;
            Some(None)
        } else {
            self.start_loading_more().map(Some)
        }
    }

    fn loaded(&mut self, result: Result<EntriesPage>) {
        let was_loading_more = self.loading_more;
        self.loading_more = false;

        match (&mut self.data, result) {
            (Fetch::Loaded(current), Ok(next)) if was_loading_more => {
                current.items.extend(next.items);
                current.cursor = next.cursor;
            }
            (Fetch::Loaded(_), Err(error)) if was_loading_more => self.error = Some(error),
            (_, result) => self.data = result.into(),
        }
    }
}

struct ExtensionTracker {
    extension: LoadedExtension,
    entries: TrackedEntries,
    task: Option<Handle>,
}

impl ExtensionTracker {
    fn new(extension: LoadedExtension) -> Self {
        Self {
            extension,
            entries: TrackedEntries::default(),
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
    ImagesLoaded,
    Open(LoadedExtension, String),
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
            extension.entries = TrackedEntries::default();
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

                let images = self.images.load_all(
                    result
                        .iter()
                        .flat_map(|page| page.items.iter())
                        .filter_map(|entry| entry.series.poster_resource.clone()),
                    Message::ImagesLoaded,
                );
                extension.task = None;
                extension.entries.loaded(result);

                Action::run(images)
            }
            Message::Open(extension, series_id) => Action::Navigate(Route::Series {
                extension,
                series_id,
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
                    .data
                    .loaded()
                    .into_iter()
                    .flat_map(|page| page.items.iter())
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
        let item_count = self
            .extensions
            .iter()
            .filter_map(|extension| extension.entries.data.loaded())
            .map(|page| page.items.len())
            .sum::<usize>();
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
                    button(text(t!("tracker.retry")).label())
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
                series_card(
                    series,
                    series
                        .poster_resource
                        .as_ref()
                        .and_then(|resource| self.images.handle(resource)),
                    Message::Open(extension.clone(), series.id.clone()),
                )
            }))
            .columns(4)
            .spacing(SERIES_GRID_SPACING)
            .height(SERIES_CARD_RATIO);
            scrollable(column![cards, footer, errors].spacing(8))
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
            .padding(padding::right(32).bottom(32).left(16));

        scrollable(panel).width(Fill).height(Fill).into()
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
