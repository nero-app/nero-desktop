mod episodes;
mod related;
mod tracking;

use iced::widget::operation;
use iced::widget::scrollable::{AbsoluteOffset, Viewport};
use iced::widget::{Id, button, column, container, row, scrollable, text};
use iced::{Center, Element, Fill, Length, Task};
use nero_extensions::Extractor;
use nero_extensions::types::Series as SeriesData;
use rust_i18n::t;
use std::path::Path;

use crate::components::dialog::overlay;
use crate::components::image::cover;
use crate::components::layout::{media_layout, scroll_padding, vertical_scroll};
use crate::components::styles;
use crate::components::tabs::tabs;
use crate::components::typography::{self, TextExt};
use crate::error::{Error, Result};
use crate::extensions::LoadedExtension;
use crate::fetch::Fetch;
use crate::icons;
use crate::images::Images;
use crate::player::Playback;
use crate::screens::Action;
use crate::theme::PALETTE;
use crate::widgets::extension;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Episodes,
    Related,
}

impl Tab {
    const ALL: [Tab; 2] = [Tab::Episodes, Tab::Related];

    fn label(self) -> text::Fragment<'static> {
        match self {
            Tab::Episodes => t!("media.episodes"),
            Tab::Related => t!("media.more_like_this"),
        }
    }
}

pub struct Series {
    extension: LoadedExtension,
    images: Images,
    tab: Tab,
    series: Fetch<SeriesData>,
    episodes: episodes::Episodes,
    related: related::Related,
    tracking: Option<tracking::Tracking>,
    showing_extension: bool,
    scroll_offset: AbsoluteOffset,
}

#[derive(Clone)]
pub enum Message {
    SeriesLoaded(Result<SeriesData>),
    ImageLoaded,
    Episodes(episodes::Message),
    Related(related::Message),
    Tracking(tracking::Message),
    PlayFirst,
    ExtensionClicked,
    CloseDialog,
    TabSelected(Tab),
    Scrolled(Viewport),
}

impl Message {
    pub fn starts_playback(&self) -> bool {
        matches!(
            self,
            Self::Episodes(
                episodes::Message::VideoSelected(_) | episodes::Message::PlayerStarted(Ok(()))
            )
        )
    }
}

impl Series {
    pub fn new(
        playback: Playback,
        images: Images,
        extension: LoadedExtension,
        series: nero_extensions::types::Series,
    ) -> (Self, Task<Message>) {
        let series_id = series.id.clone();
        let (episodes, load_episodes) =
            episodes::Episodes::new(playback, images.clone(), extension.clone(), series);

        let related = related::Related::new(images.clone(), extension.clone(), series_id.clone());

        let (tracking, load_tracking) = if extension.extension.supports_tracker() {
            let (tracking, task) = tracking::Tracking::new(extension.clone(), series_id.clone());
            (Some(tracking), task.map(Message::Tracking))
        } else {
            (None, Task::none())
        };
        let load_series = {
            let extension = extension.extension.clone();

            Task::perform(
                async move {
                    extension
                        .get_series_info(&series_id)
                        .await
                        .map_err(|error| Error::extension("load series information", error))
                },
                Message::SeriesLoaded,
            )
        };

        let screen = Self {
            extension,
            images,
            tab: Tab::Episodes,
            series: Fetch::Loading,
            episodes,
            related,
            tracking,
            showing_extension: false,
            scroll_offset: AbsoluteOffset::default(),
        };

        (
            screen,
            Task::batch([
                operation::scroll_to(Id::new("series-content"), AbsoluteOffset { x: 0.0, y: 0.0 }),
                load_series,
                load_episodes.map(Message::Episodes),
                load_tracking,
            ]),
        )
    }

    pub fn update(&mut self, message: Message, player_path: Option<&Path>) -> Action<Message> {
        match message {
            Message::SeriesLoaded(result) => {
                if let Ok(series) = &result {
                    self.episodes.set_series(series.clone());
                }
                let load_image = result
                    .as_ref()
                    .ok()
                    .and_then(|series| series.poster_resource.clone())
                    .map(|resource| self.images.load(resource, Message::ImageLoaded))
                    .unwrap_or_else(Task::none);
                self.series = result.into();
                Action::run(load_image)
            }
            Message::ImageLoaded => Action::None,
            Message::Tracking(message) => match &mut self.tracking {
                Some(tracking) => Action::run(tracking.update(message).map(Message::Tracking)),
                None => Action::None,
            },
            Message::Episodes(episodes::Message::ToggleWatched(progress)) => {
                match &mut self.tracking {
                    Some(tracking) => Action::run(
                        tracking
                            .update(tracking::Message::ProgressChanged(progress))
                            .map(Message::Tracking),
                    ),
                    None => Action::None,
                }
            }
            Message::Episodes(message) => {
                let scroll_task = match &message {
                    episodes::Message::Selected(_) => Some(operation::scroll_to(
                        Id::new("series-content"),
                        AbsoluteOffset { x: 0.0, y: 0.0 },
                    )),
                    episodes::Message::Back | episodes::Message::VideoSelected(_) => Some(
                        operation::scroll_to(Id::new("series-content"), self.scroll_offset),
                    ),
                    _ => None,
                };
                let action = self
                    .episodes
                    .update(message, player_path)
                    .map(Message::Episodes);
                match (action, scroll_task) {
                    (Action::None, Some(task)) => Action::run(task),
                    (Action::Run(existing), Some(task)) => {
                        Action::run(Task::batch([existing, task]))
                    }
                    (action, _) => action,
                }
            }
            Message::Related(message) => self.related.update(message).map(Message::Related),
            Message::PlayFirst => {
                let action = self
                    .episodes
                    .play_first(player_path.is_some())
                    .map(Message::Episodes);
                let scroll_task = operation::scroll_to(
                    Id::new("series-content"),
                    AbsoluteOffset { x: 0.0, y: 0.0 },
                );
                match action {
                    Action::None => Action::run(scroll_task),
                    Action::Run(existing) => Action::run(Task::batch([existing, scroll_task])),
                    other => other,
                }
            }
            Message::ExtensionClicked => {
                self.showing_extension = true;
                Action::None
            }
            Message::CloseDialog => {
                self.showing_extension = false;
                Action::None
            }
            Message::Scrolled(viewport) => {
                if self.episodes.selected_view(true).is_none() {
                    self.scroll_offset = viewport.absolute_offset();
                }
                Action::None
            }
            Message::TabSelected(tab) => {
                self.tab = tab;
                if tab == Tab::Related {
                    Action::run(self.related.ensure_loaded().map(Message::Related))
                } else {
                    Action::None
                }
            }
        }
    }

    pub fn view(&self, has_player: bool, blur_unwatched_thumbnails: bool) -> Element<'_, Message> {
        let poster = self
            .series
            .loaded()
            .and_then(|series| series.poster_resource.as_ref())
            .and_then(|resource| self.images.handle(resource));
        let media = cover(poster, 8.0, 72.0);
        media_layout(media, self.content(has_player, blur_unwatched_thumbnails)).into()
    }

    pub fn overlay(&self) -> Option<Element<'_, Message>> {
        if self.showing_extension {
            return Some(overlay(
                extension::info_dialog(&self.extension, None, None, None, Message::CloseDialog),
                Message::CloseDialog,
            ));
        }

        None
    }

    fn content(&self, has_player: bool, blur_unwatched_thumbnails: bool) -> Element<'_, Message> {
        let body = match self.episodes.selected_view(has_player) {
            Some(selected) => container(selected.map(Message::Episodes))
                .padding(scroll_padding())
                .into(),
            None => self.series_body(blur_unwatched_thumbnails),
        };

        scrollable(body)
            .id(Id::new("series-content"))
            .direction(vertical_scroll())
            .style(styles::thin_scrollable)
            .on_scroll(Message::Scrolled)
            .width(Fill)
            .height(Fill)
            .into()
    }

    fn series_body(&self, blur_unwatched_thumbnails: bool) -> Element<'_, Message> {
        let series = match &self.series {
            Fetch::Loading => return text(t!("common.loading")).body().into(),
            Fetch::Failed(error) => return text(error.to_string()).body().into(),
            Fetch::Loaded(series) => series,
        };

        let tab_content = match self.tab {
            Tab::Episodes => {
                let progress = self
                    .tracking
                    .as_ref()
                    .and_then(tracking::Tracking::progress);
                self.episodes
                    .view(progress, blur_unwatched_thumbnails)
                    .map(Message::Episodes)
            }
            Tab::Related => self.related.view().map(Message::Related),
        };

        column![
            self.header(series),
            tabs(Tab::ALL, self.tab, Tab::label, Message::TabSelected),
            tab_content,
        ]
        .spacing(16)
        .padding(scroll_padding())
        .into()
    }

    fn header<'a>(&'a self, series: &'a SeriesData) -> Element<'a, Message> {
        let title = text(&series.titles.canonical).title().truncate();
        let extension = self.extension.id.as_ref();

        let score = self
            .tracking
            .as_ref()
            .and_then(tracking::Tracking::score_view)
            .map(|element| element.map(Message::Tracking));

        let subtitle = container(
            row![
                text(series.r#type.as_deref().unwrap_or_default()).label(),
                text("·").label(),
                button(text(extension).label().wrapping(text::Wrapping::None))
                    .on_press(Message::ExtensionClicked)
                    .padding(0)
                    .style(styles::link_button),
                score.is_some().then(|| text("·").label()),
                score,
            ]
            .spacing(6)
            .align_y(Center),
        )
        .width(Fill)
        .clip(true);

        let play = button(
            container(
                row![
                    icons::play().size(24).color(PALETTE.on_accent),
                    text(t!("media.start_watching")).body(),
                ]
                .spacing(8)
                .align_y(Center),
            )
            .center_x(Fill),
        )
        .on_press(Message::PlayFirst)
        .padding(10)
        .width(Fill)
        .style(styles::primary_button);

        let save = match &self.tracking {
            Some(tracking) => tracking.view().map(Message::Tracking),
            None => button(icons::bookmark().size(20).color(PALETTE.text_control))
                .padding(10)
                .style(styles::outline_button)
                .into(),
        };

        let share = button(icons::share().size(20).color(PALETTE.text_control))
            .padding(10)
            .style(styles::outline_button);

        let thumbs_up = button(icons::thumbs_up().size(20).color(PALETTE.text_control))
            .padding(10)
            .style(styles::outline_button);

        let synopsis = text(series.synopsis.as_deref().unwrap_or_default())
            .body()
            .line_height(typography::LINE_HEIGHT)
            .width(Fill)
            .height(Length::Fixed(
                typography::BODY * typography::LINE_HEIGHT * 4.0,
            ))
            .wrapping(text::Wrapping::WordOrGlyph)
            .ellipsis(text::Ellipsis::End);

        column![
            title,
            subtitle,
            synopsis,
            row![play, save, share, thumbs_up]
                .spacing(16)
                .align_y(Center),
        ]
        .spacing(16)
        .into()
    }
}
