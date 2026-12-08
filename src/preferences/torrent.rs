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

#[derive(Debug, Clone)]
pub enum TorrentPreferenceAction {
    Enabled(bool),
    OutputFolder(Option<PathBuf>),
    Selection(TorrentSelection),
    OnDemand(bool),
    DeleteOnStop(bool),
}

#[derive(Debug, Clone)]
pub struct TorrentPreferences {
    pub enabled: bool,
    pub output_folder: Option<PathBuf>,
    pub selection: TorrentSelection,
    pub on_demand: bool,
    pub delete_on_stop: bool,
}

impl Default for TorrentPreferences {
    fn default() -> Self {
        Self {
            enabled: true,
            output_folder: None,
            selection: TorrentSelection::default(),
            on_demand: true,
            delete_on_stop: true,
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
        }
    }
}

fn default_enabled() -> bool {
    true
}

fn default_selection() -> String {
    <&str>::from(TorrentSelection::default()).to_owned()
}

fn default_on_demand() -> bool {
    true
}

fn default_delete_on_stop() -> bool {
    true
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct StoredTorrentPreferences {
    #[serde(default = "default_enabled", alias = "torrent_enabled")]
    enabled: bool,
    #[serde(default, alias = "torrent_output_folder")]
    output_folder: Option<PathBuf>,
    #[serde(default = "default_selection", alias = "torrent_selection")]
    selection: String,
    #[serde(default = "default_on_demand", alias = "torrent_on_demand")]
    on_demand: bool,
    #[serde(default = "default_delete_on_stop")]
    delete_on_stop: bool,
}

impl Default for StoredTorrentPreferences {
    fn default() -> Self {
        Self {
            enabled: default_enabled(),
            output_folder: None,
            selection: default_selection(),
            on_demand: default_on_demand(),
            delete_on_stop: default_delete_on_stop(),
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
        }
    }
}
