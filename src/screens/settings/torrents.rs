use std::borrow::Cow;
use std::path::PathBuf;

use iced::widget::{button, column, container, pick_list, row, text, text_input, toggler};
use iced::{Center, Element, Fill, Task};
use rust_i18n::t;

use crate::components::divider;
use crate::components::styles;
use crate::components::typography::{self, TextExt};
use crate::media::default_torrent_dir;
use crate::picker;
use crate::preferences::{
    PreferenceAction, TorrentPreferenceAction, TorrentPreferences, TorrentSelection,
    TorrentSessionPreferences,
};
use crate::theme::PALETTE;

use super::Action;

pub struct Torrents {
    download_limit: String,
    upload_limit: String,
    peer_limit: String,
    listen_port: String,
    proxy_url: String,
    bind_device_name: String,
    blocklist_url: String,
    extra_trackers: String,
}

impl Torrents {
    pub fn new(session: &TorrentSessionPreferences) -> Self {
        Self {
            download_limit: session
                .download_limit_kbps
                .map_or_else(String::new, |v| v.to_string()),
            upload_limit: session
                .upload_limit_kbps
                .map_or_else(String::new, |v| v.to_string()),
            peer_limit: session
                .peer_limit
                .map_or_else(String::new, |v| v.to_string()),
            listen_port: session
                .listen_port
                .map_or_else(String::new, |v| v.to_string()),
            proxy_url: session.proxy_url.clone().unwrap_or_default(),
            bind_device_name: session.bind_device_name.clone().unwrap_or_default(),
            blocklist_url: session.blocklist_url.clone().unwrap_or_default(),
            extra_trackers: session.extra_trackers.join(", "),
        }
    }

    pub fn update(
        &mut self,
        message: Message,
        current: &TorrentSessionPreferences,
    ) -> Action<Message> {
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
            Message::DownloadLimitChanged(value) => {
                if value.chars().all(|c| c.is_ascii_digit()) {
                    self.download_limit = value;
                }
                Action::None
            }
            Message::UploadLimitChanged(value) => {
                if value.chars().all(|c| c.is_ascii_digit()) {
                    self.upload_limit = value;
                }
                Action::None
            }
            Message::PeerLimitChanged(value) => {
                if value.chars().all(|c| c.is_ascii_digit()) {
                    self.peer_limit = value;
                }
                Action::None
            }
            Message::ListenPortChanged(value) => {
                if value.chars().all(|c| c.is_ascii_digit()) {
                    self.listen_port = value;
                }
                Action::None
            }
            Message::ProxyUrlChanged(value) => {
                self.proxy_url = value;
                Action::None
            }
            Message::BindDeviceChanged(value) => {
                self.bind_device_name = value;
                Action::None
            }
            Message::BlocklistUrlChanged(value) => {
                self.blocklist_url = value;
                Action::None
            }
            Message::ExtraTrackersChanged(value) => {
                self.extra_trackers = value;
                Action::None
            }
            Message::ToggleDht(enabled) => self.emit_session(current, |s| s.enable_dht = enabled),
            Message::ToggleTrackers(enabled) => {
                self.emit_session(current, |s| s.enable_trackers = enabled)
            }
            Message::ToggleLsd(enabled) => self.emit_session(current, |s| s.enable_lsd = enabled),
            Message::ToggleUpnp(enabled) => self.emit_session(current, |s| s.enable_upnp = enabled),
            Message::ApplyAdvanced => self.emit_session(current, |_| {}),
        }
    }

    fn emit_session(
        &self,
        current: &TorrentSessionPreferences,
        mutate: impl FnOnce(&mut TorrentSessionPreferences),
    ) -> Action<Message> {
        let mut next = self.build_session(current);
        mutate(&mut next);
        Action::emit(super::Output::Preference(PreferenceAction::Torrent(
            TorrentPreferenceAction::Session(next),
        )))
    }

    fn build_session(&self, current: &TorrentSessionPreferences) -> TorrentSessionPreferences {
        let extra_trackers = self
            .extra_trackers
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect();

        TorrentSessionPreferences {
            download_limit_kbps: parse_positive(&self.download_limit),
            upload_limit_kbps: parse_positive(&self.upload_limit),
            peer_limit: parse_positive(&self.peer_limit),
            enable_dht: current.enable_dht,
            enable_trackers: current.enable_trackers,
            enable_lsd: current.enable_lsd,
            enable_upnp: current.enable_upnp,
            listen_port: parse_positive(&self.listen_port),
            proxy_url: non_empty(&self.proxy_url),
            bind_device_name: non_empty(&self.bind_device_name),
            blocklist_url: non_empty(&self.blocklist_url),
            extra_trackers,
        }
    }

    pub fn view<'a>(&'a self, preferences: &'a TorrentPreferences) -> Element<'a, Message> {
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

        let session = &preferences.session;
        let dirty = self.build_session(session) != *session;
        let apply = dirty.then(|| {
            row![
                button(text(t!("settings.app.torrent.apply")).label())
                    .on_press(Message::ApplyAdvanced)
                    .style(styles::outline_button)
            ]
            .width(Fill)
        });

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
            divider(),
            number_row(
                t!("settings.app.torrent.download_limit_label"),
                t!("settings.app.torrent.download_limit_description"),
                &self.download_limit,
                "0",
                Message::DownloadLimitChanged,
            ),
            divider(),
            number_row(
                t!("settings.app.torrent.upload_limit_label"),
                t!("settings.app.torrent.upload_limit_description"),
                &self.upload_limit,
                "0",
                Message::UploadLimitChanged,
            ),
            divider(),
            number_row(
                t!("settings.app.torrent.peer_limit_label"),
                t!("settings.app.torrent.peer_limit_description"),
                &self.peer_limit,
                "0",
                Message::PeerLimitChanged,
            ),
            divider(),
            toggle_row(
                t!("settings.app.torrent.dht_label"),
                t!("settings.app.torrent.dht_description"),
                session.enable_dht,
                Message::ToggleDht,
            ),
            divider(),
            toggle_row(
                t!("settings.app.torrent.trackers_label"),
                t!("settings.app.torrent.trackers_description"),
                session.enable_trackers,
                Message::ToggleTrackers,
            ),
            divider(),
            toggle_row(
                t!("settings.app.torrent.lsd_label"),
                t!("settings.app.torrent.lsd_description"),
                session.enable_lsd,
                Message::ToggleLsd,
            ),
            divider(),
            toggle_row(
                t!("settings.app.torrent.upnp_label"),
                t!("settings.app.torrent.upnp_description"),
                session.enable_upnp,
                Message::ToggleUpnp,
            ),
            divider(),
            number_row(
                t!("settings.app.torrent.listen_port_label"),
                t!("settings.app.torrent.listen_port_description"),
                &self.listen_port,
                "0",
                Message::ListenPortChanged,
            ),
            divider(),
            text_row(
                t!("settings.app.torrent.proxy_url_label"),
                t!("settings.app.torrent.proxy_url_description"),
                &self.proxy_url,
                "socks5://127.0.0.1:1080",
                Message::ProxyUrlChanged,
            ),
            divider(),
            text_row(
                t!("settings.app.torrent.bind_device_label"),
                t!("settings.app.torrent.bind_device_description"),
                &self.bind_device_name,
                "wg0",
                Message::BindDeviceChanged,
            ),
            divider(),
            text_row(
                t!("settings.app.torrent.blocklist_url_label"),
                t!("settings.app.torrent.blocklist_url_description"),
                &self.blocklist_url,
                "https://...",
                Message::BlocklistUrlChanged,
            ),
            divider(),
            text_row(
                t!("settings.app.torrent.extra_trackers_label"),
                t!("settings.app.torrent.extra_trackers_description"),
                &self.extra_trackers,
                "udp://tracker.opentrackr.org:1337/announce, ...",
                Message::ExtraTrackersChanged,
            ),
            apply,
        ]
        .spacing(16)
        .into()
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    Toggle(bool),
    SelectionChanged(TorrentSelection),
    ToggleOnDemand(bool),
    ToggleDeleteOnStop(bool),
    PickOutputFolder,
    OutputFolderPicked(Option<PathBuf>),
    ResetOutputFolder,
    DownloadLimitChanged(String),
    UploadLimitChanged(String),
    PeerLimitChanged(String),
    ListenPortChanged(String),
    ToggleDht(bool),
    ToggleTrackers(bool),
    ToggleLsd(bool),
    ToggleUpnp(bool),
    ProxyUrlChanged(String),
    BindDeviceChanged(String),
    BlocklistUrlChanged(String),
    ExtraTrackersChanged(String),
    ApplyAdvanced,
}

fn parse_positive<T: std::str::FromStr + PartialOrd + Default>(raw: &str) -> Option<T> {
    raw.trim().parse().ok().filter(|v| *v > T::default())
}

fn non_empty(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn number_row<'a>(
    label: impl text::IntoFragment<'a>,
    description: impl text::IntoFragment<'a>,
    value: &'a str,
    placeholder: &'a str,
    on_input: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    row![
        column![
            text(label).heading(),
            text(description).label().color(PALETTE.text_muted),
        ]
        .spacing(4)
        .width(Fill),
        text_input(placeholder, value)
            .on_input(on_input)
            .on_submit(Message::ApplyAdvanced)
            .size(typography::LABEL)
            .padding([8, 12])
            .width(120)
            .style(styles::text_field),
    ]
    .align_y(Center)
    .spacing(16)
    .into()
}

fn text_row<'a>(
    label: impl text::IntoFragment<'a>,
    description: impl text::IntoFragment<'a>,
    value: &'a str,
    placeholder: &'a str,
    on_input: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    column![
        column![
            text(label).heading(),
            text(description).label().color(PALETTE.text_muted),
        ]
        .spacing(4),
        text_input(placeholder, value)
            .on_input(on_input)
            .on_submit(Message::ApplyAdvanced)
            .size(typography::LABEL)
            .padding([8, 12])
            .width(Fill)
            .style(styles::text_field),
    ]
    .spacing(8)
    .into()
}

fn toggle_row<'a>(
    label: impl text::IntoFragment<'a>,
    description: impl text::IntoFragment<'a>,
    value: bool,
    on_toggle: impl Fn(bool) -> Message + 'a,
) -> Element<'a, Message> {
    row![
        column![
            text(label).heading(),
            text(description).label().color(PALETTE.text_muted),
        ]
        .spacing(4)
        .width(Fill),
        toggler(value)
            .on_toggle(on_toggle)
            .size(24.0)
            .style(styles::toggle),
    ]
    .align_y(Center)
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
