use iced::advanced::{Layout, Shell, Widget, layout, mouse, overlay, renderer, widget};
use iced::task::Handle;
use iced::widget::{
    Id, Text, button, container, mouse_area, pick_list, row, space, stack, text, tooltip,
};
use iced::{Center, Color, Element, Event, Length, Rectangle, Renderer, Size, Task, Theme, Vector};
use nero_extensions::Tracker;
use nero_extensions::types::{Entry, WatchStatus};
use rust_i18n::t;

use crate::components::styles;
use crate::components::typography::{self, TextExt};
use crate::error::{Error, Result};
use crate::extensions::LoadedExtension;
use crate::fetch::Fetch;
use crate::icons;
use crate::screens::tracker::{WATCH_STATUSES, watch_status_label};
use crate::theme::PALETTE;

pub struct Tracking {
    extension: LoadedExtension,
    series_id: String,
    entry: Fetch<Option<Entry>>,
    load_id: Id,
    loading: Option<Handle>,
    updating: Option<Id>,
    hovered_score: Option<u8>,
    error: Option<Error>,
}

#[derive(Clone)]
pub enum Message {
    Retry,
    Loaded(Id, Result<Option<Entry>>),
    StatusSelected(WatchStatus),
    ProgressChanged(u32),
    ScoreHovered(Option<u8>),
    ScoreChanged(Option<u8>),
    Updated(Id, Result<Option<Entry>>),
}

#[derive(Debug, Clone, Copy)]
pub struct Progress {
    pub watched: u32,
    pub editable: bool,
}

impl Tracking {
    pub fn new(extension: LoadedExtension, series_id: String) -> (Self, Task<Message>) {
        let mut tracking = Self {
            extension,
            series_id,
            entry: Fetch::Loading,
            load_id: Id::unique(),
            loading: None,
            updating: None,
            hovered_score: None,
            error: None,
        };
        let task = tracking.load();

        (tracking, task)
    }

    fn load(&mut self) -> Task<Message> {
        self.load_id = Id::unique();
        self.entry = Fetch::Loading;
        let id = self.load_id.clone();
        let extension = self.extension.extension.clone();
        let series_id = self.series_id.clone();
        let task = Task::perform(
            async move {
                extension
                    .get_entry(&series_id)
                    .await
                    .map_err(|error| Error::extension("load tracked series", error))
            },
            move |result| Message::Loaded(id.clone(), result),
        );
        let (task, handle) = task.abortable();
        self.loading = Some(handle.abort_on_drop());

        task
    }

    pub fn progress(&self) -> Option<Progress> {
        let entry = self.entry.loaded()?;
        Some(Progress {
            watched: entry.as_ref().map_or(0, |entry| entry.details.progress),
            editable: self.updating.is_none(),
        })
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Retry => {
                if matches!(self.entry, Fetch::Failed(_)) && self.updating.is_none() {
                    return self.load();
                }
            }
            Message::Loaded(id, result) => {
                if self.load_id == id {
                    self.entry = result.into();
                    self.loading = None;
                }
            }
            Message::StatusSelected(status) => {
                let Some(entry) = self.entry.loaded() else {
                    return Task::none();
                };
                if self.updating.is_some() {
                    return Task::none();
                }

                let remove = entry.as_ref().is_some_and(|entry| entry.status == status);
                let details = entry
                    .as_ref()
                    .map(|entry| entry.details.clone())
                    .unwrap_or_default();
                let id = Id::unique();
                let extension = self.extension.extension.clone();
                let series_id = self.series_id.clone();
                self.updating = Some(id.clone());
                self.error = None;

                return Task::perform(
                    async move {
                        if remove {
                            extension
                                .remove_entry(&series_id)
                                .await
                                .map(|()| None)
                                .map_err(|error| Error::extension("remove tracked series", error))
                        } else {
                            extension
                                .save_entry(&series_id, status, details)
                                .await
                                .map(Some)
                                .map_err(|error| Error::extension("save tracked series", error))
                        }
                    },
                    move |result| Message::Updated(id.clone(), result),
                );
            }
            Message::ProgressChanged(progress) => {
                let Some(entry) = self.entry.loaded() else {
                    return Task::none();
                };
                if self.updating.is_some() {
                    return Task::none();
                }

                let current_progress = entry.as_ref().map_or(0, |entry| entry.details.progress);
                if entry.is_some() && current_progress == progress {
                    return Task::none();
                }
                if entry.is_none() && progress == 0 {
                    return Task::none();
                }

                let status = entry
                    .as_ref()
                    .map_or(WatchStatus::Watching, |entry| entry.status);
                let mut details = entry
                    .as_ref()
                    .map(|entry| entry.details.clone())
                    .unwrap_or_default();
                details.progress = progress;
                let id = Id::unique();
                let extension = self.extension.extension.clone();
                let series_id = self.series_id.clone();
                self.updating = Some(id.clone());
                self.error = None;

                return Task::perform(
                    async move {
                        extension
                            .save_entry(&series_id, status, details)
                            .await
                            .map(Some)
                            .map_err(|error| Error::extension("save tracked series", error))
                    },
                    move |result| Message::Updated(id.clone(), result),
                );
            }
            Message::ScoreHovered(score) => {
                self.hovered_score = score;
            }
            Message::ScoreChanged(score) => {
                let Some(Some(entry)) = self.entry.loaded() else {
                    return Task::none();
                };
                if self.updating.is_some() || entry.details.score == score {
                    return Task::none();
                }

                let status = entry.status;
                let mut details = entry.details.clone();
                details.score = score;
                let id = Id::unique();
                let extension = self.extension.extension.clone();
                let series_id = self.series_id.clone();
                self.updating = Some(id.clone());
                self.hovered_score = None;
                self.error = None;

                return Task::perform(
                    async move {
                        extension
                            .save_entry(&series_id, status, details)
                            .await
                            .map(Some)
                            .map_err(|error| Error::extension("save tracked series", error))
                    },
                    move |result| Message::Updated(id.clone(), result),
                );
            }
            Message::Updated(id, result) => {
                if self.updating.as_ref() == Some(&id) {
                    self.updating = None;
                    match result {
                        Ok(entry) => self.entry = Fetch::Loaded(entry),
                        Err(error) => self.error = Some(error),
                    }
                }
            }
        }

        Task::none()
    }

    pub fn view(&self) -> Element<'_, Message> {
        let saved = self.entry.loaded().and_then(Option::as_ref);
        let control = if self.entry.loaded().is_some() && self.updating.is_none() {
            Element::new(BookmarkPicker::new(saved.map(|entry| entry.status)))
        } else {
            button(bookmark_icon(saved.is_some()))
                .on_press_maybe(matches!(self.entry, Fetch::Failed(_)).then_some(Message::Retry))
                .padding(10)
                .style(styles::outline_button)
                .into()
        };

        let error = match &self.entry {
            Fetch::Failed(error) => Some(error),
            _ => self.error.as_ref(),
        };

        match error {
            Some(error) => {
                let message = if matches!(self.entry, Fetch::Failed(_)) {
                    format!("{error}\n{}", t!("tracker.retry"))
                } else {
                    error.to_string()
                };

                tooltip(control, text(message).label(), tooltip::Position::Bottom).into()
            }
            None => control,
        }
    }

    pub fn score_view(&self) -> Option<Element<'_, Message>> {
        let entry = self.entry.loaded()?.as_ref()?;
        let saved_score = entry.details.score;
        let display_score = self.hovered_score.or(saved_score);
        let editable = self.updating.is_none();

        let star_color = Color::from_rgb8(245, 158, 11);
        let mut stars = row![].spacing(2).align_y(Center);

        for i in 0..5u8 {
            let half_value = i * 20 + 10;
            let full_value = (i + 1) * 20;
            let score = display_score.unwrap_or(0);

            let icon: Element<'_, Message> = if score >= full_value {
                icons::star().size(18).color(star_color).into()
            } else if score >= half_value {
                stack![
                    icons::star().size(18).color(PALETTE.border),
                    icons::star_half().size(18).color(star_color),
                ]
                .into()
            } else {
                icons::star().size(18).color(PALETTE.border).into()
            };

            let star: Element<'_, Message> = if editable {
                let half_target = if saved_score == Some(half_value) {
                    None
                } else {
                    Some(half_value)
                };
                let full_target = if saved_score == Some(full_value) {
                    None
                } else {
                    Some(full_value)
                };

                let left = mouse_area(space().width(9).height(18))
                    .on_enter(Message::ScoreHovered(Some(half_value)))
                    .on_press(Message::ScoreChanged(half_target))
                    .interaction(mouse::Interaction::Pointer);
                let right = mouse_area(space().width(9).height(18))
                    .on_enter(Message::ScoreHovered(Some(full_value)))
                    .on_press(Message::ScoreChanged(full_target))
                    .interaction(mouse::Interaction::Pointer);

                stack![icon, row![left, right]].into()
            } else {
                icon
            };

            stars = stars.push(star);
        }

        let stars_area = mouse_area(stars).on_exit(Message::ScoreHovered(None));

        let label = display_score.map(|score| {
            let formatted = if score.is_multiple_of(10) {
                format!("{:.1}", f32::from(score) / 20.0)
            } else {
                format!("{score}/100")
            };
            text(formatted).label().color(PALETTE.text_muted)
        });

        Some(row![stars_area, label].spacing(8).align_y(Center).into())
    }
}

fn bookmark_icon(saved: bool) -> Text<'static> {
    let icon = if saved {
        icons::bookmark_check()
    } else {
        icons::bookmark()
    };

    icon.size(20).color(PALETTE.text_control)
}

// Keep the bookmark-sized trigger while letting the native pick list measure
// its menu from the status labels. Iced otherwise gives both the same width.
struct BookmarkPicker<'a> {
    picker: Element<'a, Message>,
    icon: Element<'a, Message>,
}

impl BookmarkPicker<'static> {
    fn new(status: Option<WatchStatus>) -> Self {
        Self {
            picker: pick_list(status, WATCH_STATUSES, |status| {
                watch_status_label(*status).to_string()
            })
            .on_select(Message::StatusSelected)
            .text_size(typography::LABEL)
            .padding(10)
            .handle(pick_list::Handle::None)
            .style(|theme, status| {
                let status = match status {
                    pick_list::Status::Hovered | pick_list::Status::Opened { .. } => {
                        button::Status::Hovered
                    }
                    pick_list::Status::Disabled => button::Status::Disabled,
                    pick_list::Status::Active => button::Status::Active,
                };
                let style = styles::outline_button(theme, status);

                pick_list::Style {
                    text_color: Color::TRANSPARENT,
                    placeholder_color: Color::TRANSPARENT,
                    handle_color: Color::TRANSPARENT,
                    background: style.background.unwrap_or(Color::TRANSPARENT.into()),
                    border: style.border,
                }
            })
            .into(),
            icon: container(bookmark_icon(status.is_some()))
                .padding(10)
                .into(),
        }
    }
}

impl Widget<Message, Theme, Renderer> for BookmarkPicker<'_> {
    fn diff(&mut self, tree: &mut widget::Tree) {
        tree.diff_children(&mut [self.picker.as_widget_mut(), self.icon.as_widget_mut()]);
    }

    fn size(&self) -> Size<Length> {
        self.icon.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut widget::Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let icon = self
            .icon
            .as_widget_mut()
            .layout(&mut tree.children[1], renderer, limits);
        let menu = self
            .picker
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        let size = icon.size();
        let menu = layout::Node::new(Size::new(menu.size().width.max(size.width), size.height));

        layout::Node::with_children(size, vec![icon, menu])
    }

    fn update(
        &mut self,
        tree: &mut widget::Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.picker.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &widget::Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.picker.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &widget::Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.picker.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
        self.icon.as_widget().draw(
            &tree.children[1],
            renderer,
            theme,
            style,
            layout.children().next().unwrap(),
            cursor,
            viewport,
        );
    }

    fn overlay<'a>(
        &'a mut self,
        tree: &'a mut widget::Tree,
        layout: Layout<'a>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'a, Message, Theme, Renderer>> {
        self.picker.as_widget_mut().overlay(
            &mut tree.children[0],
            layout.children().nth(1).unwrap(),
            renderer,
            viewport,
            translation,
        )
    }
}
