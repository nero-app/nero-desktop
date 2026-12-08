use std::path::{Path, PathBuf};

use iced::widget::{button, column, container, pick_list, row, text, text_input};
use iced::{Center, Element, Fill, Task};
use rust_i18n::t;

use crate::components::divider;
use crate::components::styles;
use crate::components::typography::{self, TextExt};
use crate::extensions::CacheLimit;
use crate::i18n::Language;
use crate::picker;
use crate::preferences::PreferenceAction;
use crate::theme::PALETTE;

use super::Action;

#[derive(Debug, Clone)]
pub enum Message {
    LanguageSelected(Language),
    PickPlayer,
    PlayerPicked(Option<PathBuf>),
    PlayerArgsChanged(String),
    ImageCacheLimitChanged(u64),
    ClearImageCache,
    OpenConsole,
}

pub fn update(message: Message) -> Action<Message> {
    match message {
        Message::LanguageSelected(language) => Action::emit(super::Output::Preference(
            PreferenceAction::Language(language),
        )),
        Message::PickPlayer => Action::run(Task::perform(picker::player(), Message::PlayerPicked)),
        Message::PlayerPicked(Some(path)) => Action::emit(super::Output::Preference(
            PreferenceAction::PlayerPath(path),
        )),
        Message::PlayerPicked(None) => Action::None,
        Message::PlayerArgsChanged(args) => Action::emit(super::Output::Preference(
            PreferenceAction::PlayerArgs(args),
        )),
        Message::ImageCacheLimitChanged(mb) => Action::emit(super::Output::Preference(
            PreferenceAction::ImageCacheLimit((mb > 0).then(|| CacheLimit::from_megabytes(mb))),
        )),
        Message::ClearImageCache => Action::emit(super::Output::ClearImageCache),
        Message::OpenConsole => Action::emit(super::Output::OpenLogs),
    }
}

pub fn view<'a>(
    language: Language,
    player_path: Option<&'a Path>,
    player_args: &'a str,
    image_cache_limit: Option<CacheLimit>,
) -> Element<'a, Message> {
    column![
        language_setting(language),
        divider(),
        player(player_path, player_args),
        divider(),
        image_cache(image_cache_limit),
        divider(),
        console(),
    ]
    .spacing(16)
    .into()
}

fn image_cache<'a>(limit: Option<CacheLimit>) -> Element<'a, Message> {
    let mb = limit.map_or(0, CacheLimit::megabytes);
    let hint = match limit {
        Some(limit) => text(limit.to_string()).hint(),
        None => text(t!(
            "settings.extensions.options.max_cache_size_hint",
            max = CacheLimit::MAX
        ))
        .hint(),
    };

    let size_input = text_input("", mb.to_string())
        .on_input(move |value| {
            let parsed = if value.is_empty() {
                0
            } else {
                value
                    .parse()
                    .ok()
                    .filter(|v| *v <= CacheLimit::MAX.megabytes())
                    .unwrap_or(mb)
            };
            Message::ImageCacheLimitChanged(parsed)
        })
        .size(typography::LABEL)
        .padding([8, 12])
        .width(120)
        .style(styles::text_field);

    let clear = button(text(t!("settings.app.cache.clear")).label())
        .on_press(Message::ClearImageCache)
        .style(styles::outline_button);

    column![
        row![
            column![
                text(t!("settings.app.cache.title")).section(),
                text(t!("settings.app.cache.description"))
                    .label()
                    .color(PALETTE.text_muted),
            ]
            .spacing(4)
            .width(Fill),
            size_input,
            clear,
        ]
        .align_y(Center)
        .spacing(12),
        hint,
    ]
    .spacing(6)
    .into()
}

fn console<'a>() -> Element<'a, Message> {
    row![
        column![
            text(t!("settings.app.console.title")).section(),
            text(t!("settings.app.console.description"))
                .label()
                .color(PALETTE.text_muted),
        ]
        .spacing(4)
        .width(Fill),
        button(text(t!("settings.app.console.open")).label())
            .on_press(Message::OpenConsole)
            .style(styles::outline_button),
    ]
    .align_y(Center)
    .spacing(16)
    .into()
}

fn language_setting<'a>(language: Language) -> Element<'a, Message> {
    let select = pick_list(Some(language), Language::ALL, ToString::to_string)
        .on_select(Message::LanguageSelected)
        .text_size(typography::LABEL)
        .padding([8, 12])
        .style(styles::select);

    row![
        column![
            text(t!("settings.app.language.title")).section(),
            text(t!("settings.app.language.description"))
                .label()
                .color(PALETTE.text_muted),
        ]
        .spacing(4)
        .width(Fill),
        select
    ]
    .align_y(Center)
    .spacing(16)
    .into()
}

fn player<'a>(player_path: Option<&'a Path>, player_args: &'a str) -> Element<'a, Message> {
    let path = match player_path {
        Some(path) => path.to_string_lossy(),
        None => t!("settings.app.player.not_selected"),
    };

    let change = button(text(t!("common.change")).label())
        .on_press(Message::PickPlayer)
        .style(styles::outline_button);

    let value = container(
        text(path)
            .body()
            .color(PALETTE.text_muted)
            .wrapping(text::Wrapping::None),
    )
    .width(Fill)
    .clip(true);

    let args = column![
        column![
            text(t!("settings.app.player.args_label")).heading(),
            text(t!("settings.app.player.args_description"))
                .label()
                .color(PALETTE.text_muted),
        ]
        .spacing(4),
        text_input("--fullscreen --ytdl=no", player_args)
            .on_input(Message::PlayerArgsChanged)
            .size(typography::LABEL)
            .padding([8, 12])
            .width(Fill)
            .style(styles::text_field),
    ]
    .spacing(8);

    column![
        column![
            text(t!("settings.app.player.title")).section(),
            text(t!("settings.app.player.description"))
                .label()
                .color(PALETTE.text_muted),
        ]
        .spacing(4),
        row![value, change].align_y(Center).spacing(16),
        args,
    ]
    .spacing(16)
    .into()
}
