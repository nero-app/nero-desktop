use std::borrow::Cow;
use std::path::{Path, PathBuf};

use iced::widget::{button, column, container, pick_list, row, text, text_input, toggler};
use iced::{Center, Element, Fill, Task};
use rust_i18n::t;

use crate::components::divider;
use crate::components::styles;
use crate::components::typography::{self, TextExt};
use crate::extensions::CacheLimit;
use crate::i18n::Language;
use crate::media::default_torrent_dir;
use crate::picker;
use crate::preferences::{
    PreferenceAction, TorrentPreferenceAction, TorrentPreferences, TorrentSelection,
};

use super::Action;
use crate::theme::PALETTE;

#[derive(Debug, Clone)]
pub enum TorrentMessage {
    Toggle(bool),
    SelectionChanged(TorrentSelection),
    ToggleOnDemand(bool),
    ToggleDeleteOnStop(bool),
    PickOutputFolder,
    OutputFolderPicked(Option<PathBuf>),
    ResetOutputFolder,
}

#[derive(Debug, Clone)]
pub enum Message {
    LanguageSelected(Language),
    PickPlayer,
    PlayerPicked(Option<PathBuf>),
    Torrent(TorrentMessage),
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
        Message::Torrent(message) => update_torrent(message),
        Message::ImageCacheLimitChanged(mb) => Action::emit(super::Output::Preference(
            PreferenceAction::ImageCacheLimit((mb > 0).then(|| CacheLimit::from_megabytes(mb))),
        )),
        Message::ClearImageCache => Action::emit(super::Output::ClearImageCache),
        Message::OpenConsole => Action::emit(super::Output::OpenLogs),
    }
}

fn update_torrent(message: TorrentMessage) -> Action<Message> {
    match message {
        TorrentMessage::Toggle(enabled) => Action::emit(super::Output::Preference(
            PreferenceAction::Torrent(TorrentPreferenceAction::Enabled(enabled)),
        )),
        TorrentMessage::SelectionChanged(selection) => Action::emit(super::Output::Preference(
            PreferenceAction::Torrent(TorrentPreferenceAction::Selection(selection)),
        )),
        TorrentMessage::ToggleOnDemand(enabled) => Action::emit(super::Output::Preference(
            PreferenceAction::Torrent(TorrentPreferenceAction::OnDemand(enabled)),
        )),
        TorrentMessage::ToggleDeleteOnStop(enabled) => Action::emit(super::Output::Preference(
            PreferenceAction::Torrent(TorrentPreferenceAction::DeleteOnStop(enabled)),
        )),
        TorrentMessage::PickOutputFolder => Action::run(Task::perform(picker::folder(), |folder| {
            Message::Torrent(TorrentMessage::OutputFolderPicked(folder))
        })),
        TorrentMessage::OutputFolderPicked(Some(folder)) => Action::emit(
            super::Output::Preference(PreferenceAction::Torrent(
                TorrentPreferenceAction::OutputFolder(Some(folder)),
            )),
        ),
        TorrentMessage::OutputFolderPicked(None) => Action::None,
        TorrentMessage::ResetOutputFolder => Action::emit(super::Output::Preference(
            PreferenceAction::Torrent(TorrentPreferenceAction::OutputFolder(None)),
        )),
    }
}

pub fn view<'a>(
    language: Language,
    player_path: Option<&'a Path>,
    torrent: &'a TorrentPreferences,
    image_cache_limit: Option<CacheLimit>,
) -> Element<'a, Message> {
    column![
        language_setting(language),
        divider(),
        player(player_path),
        divider(),
        torrents(torrent),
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

fn player(player_path: Option<&Path>) -> Element<'_, Message> {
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

    column![
        column![
            text(t!("settings.app.player.title")).section(),
            text(t!("settings.app.player.description"))
                .label()
                .color(PALETTE.text_muted),
        ]
        .spacing(4),
        row![value, change].align_y(Center).spacing(16)
    ]
    .spacing(16)
    .into()
}

fn torrents(preferences: &TorrentPreferences) -> Element<'_, Message> {
    let header = row![
        column![
            text(t!("settings.app.torrent.title")).section(),
            text(t!("settings.app.torrent.description"))
                .label()
                .color(PALETTE.text_muted),
        ]
        .spacing(4)
        .width(Fill),
        toggler(preferences.enabled)
            .on_toggle(|enabled| Message::Torrent(TorrentMessage::Toggle(enabled)))
            .size(24.0)
            .style(styles::toggle),
    ]
    .align_y(Center)
    .spacing(16);

    let folder = preferences.enabled.then(|| output_folder(preferences));
    let selection = preferences.enabled.then(|| torrent_selection(preferences));
    let on_demand = preferences.enabled.then(|| on_demand_download(preferences));
    let delete_on_stop = preferences
        .enabled
        .then(|| delete_on_stop_download(preferences));

    column![header, selection, on_demand, delete_on_stop, folder]
        .spacing(16)
        .into()
}

fn delete_on_stop_download(preferences: &TorrentPreferences) -> Element<'_, Message> {
    row![
        column![
            text(t!("settings.app.torrent.delete_on_stop_label")).heading(),
            text(t!("settings.app.torrent.delete_on_stop_description"))
                .label()
                .color(PALETTE.text_muted),
        ]
        .spacing(4)
        .width(Fill),
        toggler(preferences.delete_on_stop)
            .on_toggle(|enabled| Message::Torrent(TorrentMessage::ToggleDeleteOnStop(enabled)))
            .size(24.0)
            .style(styles::toggle),
    ]
    .align_y(Center)
    .spacing(16)
    .into()
}

fn on_demand_download(preferences: &TorrentPreferences) -> Element<'_, Message> {
    row![
        column![
            text(t!("settings.app.torrent.on_demand_label")).heading(),
            text(t!("settings.app.torrent.on_demand_description"))
                .label()
                .color(PALETTE.text_muted),
        ]
        .spacing(4)
        .width(Fill),
        toggler(preferences.on_demand)
            .on_toggle(|enabled| Message::Torrent(TorrentMessage::ToggleOnDemand(enabled)))
            .size(24.0)
            .style(styles::toggle),
    ]
    .align_y(Center)
    .spacing(16)
    .into()
}

fn torrent_selection(preferences: &TorrentPreferences) -> Element<'_, Message> {
    let select = pick_list(
        Some(preferences.selection),
        TorrentSelection::ALL,
        ToString::to_string,
    )
    .on_select(|selection| Message::Torrent(TorrentMessage::SelectionChanged(selection)))
    .text_size(typography::LABEL)
    .padding([8, 12])
    .style(styles::select);

    row![
        column![
            text(t!("settings.app.torrent.selection_label")).heading(),
            text(t!("settings.app.torrent.selection_description"))
                .label()
                .color(PALETTE.text_muted),
        ]
        .spacing(4)
        .width(Fill),
        select,
    ]
    .align_y(Center)
    .spacing(16)
    .into()
}

fn output_folder(preferences: &TorrentPreferences) -> Element<'_, Message> {
    let folder = match &preferences.output_folder {
        Some(folder) => folder.to_string_lossy(),
        None => Cow::Owned(default_torrent_dir().to_string_lossy().into_owned()),
    };

    let value = container(
        column![
            text(t!("settings.app.torrent.output_folder_label")).heading(),
            text(folder)
                .label()
                .color(PALETTE.text_muted)
                .wrapping(text::Wrapping::None),
        ]
        .width(Fill),
    )
    .width(Fill)
    .clip(true);

    let change = button(text(t!("common.change")).label())
        .on_press(Message::Torrent(TorrentMessage::PickOutputFolder))
        .style(styles::outline_button);

    let reset = preferences.output_folder.is_some().then(|| {
        button(text(t!("common.reset")).label())
            .on_press(Message::Torrent(TorrentMessage::ResetOutputFolder))
            .style(styles::outline_button)
    });

    row![value, row![change, reset].spacing(8)]
        .align_y(Center)
        .spacing(16)
        .into()
}
