use std::borrow::Cow;
use std::path::PathBuf;

use iced::widget::{button, column, container, pick_list, row, text, toggler};
use iced::{Center, Element, Fill, Task};
use rust_i18n::t;

use crate::components::divider;
use crate::components::styles;
use crate::components::typography::{self, TextExt};
use crate::media::default_torrent_dir;
use crate::picker;
use crate::preferences::{
    PreferenceAction, TorrentPreferenceAction, TorrentPreferences, TorrentSelection,
};
use crate::theme::PALETTE;

use super::Action;

#[derive(Debug, Clone)]
pub enum Message {
    Toggle(bool),
    SelectionChanged(TorrentSelection),
    ToggleOnDemand(bool),
    ToggleDeleteOnStop(bool),
    PickOutputFolder,
    OutputFolderPicked(Option<PathBuf>),
    ResetOutputFolder,
}

pub fn update(message: Message) -> Action<Message> {
    match message {
        Message::Toggle(enabled) => Action::emit(super::Output::Preference(
            PreferenceAction::Torrent(TorrentPreferenceAction::Enabled(enabled)),
        )),
        Message::SelectionChanged(selection) => Action::emit(super::Output::Preference(
            PreferenceAction::Torrent(TorrentPreferenceAction::Selection(selection)),
        )),
        Message::ToggleOnDemand(enabled) => Action::emit(super::Output::Preference(
            PreferenceAction::Torrent(TorrentPreferenceAction::OnDemand(enabled)),
        )),
        Message::ToggleDeleteOnStop(enabled) => Action::emit(super::Output::Preference(
            PreferenceAction::Torrent(TorrentPreferenceAction::DeleteOnStop(enabled)),
        )),
        Message::PickOutputFolder => {
            Action::run(Task::perform(picker::folder(), Message::OutputFolderPicked))
        }
        Message::OutputFolderPicked(Some(folder)) => Action::emit(super::Output::Preference(
            PreferenceAction::Torrent(TorrentPreferenceAction::OutputFolder(Some(folder))),
        )),
        Message::OutputFolderPicked(None) => Action::None,
        Message::ResetOutputFolder => Action::emit(super::Output::Preference(
            PreferenceAction::Torrent(TorrentPreferenceAction::OutputFolder(None)),
        )),
    }
}

pub fn view(preferences: &TorrentPreferences) -> Element<'_, Message> {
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
            .on_toggle(Message::Toggle)
            .size(24.0)
            .style(styles::toggle),
    ]
    .align_y(Center)
    .spacing(16);

    if !preferences.enabled {
        return column![header].spacing(16).into();
    }

    column![
        header,
        divider(),
        selection(preferences),
        divider(),
        on_demand(preferences),
        divider(),
        delete_on_stop(preferences),
        divider(),
        output_folder(preferences),
    ]
    .spacing(16)
    .into()
}

fn selection(preferences: &TorrentPreferences) -> Element<'_, Message> {
    let select = pick_list(
        Some(preferences.selection),
        TorrentSelection::ALL,
        ToString::to_string,
    )
    .on_select(Message::SelectionChanged)
    .text_size(typography::LABEL)
    .padding([8, 12])
    .style(styles::select);

    row![
        column![
            text(t!("settings.app.torrent.selection_label")).section(),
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

fn on_demand(preferences: &TorrentPreferences) -> Element<'_, Message> {
    row![
        column![
            text(t!("settings.app.torrent.on_demand_label")).section(),
            text(t!("settings.app.torrent.on_demand_description"))
                .label()
                .color(PALETTE.text_muted),
        ]
        .spacing(4)
        .width(Fill),
        toggler(preferences.on_demand)
            .on_toggle(Message::ToggleOnDemand)
            .size(24.0)
            .style(styles::toggle),
    ]
    .align_y(Center)
    .spacing(16)
    .into()
}

fn delete_on_stop(preferences: &TorrentPreferences) -> Element<'_, Message> {
    row![
        column![
            text(t!("settings.app.torrent.delete_on_stop_label")).section(),
            text(t!("settings.app.torrent.delete_on_stop_description"))
                .label()
                .color(PALETTE.text_muted),
        ]
        .spacing(4)
        .width(Fill),
        toggler(preferences.delete_on_stop)
            .on_toggle(Message::ToggleDeleteOnStop)
            .size(24.0)
            .style(styles::toggle),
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
            text(t!("settings.app.torrent.output_folder_label")).section(),
            text(folder)
                .label()
                .color(PALETTE.text_muted)
                .wrapping(text::Wrapping::None),
        ]
        .spacing(4)
        .width(Fill),
    )
    .width(Fill)
    .clip(true);

    let change = button(text(t!("common.change")).label())
        .on_press(Message::PickOutputFolder)
        .style(styles::outline_button);

    let reset = preferences.output_folder.is_some().then(|| {
        button(text(t!("common.reset")).label())
            .on_press(Message::ResetOutputFolder)
            .style(styles::outline_button)
    });

    row![value, row![change, reset].spacing(8)]
        .align_y(Center)
        .spacing(16)
        .into()
}
