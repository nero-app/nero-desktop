use std::borrow::Cow;

use iced::widget::grid::Sizing;
use iced::widget::image;
use iced::widget::{button, column, container, hover, row, stack, text};
use iced::{alignment, border, Center, Color, Element, Fill};
use nero_extensions::types::{Episode, Series, Video};
use rust_i18n::t;

use crate::components::image::cover;
use crate::components::styles;
use crate::components::typography::TextExt;
use crate::icons;
use crate::theme::PALETTE;

const THUMBNAIL_RADIUS: f32 = 8.0;

const CAPTION_GAP: f32 = 4.0;

pub const EPISODE_GRID_SPACING: f32 = 4.0;

pub const SERIES_GRID_SPACING: f32 = 4.0;

pub const EPISODE_CARD_RATIO: Sizing = Sizing::AspectRatio(3.0 / 2.0);

pub const SERIES_CARD_RATIO: Sizing = Sizing::AspectRatio(2.0 / 3.2);

pub fn episode_card<'a, Message>(
    episode: &'a Episode,
    thumbnail: Option<image::Handle>,
    watched: Option<bool>,
    on_press: Message,
    on_toggle_watched: Option<Message>,
) -> Element<'a, Message>
where
    Message: Clone + 'static,
{
    let number = text(t!("media.episode_short", number = episode.number))
        .label()
        .color(Color::WHITE);

    let scrim = container(number).center(Fill).style(|_| container::Style {
        background: Some(PALETTE.media_scrim.into()),
        border: border::rounded(THUMBNAIL_RADIUS),
        ..container::Style::default()
    });

    let label = match &episode.title {
        Some(title) => Cow::Borrowed(title.as_str()),
        None => t!("media.episode", number = episode.number),
    };

    let card = button(
        column![
            hover(cover(thumbnail, THUMBNAIL_RADIUS, 28.0), scrim),
            text(label).caption()
        ]
        .spacing(CAPTION_GAP),
    )
    .on_press(on_press)
    .padding(0)
    .width(Fill)
    .height(Fill)
    .style(styles::bare_button);

    let Some(watched) = watched else {
        return card.into();
    };

    let icon = if watched {
        icons::bookmark_check()
    } else {
        icons::bookmark()
    };

    let corner_button = container(
        button(icon.size(14).color(Color::WHITE))
            .on_press_maybe(on_toggle_watched)
            .padding([5, 6])
            .style(move |_, status| {
                let bg = match (watched, status) {
                    (true, _) => PALETTE.media_scrim,
                    (false, button::Status::Hovered | button::Status::Pressed) => {
                        PALETTE.media_scrim
                    }
                    (false, _) => Color {
                        a: 0.35,
                        ..PALETTE.media_scrim
                    },
                };
                button::Style {
                    background: Some(bg.into()),
                    border: border::rounded(6.0),
                    ..button::Style::default()
                }
            }),
    )
    .width(Fill)
    .height(Fill)
    .padding(6)
    .align_x(alignment::Horizontal::Right)
    .align_y(alignment::Vertical::Top);

    stack![card, corner_button].into()
}

pub fn series_card<'a, Message>(
    series: &'a Series,
    poster: Option<image::Handle>,
    on_press: Message,
) -> Element<'a, Message>
where
    Message: Clone + 'static,
{
    let scrim = container(iced::widget::space())
        .width(Fill)
        .height(Fill)
        .style(|_| container::Style {
            background: Some(PALETTE.media_scrim.into()),
            border: border::rounded(THUMBNAIL_RADIUS),
            ..container::Style::default()
        });

    button(
        column![
            hover(cover(poster, THUMBNAIL_RADIUS, 28.0), scrim),
            text(&series.titles.canonical).caption()
        ]
        .spacing(CAPTION_GAP),
    )
    .on_press(on_press)
    .padding(0)
    .width(Fill)
    .height(Fill)
    .style(styles::bare_button)
    .into()
}

pub fn video_card<Message>(video: &Video, on_press: Message) -> Element<'_, Message>
where
    Message: Clone + 'static,
{
    let (width, height) = video.resolution;

    button(
        row![
            text(&video.server).body().width(Fill),
            text(format!("{width}x{height}")).hint(),
        ]
        .align_y(Center),
    )
    .on_press(on_press)
    .width(Fill)
    .padding([8, 12])
    .style(styles::outline_button)
    .into()
}
