pub mod home;
pub mod logs;
pub mod search;
pub mod series;
pub mod settings;
pub mod tracker;

use std::convert::Infallible;

use iced::Task;
use iced::widget::text;
use rust_i18n::t;

use crate::extensions::LoadedExtension;
use crate::widgets::toolbar::Link;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    App,
    Torrents,
    Extensions,
}

impl SettingsTab {
    pub const ALL: [SettingsTab; 3] = [
        SettingsTab::App,
        SettingsTab::Torrents,
        SettingsTab::Extensions,
    ];

    pub fn label(self) -> text::Fragment<'static> {
        match self {
            SettingsTab::App => t!("nav.app"),
            SettingsTab::Torrents => t!("nav.torrents"),
            SettingsTab::Extensions => t!("nav.extensions"),
        }
    }
}

#[derive(Clone)]
pub enum Route {
    Home,
    Search,
    Tracker,
    Series {
        extension: Box<LoadedExtension>,
        series: Box<nero_extensions::types::Series>,
    },
    Settings(SettingsTab),
}

impl From<Link> for Route {
    fn from(link: Link) -> Self {
        match link {
            Link::Home => Route::Home,
            Link::Extensions => Route::Settings(SettingsTab::Extensions),
            Link::Settings => Route::Settings(SettingsTab::App),
            Link::Tracker => Route::Tracker,
        }
    }
}

pub enum Action<Message, Output = Infallible> {
    None,
    Run(Task<Message>),
    Navigate(Route),
    Emit(Output),
}

impl<Message: Send + 'static, Output> Action<Message, Output> {
    pub fn run(task: Task<Message>) -> Self {
        Action::Run(task)
    }

    pub fn emit(output: Output) -> Self {
        Action::Emit(output)
    }

    pub fn map<Mapped: Send + 'static>(
        self,
        wrap: impl Fn(Message) -> Mapped + Send + 'static,
    ) -> Action<Mapped, Output> {
        match self {
            Action::None => Action::None,
            Action::Run(task) => Action::Run(task.map(wrap)),
            Action::Navigate(route) => Action::Navigate(route),
            Action::Emit(output) => Action::Emit(output),
        }
    }
}
