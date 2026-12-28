use std::path::{Path, PathBuf};

use iced::widget::{button, column, container, pick_list, row, text, text_input, toggler};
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

pub struct App {
    player_args: String,
    image_cache_mb: String,
}

#[derive(Debug, Clone)]
pub enum Message {
    LanguageSelected(Language),
    PickPlayer,
    PlayerPicked(Option<PathBuf>),
    PlayerArgsChanged(String),
    ApplyPlayerArgs,
    ImageCacheLimitChanged(String),
    ApplyImageCacheLimit,
    ClearImageCache,
    ToggleBlurUnwatchedThumbnails(bool),
    OpenConsole,
}

impl App {
    pub fn new(player_args: &str, image_cache_limit: Option<CacheLimit>) -> Self {
        Self {
            player_args: player_args.to_owned(),
            image_cache_mb: image_cache_limit
                .map_or(0, CacheLimit::megabytes)
                .to_string(),
        }
    }

    pub fn update(&mut self, message: Message) -> Action<Message> {
        match message {
            Message::LanguageSelected(language) => Action::emit(super::Output::Preference(
                PreferenceAction::Language(language),
            )),
            Message::PickPlayer => {
                Action::run(Task::perform(picker::player(), Message::PlayerPicked))
            }
            Message::PlayerPicked(Some(path)) => Action::emit(super::Output::Preference(
                PreferenceAction::PlayerPath(path),
            )),
            Message::PlayerPicked(None) => Action::None,
            Message::PlayerArgsChanged(args) => {
                self.player_args = args;
                Action::None
            }
            Message::ApplyPlayerArgs => Action::emit(super::Output::Preference(
                PreferenceAction::PlayerArgs(self.player_args.clone()),
            )),
            Message::ImageCacheLimitChanged(value) => {
                if value.is_empty()
                    || value
                        .parse::<u64>()
                        .is_ok_and(|v| v <= CacheLimit::MAX.megabytes())
                {
                    self.image_cache_mb = value;
                }
                Action::None
            }
            Message::ApplyImageCacheLimit => {
                let mb = self.image_cache_mb.trim().parse::<u64>().unwrap_or(0);
                let limit = (mb > 0).then(|| CacheLimit::from_megabytes(mb));
                Action::emit(super::Output::Preference(
                    PreferenceAction::ImageCacheLimit(limit),
                ))
            }
            Message::ClearImageCache => Action::emit(super::Output::ClearImageCache),
            Message::ToggleBlurUnwatchedThumbnails(enabled) => Action::emit(
                super::Output::Preference(PreferenceAction::BlurUnwatchedThumbnails(enabled)),
            ),
            Message::OpenConsole => Action::emit(super::Output::OpenLogs),
        }
    }

    pub fn view<'a>(
        &'a self,
        language: Language,
        player_path: Option<&'a Path>,
        saved_player_args: &'a str,
        image_cache_limit: Option<CacheLimit>,
        blur_unwatched_thumbnails: bool,
    ) -> Element<'a, Message> {
        column![
            language_setting(language),
            divider(),
            spoilers(blur_unwatched_thumbnails),
            divider(),
            player(player_path, &self.player_args, saved_player_args),
            divider(),
            image_cache(&self.image_cache_mb, image_cache_limit),
            divider(),
            console(),
        ]
        .spacing(16)
        .into()
    }
}

fn spoilers<'a>(blur_unwatched_thumbnails: bool) -> Element<'a, Message> {
    row![
        column![
            text(t!("settings.app.spoilers.title")).section(),
            text(t!("settings.app.spoilers.description"))
                .label()
                .color(PALETTE.text_muted),
        ]
        .spacing(4)
        .width(Fill),
        toggler(blur_unwatched_thumbnails)
            .on_toggle(Message::ToggleBlurUnwatchedThumbnails)
            .size(24.0)
            .style(styles::toggle),
    ]
    .align_y(Center)
    .spacing(16)
    .into()
}

fn image_cache<'a>(draft_mb: &'a str, limit: Option<CacheLimit>) -> Element<'a, Message> {
    let saved_mb = limit.map_or(0, CacheLimit::megabytes);
    let parsed_mb = draft_mb.trim().parse::<u64>().unwrap_or(0);
    let hint = match limit {
        Some(limit) => text(limit.to_string()).hint(),
        None => text(t!(
            "settings.extensions.options.max_cache_size_hint",
            max = CacheLimit::MAX
        ))
        .hint(),
    };

    let size_input = text_input("0", draft_mb)
        .on_input(Message::ImageCacheLimitChanged)
        .on_submit(Message::ApplyImageCacheLimit)
        .size(typography::LABEL)
        .padding([8, 12])
        .width(120)
        .style(styles::text_field);

    let apply = (parsed_mb != saved_mb).then(|| {
        button(text(t!("settings.app.torrent.apply")).label())
            .on_press(Message::ApplyImageCacheLimit)
            .style(styles::outline_button)
    });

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
            apply,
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

fn player<'a>(
    player_path: Option<&'a Path>,
    player_args: &'a str,
    saved_player_args: &'a str,
) -> Element<'a, Message> {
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

    let apply = (player_args != saved_player_args).then(|| {
        button(text(t!("settings.app.torrent.apply")).label())
            .on_press(Message::ApplyPlayerArgs)
            .style(styles::outline_button)
    });

    let args = column![
        column![
            text(t!("settings.app.player.args_label")).heading(),
            text(t!("settings.app.player.args_description"))
                .label()
                .color(PALETTE.text_muted),
        ]
        .spacing(4),
        row![
            text_input("--fullscreen --ytdl=no", player_args)
                .on_input(Message::PlayerArgsChanged)
                .on_submit(Message::ApplyPlayerArgs)
                .size(typography::LABEL)
                .padding([8, 12])
                .width(Fill)
                .style(styles::text_field),
            apply,
        ]
        .align_y(Center)
        .spacing(8),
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
