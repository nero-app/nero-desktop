use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;

use rust_i18n::t;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TorrentSelection {
    #[default]
    Single,
    Season,
    All,
}

impl TorrentSelection {
    pub const ALL: [Self; 3] = [Self::Single, Self::Season, Self::All];
}

impl From<TorrentSelection> for &'static str {
    fn from(selection: TorrentSelection) -> Self {
        match selection {
            TorrentSelection::Single => "single",
            TorrentSelection::Season => "season",
            TorrentSelection::All => "all",
        }
    }
}

impl FromStr for TorrentSelection {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "single" => Ok(Self::Single),
            "season" => Ok(Self::Season),
            "all" => Ok(Self::All),
            _ => Err(()),
        }
    }
}

impl fmt::Display for TorrentSelection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TorrentSelection::Single => t!("settings.app.torrent.selection_single"),
            TorrentSelection::Season => t!("settings.app.torrent.selection_season"),
            TorrentSelection::All => t!("settings.app.torrent.selection_all"),
        }
        .fmt(f)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TorrentSessionPreferences {
    pub download_limit_kbps: Option<u32>,
    pub upload_limit_kbps: Option<u32>,
    pub peer_limit: Option<usize>,
    pub enable_dht: bool,
    pub enable_trackers: bool,
    pub enable_lsd: bool,
    pub enable_upnp: bool,
    pub listen_port: Option<u16>,
    pub proxy_url: Option<String>,
    pub bind_device_name: Option<String>,
    pub blocklist_url: Option<String>,
    pub extra_trackers: Vec<String>,
}

impl Default for TorrentSessionPreferences {
    fn default() -> Self {
        Self {
            download_limit_kbps: None,
            upload_limit_kbps: None,
            peer_limit: None,
            enable_dht: true,
            enable_trackers: true,
            enable_lsd: true,
            enable_upnp: false,
            listen_port: None,
            proxy_url: None,
            bind_device_name: None,
            blocklist_url: None,
            extra_trackers: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum TorrentPreferenceAction {
    Enabled(bool),
    OutputFolder(Option<PathBuf>),
    Selection(TorrentSelection),
    OnDemand(bool),
    DeleteOnStop(bool),
    Session(TorrentSessionPreferences),
}

#[derive(Debug, Clone)]
pub struct TorrentPreferences {
    pub enabled: bool,
    pub output_folder: Option<PathBuf>,
    pub selection: TorrentSelection,
    pub on_demand: bool,
    pub delete_on_stop: bool,
    pub session: TorrentSessionPreferences,
}

impl Default for TorrentPreferences {
    fn default() -> Self {
        Self {
            enabled: true,
            output_folder: None,
            selection: TorrentSelection::default(),
            on_demand: true,
            delete_on_stop: true,
            session: TorrentSessionPreferences::default(),
        }
    }
}

impl TorrentPreferences {
    pub fn update(&mut self, action: TorrentPreferenceAction) {
        match action {
            TorrentPreferenceAction::Enabled(enabled) => self.enabled = enabled,
            TorrentPreferenceAction::OutputFolder(folder) => self.output_folder = folder,
            TorrentPreferenceAction::Selection(selection) => self.selection = selection,
            TorrentPreferenceAction::OnDemand(on_demand) => self.on_demand = on_demand,
            TorrentPreferenceAction::DeleteOnStop(delete_on_stop) => {
                self.delete_on_stop = delete_on_stop;
            }
            TorrentPreferenceAction::Session(session) => self.session = session,
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_selection() -> String {
    <&str>::from(TorrentSelection::default()).to_owned()
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct StoredTorrentPreferences {
    #[serde(default = "default_true", alias = "torrent_enabled")]
    enabled: bool,
    #[serde(default, alias = "torrent_output_folder")]
    output_folder: Option<PathBuf>,
    #[serde(default = "default_selection", alias = "torrent_selection")]
    selection: String,
    #[serde(default = "default_true", alias = "torrent_on_demand")]
    on_demand: bool,
    #[serde(default = "default_true")]
    delete_on_stop: bool,
    #[serde(default)]
    download_limit_kbps: Option<u32>,
    #[serde(default)]
    upload_limit_kbps: Option<u32>,
    #[serde(default)]
    peer_limit: Option<usize>,
    #[serde(default = "default_true")]
    enable_dht: bool,
    #[serde(default = "default_true")]
    enable_trackers: bool,
    #[serde(default = "default_true")]
    enable_lsd: bool,
    #[serde(default)]
    enable_upnp: bool,
    #[serde(default)]
    listen_port: Option<u16>,
    #[serde(default)]
    proxy_url: Option<String>,
    #[serde(default)]
    bind_device_name: Option<String>,
    #[serde(default)]
    blocklist_url: Option<String>,
    #[serde(default)]
    extra_trackers: Vec<String>,
}

impl Default for StoredTorrentPreferences {
    fn default() -> Self {
        Self {
            enabled: true,
            output_folder: None,
            selection: default_selection(),
            on_demand: true,
            delete_on_stop: true,
            download_limit_kbps: None,
            upload_limit_kbps: None,
            peer_limit: None,
            enable_dht: true,
            enable_trackers: true,
            enable_lsd: true,
            enable_upnp: false,
            listen_port: None,
            proxy_url: None,
            bind_device_name: None,
            blocklist_url: None,
            extra_trackers: Vec::new(),
        }
    }
}

impl From<&TorrentPreferences> for StoredTorrentPreferences {
    fn from(preferences: &TorrentPreferences) -> Self {
        Self {
            enabled: preferences.enabled,
            output_folder: preferences.output_folder.clone(),
            selection: <&str>::from(preferences.selection).to_owned(),
            on_demand: preferences.on_demand,
            delete_on_stop: preferences.delete_on_stop,
            download_limit_kbps: preferences.session.download_limit_kbps,
            upload_limit_kbps: preferences.session.upload_limit_kbps,
            peer_limit: preferences.session.peer_limit,
            enable_dht: preferences.session.enable_dht,
            enable_trackers: preferences.session.enable_trackers,
            enable_lsd: preferences.session.enable_lsd,
            enable_upnp: preferences.session.enable_upnp,
            listen_port: preferences.session.listen_port,
            proxy_url: preferences.session.proxy_url.clone(),
            bind_device_name: preferences.session.bind_device_name.clone(),
            blocklist_url: preferences.session.blocklist_url.clone(),
            extra_trackers: preferences.session.extra_trackers.clone(),
        }
    }
}

impl From<StoredTorrentPreferences> for TorrentPreferences {
    fn from(stored: StoredTorrentPreferences) -> Self {
        Self {
            enabled: stored.enabled,
            output_folder: stored.output_folder,
            selection: stored.selection.parse().unwrap_or_default(),
            on_demand: stored.on_demand,
            delete_on_stop: stored.delete_on_stop,
            session: TorrentSessionPreferences {
                download_limit_kbps: stored.download_limit_kbps.filter(|&v| v > 0),
                upload_limit_kbps: stored.upload_limit_kbps.filter(|&v| v > 0),
                peer_limit: stored.peer_limit.filter(|&v| v > 0),
                enable_dht: stored.enable_dht,
                enable_trackers: stored.enable_trackers,
                enable_lsd: stored.enable_lsd,
                enable_upnp: stored.enable_upnp,
                listen_port: stored.listen_port.filter(|&v| v > 0),
                proxy_url: stored.proxy_url.filter(|s| !s.trim().is_empty()),
                bind_device_name: stored.bind_device_name.filter(|s| !s.trim().is_empty()),
                blocklist_url: stored.blocklist_url.filter(|s| !s.trim().is_empty()),
                extra_trackers: stored
                    .extra_trackers
                    .into_iter()
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .collect(),
            },
        }
    }
}
