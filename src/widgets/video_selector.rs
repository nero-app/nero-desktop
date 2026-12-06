use iced::widget::{button, column, container, row, text};
use iced::{Center, Element, Fill};
use nero_extensions::types::{Episode, MediaResource, Video};
use rust_i18n::t;

use crate::components::styles;
use crate::components::typography::TextExt;
use crate::fetch::Fetch;
use crate::icons;
use crate::theme::PALETTE;
use crate::widgets::card::video_card;

pub fn view<'a, Message>(
    episode: &'a Episode,
    videos: &'a Fetch<Vec<Video>>,
    has_player: bool,
    on_select: impl Fn(MediaResource) -> Message + Clone + 'a,
    on_back: Message,
) -> Element<'a, Message>
where
    Message: Clone + 'static,
{
    let number = t!("media.episode_short", number = episode.number);
    let title = match &episode.title {
        Some(title) => format!("{number} · {title}"),
        None => number.into_owned(),
    };

    let back = button(icons::x().size(18).color(PALETTE.text_control))
        .padding(8)
        .style(styles::outline_button)
        .on_press(on_back);

    let header = row![back, text(title).title()].spacing(12).align_y(Center);

    let description = episode
        .description
        .as_deref()
        .filter(|description| !description.is_empty())
        .map(|description| {
            text(description)
                .body()
                .color(PALETTE.text_muted)
                .width(Fill)
        });

    let sources = if has_player {
        match videos {
            Fetch::Loading => Element::from(text(t!("common.loading")).body()),
            Fetch::Failed(error) => Element::from(
                text(error.to_string())
                    .body()
                    .width(Fill)
                    .wrapping(text::Wrapping::WordOrGlyph),
            ),
            Fetch::Loaded(videos) => Element::from(
                column(videos.iter().map(move |video| {
                    video_card(video, on_select.clone()(video.media_resource.clone()))
                }))
                .spacing(8)
                .width(Fill),
            ),
        }
    } else {
        Element::from(
            container(text(t!("media.player_not_configured")).body())
                .width(Fill)
                .padding([16, 0]),
        )
    };

    column![header, description, sources]
        .spacing(16)
        .width(Fill)
        .into()
}
