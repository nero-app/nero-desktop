mod app;
mod extensions;
mod torrents;

use std::sync::Arc;

use iced::widget::{button, column, scrollable, text};
use iced::{Element, Fill, padding};

use crate::components::layout::{scroll_padding, sidebar_layout, vertical_scroll};
use crate::components::styles;
use crate::components::typography::TextExt;
use crate::extensions::Registry;
use crate::preferences::{PreferenceAction, Preferences};
use crate::screens::SettingsTab;

pub enum Output {
    Preference(PreferenceAction),
    ExtensionsChanged,
    OpenLogs,
    ClearImageCache,
}

enum Section {
    App(app::App),
    Torrents(torrents::Torrents),
    Extensions(Box<extensions::Extensions>),
}

impl Section {
    fn new(extensions: Arc<Registry>, preferences: &Preferences, tab: SettingsTab) -> Self {
        match tab {
            SettingsTab::App => Section::App(app::App::new(
                preferences.player_args(),
                preferences.image_cache_limit(),
            )),
            SettingsTab::Torrents => {
                Section::Torrents(torrents::Torrents::new(&preferences.torrent().session))
            }
            SettingsTab::Extensions => Section::Extensions(Box::new(extensions::Extensions::new(
                extensions,
                preferences.extension_runtime(),
            ))),
        }
    }

    fn tab(&self) -> SettingsTab {
        match self {
            Section::App(_) => SettingsTab::App,
            Section::Torrents(_) => SettingsTab::Torrents,
            Section::Extensions(_) => SettingsTab::Extensions,
        }
    }
}

pub struct Settings {
    extensions: Arc<Registry>,
    section: Section,
}

#[derive(Clone)]
pub enum Message {
    App(app::Message),
    Torrents(torrents::Message),
    Extensions(extensions::Message),
    TabSelected(SettingsTab),
}

pub type Action<Message> = crate::screens::Action<Message, Output>;

impl Settings {
    pub fn new(extensions: Arc<Registry>, preferences: &Preferences, tab: SettingsTab) -> Self {
        Self {
            section: Section::new(extensions.clone(), preferences, tab),
            extensions,
        }
    }

    pub fn update(&mut self, message: Message, preferences: &Preferences) -> Action<Message> {
        let message = match message {
            Message::TabSelected(tab) if tab == self.section.tab() => return Action::None,
            Message::TabSelected(tab) => {
                self.section = Section::new(self.extensions.clone(), preferences, tab);
                return Action::None;
            }
            message => message,
        };

        match (&mut self.section, message) {
            (Section::App(section), Message::App(message)) => {
                section.update(message).map(Message::App)
            }
            (Section::Torrents(section), Message::Torrents(message)) => section
                .update(message, &preferences.torrent().session)
                .map(Message::Torrents),
            (Section::Extensions(section), Message::Extensions(message)) => section
                .update(message, preferences.extension_runtime())
                .map(Message::Extensions),
            _ => Action::None,
        }
    }

    pub fn view<'a>(
        &'a self,
        preferences: &'a crate::preferences::Preferences,
    ) -> Element<'a, Message> {
        sidebar_layout(self.content(preferences), self.sidebar()).into()
    }

    pub fn tab(&self) -> SettingsTab {
        self.section.tab()
    }

    pub fn overlay(&self) -> Option<Element<'_, Message>> {
        match &self.section {
            Section::Extensions(section) => section
                .overlay()
                .map(|overlay| overlay.map(Message::Extensions)),
            _ => None,
        }
    }

    fn content<'a>(
        &'a self,
        preferences: &'a crate::preferences::Preferences,
    ) -> Element<'a, Message> {
        let body = match &self.section {
            Section::App(section) => section
                .view(
                    preferences.language(),
                    preferences.player_path(),
                    preferences.player_args(),
                    preferences.image_cache_limit(),
                    preferences.blur_unwatched_thumbnails(),
                )
                .map(Message::App),
            Section::Torrents(section) => {
                section.view(preferences.torrent()).map(Message::Torrents)
            }
            Section::Extensions(section) => section
                .view(preferences.extension_runtime())
                .map(Message::Extensions),
        };

        let content = column![body].padding(scroll_padding());

        scrollable(content)
            .direction(vertical_scroll())
            .style(styles::thin_scrollable)
            .width(Fill)
            .height(Fill)
            .into()
    }

    fn sidebar(&self) -> Element<'_, Message> {
        let current = self.section.tab();

        let link = |tab: SettingsTab| {
            button(text(tab.label()).body().width(Fill))
                .on_press(Message::TabSelected(tab))
                .width(Fill)
                .padding([6, 8])
                .style(if tab == current {
                    styles::active_link_button
                } else {
                    styles::link_button
                })
        };

        column(SettingsTab::ALL.map(|tab| link(tab).into()))
            .spacing(4)
            .width(Fill)
            .height(Fill)
            .padding(padding::bottom(8))
            .into()
    }
}
