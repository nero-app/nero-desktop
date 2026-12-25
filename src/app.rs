use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;

use iced::widget::{container, stack, text};
use iced::{window, Element, Fill, Size, Subscription, Task};
use reqwest::Client;
use rust_i18n::t;
use tokio::net::TcpListener;
use url::Url;

use crate::components::layout::main_layout;
use crate::components::typography::TextExt;
use crate::error::{Error, Result};
use crate::extensions::{default_cache_dir, CacheLimit, ExtensionSource, Registry};
use crate::i18n;
use crate::images::Images;
use crate::interactions;
use crate::logs::LogHandle;
use crate::media::{MediaProxy, PlaybackStats};
use crate::player::Playback;
use crate::preferences::{
    ExtensionPreference, ExtensionRuntimePreferences, PreferenceAction, Preferences,
    TorrentPreferenceAction, TorrentPreferences,
};
use crate::screens::{home, logs, search, series, settings, tracker, Action, Route, SettingsTab};
use crate::server::Server;
use crate::tray::PlaybackTray;
use crate::widgets::playback_bar::{self, playback_bar};
use crate::widgets::toolbar::{self, Link};

enum Screen {
    Home(home::Home),
    Search(search::Search),
    Tracker(tracker::Tracker),
    Series(Box<series::Series>),
    Settings(settings::Settings),
}

enum Status {
    Starting,
    Failed(Error),
    Ready(Boot),
}

pub struct Boot {
    extensions: Arc<Registry>,
    images: Images,
    media_proxy: MediaProxy,
    playback: Playback,
}

impl Boot {
    async fn new(
        torrent: TorrentPreferences,
        extension_runtime: ExtensionRuntimePreferences,
        player_args: String,
        image_cache_bytes: Option<u64>,
        saved_extensions: Vec<ExtensionPreference>,
        interaction_transport: Arc<interactions::Transport>,
    ) -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|error| Error::Server(error.to_string()))?;
        let address = listener
            .local_addr()
            .map_err(|error| Error::Server(error.to_string()))?;
        let media_base_url = Url::parse(&format!("http://{address}/"))
            .map_err(|error| Error::Url(error.to_string()))?;

        let http_client = Client::new();
        let media_proxy = MediaProxy::new(http_client.clone(), torrent).await?;
        let server = Server::new(listener).extend(media_proxy.router());

        let extensions = Arc::new(Registry::new(interaction_transport, extension_runtime));
        for entry in saved_extensions {
            let bytes = match &entry.source {
                ExtensionSource::File(path) => match tokio::fs::read(path).await {
                    Ok(bytes) => Arc::from(bytes),
                    Err(error) => {
                        tracing::warn!(%error, path = %path.display(), "failed to read saved extension");
                        continue;
                    }
                },
                ExtensionSource::Url { url, headers } => match http_client
                    .get(url.clone())
                    .headers((**headers).clone())
                    .send()
                    .await
                {
                    Ok(response) => match response.error_for_status() {
                        Ok(response) => match response.bytes().await {
                            Ok(bytes) => Arc::from(bytes.as_ref()),
                            Err(error) => {
                                tracing::warn!(%error, %url, "failed to read saved extension download");
                                continue;
                            }
                        },
                        Err(error) => {
                            tracing::warn!(%error, %url, "failed to download saved extension");
                            continue;
                        }
                    },
                    Err(error) => {
                        tracing::warn!(%error, %url, "failed to download saved extension");
                        continue;
                    }
                },
            };

            if let Err(error) = extensions
                .add(entry.source.clone(), bytes, entry.options)
                .await
            {
                tracing::warn!(%error, source = %entry.source, "failed to load saved extension");
            }
        }
        let images = Images::new(
            http_client.clone(),
            default_cache_dir().join("images"),
            image_cache_bytes,
        )
        .await?;

        tokio::spawn(async move {
            if let Err(error) = server.run().await {
                tracing::error!(%error, "the app server stopped serving");
            }
        });

        Ok(Self {
            extensions,
            images,
            playback: Playback::new(media_proxy.clone(), media_base_url, player_args),
            media_proxy,
        })
    }
}

pub struct State {
    main_window: window::Id,
    logs_window: Option<window::Id>,
    logs: logs::Logs,
    status: Status,
    screen: Screen,
    preferences: Preferences,
    search_query: String,
    interactions: interactions::InteractionState,
    tray: Option<PlaybackTray>,
    active_playback: Option<PlaybackStats>,
    playback_bar_visible: bool,
    polling_playback: bool,
}

pub enum Message {
    Booted(Result<Boot>),
    MediaConfigured(Result<PreferenceAction>),
    PollPlaybackStats,
    PlaybackStats(Option<Box<PlaybackStats>>),
    StopPlayback,
    PlaybackBarHidden,
    PlaybackStopped,
    ImageCacheCleared(Result<()>),
    CallbackReceived(String),
    WindowClosed(window::Id),
    Exit,
    Interaction(interactions::Message),
    Toolbar(toolbar::Message),
    Home(home::Message),
    Search(search::Message),
    Tracker(tracker::Message),
    Series(series::Message),
    Settings(settings::Message),
    Logs(logs::Message),
}

fn main_window_settings() -> window::Settings {
    window::Settings {
        size: Size::new(1024.0, 640.0),
        min_size: Some(Size::new(768.0, 480.0)),
        max_size: Some(Size::new(1280.0, 800.0)),
        position: window::Position::Centered,
        #[cfg(target_os = "macos")]
        platform_specific: window::settings::PlatformSpecific {
            title_hidden: true,
            titlebar_transparent: true,
            fullsize_content_view: true,
        },
        ..window::Settings::default()
    }
}

fn logs_window_settings() -> window::Settings {
    window::Settings {
        size: Size::new(820.0, 480.0),
        min_size: Some(Size::new(560.0, 320.0)),
        ..window::Settings::default()
    }
}

impl State {
    pub fn new(logs_handle: LogHandle) -> (Self, Task<Message>) {
        let (main_window, open_main) = window::open(main_window_settings());
        let preferences = Preferences::load();
        let torrent_preferences = preferences.torrent().clone();
        let extension_runtime = preferences.extension_runtime();
        let player_args = preferences.player_args().to_owned();
        let image_cache_bytes = preferences.image_cache_limit().map(CacheLimit::bytes);
        let saved_extensions = preferences.extensions().to_vec();
        let (interactions, interaction_transport) = interactions::InteractionState::new();
        let logs = logs::Logs::new(logs_handle);
        let state = Self {
            main_window,
            logs_window: None,
            logs,
            status: Status::Starting,
            screen: Screen::Home(home::Home::default()),
            preferences,
            search_query: String::new(),
            interactions,
            tray: None,
            active_playback: None,
            playback_bar_visible: false,
            polling_playback: false,
        };

        let boot = Task::perform(
            Boot::new(
                torrent_preferences,
                extension_runtime,
                player_args,
                image_cache_bytes,
                saved_extensions,
                interaction_transport,
            ),
            Message::Booted,
        );

        (state, Task::batch([open_main.discard(), boot]))
    }

    pub fn title(&self, id: window::Id) -> String {
        if Some(id) == self.logs_window {
            t!("logs.title").into_owned()
        } else {
            String::from("Nero")
        }
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Booted(Ok(boot)) => {
                i18n::set_language(self.preferences.language());
                let (screen, task) = home::Home::new(boot.extensions.as_ref(), boot.images.clone());
                self.screen = Screen::Home(screen);
                self.status = Status::Ready(boot);
                return task.map(Message::Home);
            }
            Message::Booted(Err(error)) => {
                tracing::error!(%error, "the application runtime failed to start");
                self.status = Status::Failed(error);

                return Task::none();
            }
            Message::MediaConfigured(Ok(action)) => {
                self.preferences.update(action);
                self.preferences.save();
                return Task::none();
            }
            Message::MediaConfigured(Err(error)) => {
                tracing::error!(%error, "failed to update media settings");
                return Task::none();
            }
            Message::PollPlaybackStats => {
                if let Status::Ready(boot) = &self.status {
                    if self.tray.as_ref().is_some_and(PlaybackTray::poll_stop) {
                        self.tray = None;
                        let playback = boot.playback.clone();
                        return Task::perform(async move { playback.stop().await }, |()| {
                            Message::PlaybackStopped
                        });
                    }
                    let media_proxy = boot.media_proxy.clone();
                    return Task::perform(
                        async move { media_proxy.playback_stats().await.map(Box::new) },
                        Message::PlaybackStats,
                    );
                }
                return Task::none();
            }
            Message::PlaybackStats(Some(mut playback)) => {
                if let Some(stats) = &playback.stats {
                    match &mut self.tray {
                        Some(tray) => tray.update(&playback.title, stats),
                        None => self.tray = PlaybackTray::new(&playback.title, stats),
                    }
                } else {
                    self.tray = None;
                }
                if playback.series_title.is_empty() {
                    if let Some(previous) = &self.active_playback {
                        playback.series_title = previous.series_title.clone();
                        playback.thumbnail = previous.thumbnail.clone();
                    }
                }
                self.active_playback = Some(*playback);
                self.playback_bar_visible = true;
                return Task::none();
            }
            Message::StopPlayback => {
                self.tray = None;
                self.playback_bar_visible = false;
                self.polling_playback = false;
                if let Status::Ready(boot) = &self.status {
                    boot.media_proxy.clear_playback_error();
                    let playback = boot.playback.clone();
                    return Task::perform(async move { playback.stop().await }, |()| {
                        Message::PlaybackStopped
                    });
                }
                return Task::none();
            }
            Message::PlaybackBarHidden => {
                if !self.playback_bar_visible {
                    self.active_playback = None;
                }
                return Task::none();
            }
            Message::PlaybackStats(None) | Message::PlaybackStopped => {
                self.tray = None;
                self.playback_bar_visible = false;
                self.polling_playback = false;
                return Task::none();
            }
            Message::CallbackReceived(uri) => {
                if let Status::Ready(boot) = &self.status {
                    if let Err(error) = boot.extensions.deliver_callback(uri) {
                        tracing::warn!(%error, "failed to deliver extension callback");
                    }
                }

                return Task::none();
            }
            Message::ImageCacheCleared(Ok(())) => return Task::none(),
            Message::ImageCacheCleared(Err(error)) => {
                tracing::error!(%error, "failed to clear image cache");
                return Task::none();
            }
            Message::WindowClosed(id) => {
                if Some(id) == self.logs_window {
                    self.logs_window = None;
                    return Task::none();
                }
                if id == self.main_window {
                    if let Status::Ready(boot) = &self.status {
                        let playback = boot.playback.clone();
                        return Task::perform(async move { playback.stop().await }, |()| {
                            Message::Exit
                        });
                    }
                    return iced::exit();
                }
                return Task::none();
            }
            Message::Exit => return iced::exit(),
            Message::Logs(message) => {
                self.logs.update(message);
                return Task::none();
            }
            Message::Interaction(message) => {
                return self.interactions.update(message).map(Message::Interaction);
            }
            _ if !matches!(self.status, Status::Ready(_)) => return Task::none(),
            _ => {}
        }

        let message = match (&mut self.screen, message) {
            (Screen::Settings(screen), Message::Settings(message)) => {
                let action = screen.update(message, &self.preferences);
                return self.update_settings(action);
            }
            (_, message) => message,
        };

        let action = match (&mut self.screen, message) {
            (_, Message::Toolbar(toolbar::Message::Navigate(link))) => {
                Action::Navigate(link.into())
            }
            (_, Message::Toolbar(toolbar::Message::QueryChanged(query))) => {
                self.search_query = query;
                Action::None
            }
            (Screen::Search(screen), Message::Toolbar(toolbar::Message::Search)) => Action::run(
                screen
                    .search(self.search_query.clone())
                    .map(Message::Search),
            ),
            (_, Message::Toolbar(toolbar::Message::Search)) => Action::Navigate(Route::Search),
            (Screen::Home(screen), Message::Home(message)) => {
                screen.update(message).map(Message::Home)
            }
            (Screen::Search(screen), Message::Search(message)) => {
                screen.update(message).map(Message::Search)
            }
            (Screen::Tracker(screen), Message::Tracker(message)) => {
                screen.update(message).map(Message::Tracker)
            }
            (Screen::Series(screen), Message::Series(message)) => {
                if message.starts_playback() {
                    self.polling_playback = true;
                }
                screen
                    .update(message, self.preferences.player_path())
                    .map(Message::Series)
            }
            _ => Action::None,
        };

        match action {
            Action::None => Task::none(),
            Action::Run(task) => task,
            Action::Navigate(route) => {
                let (next, task) = self.open(route);
                self.screen = next;

                task
            }
            Action::Emit(never) => match never {},
        }
    }

    fn update_settings(&mut self, action: settings::Action<settings::Message>) -> Task<Message> {
        match action {
            Action::None => Task::none(),
            Action::Run(task) => task.map(Message::Settings),
            Action::Navigate(route) => {
                let (next, task) = self.open(route);
                self.screen = next;
                task
            }
            Action::Emit(settings::Output::OpenLogs) => {
                if let Some(id) = self.logs_window {
                    return window::gain_focus(id);
                }
                let (id, task) = window::open(logs_window_settings());
                self.logs_window = Some(id);
                self.logs.update(logs::Message::Refresh);
                task.discard()
            }
            Action::Emit(settings::Output::ClearImageCache) => {
                let Status::Ready(boot) = &self.status else {
                    return Task::none();
                };
                let images = boot.images.clone();
                Task::perform(
                    async move { images.clear_cache().await },
                    Message::ImageCacheCleared,
                )
            }
            Action::Emit(settings::Output::Preference(PreferenceAction::ImageCacheLimit(
                limit,
            ))) => {
                self.preferences
                    .update(PreferenceAction::ImageCacheLimit(limit));
                self.preferences.save();
                if let Status::Ready(boot) = &self.status {
                    boot.images.set_max_cache_size(limit.map(CacheLimit::bytes));
                }
                Task::none()
            }
            Action::Emit(settings::Output::Preference(PreferenceAction::Torrent(
                action @ (TorrentPreferenceAction::Enabled(_)
                | TorrentPreferenceAction::OutputFolder(_)
                | TorrentPreferenceAction::Session(_)),
            ))) => {
                let Status::Ready(boot) = &self.status else {
                    return Task::none();
                };
                let media_proxy = boot.media_proxy.clone();
                let mut next = self.preferences.torrent().clone();
                next.update(action.clone());

                Task::perform(
                    async move {
                        media_proxy
                            .configure(next)
                            .await
                            .map(|()| PreferenceAction::Torrent(action))
                    },
                    Message::MediaConfigured,
                )
            }
            Action::Emit(settings::Output::ExtensionsChanged) => {
                if let Status::Ready(boot) = &self.status {
                    let extensions = boot
                        .extensions
                        .values()
                        .iter()
                        .map(ExtensionPreference::from)
                        .collect();
                    self.preferences.set_extensions(extensions);
                    self.preferences.save();
                }

                Task::none()
            }
            Action::Emit(settings::Output::Preference(action)) => {
                if let Status::Ready(boot) = &self.status {
                    match &action {
                        PreferenceAction::PlayerArgs(args) => {
                            boot.playback.set_player_args(args.clone());
                        }
                        PreferenceAction::ExtensionRuntime(runtime) => {
                            boot.extensions.set_max_memory(runtime.max_memory_bytes());
                        }
                        PreferenceAction::Torrent(torrent_action) => match torrent_action {
                            TorrentPreferenceAction::Selection(selection) => {
                                boot.media_proxy.update_torrent_settings(|settings| {
                                    settings.selection = *selection;
                                });
                            }
                            TorrentPreferenceAction::OnDemand(enabled) => {
                                boot.media_proxy.update_torrent_settings(|settings| {
                                    settings.on_demand = *enabled;
                                });
                            }
                            TorrentPreferenceAction::DeleteOnStop(enabled) => {
                                boot.media_proxy.update_torrent_settings(|settings| {
                                    settings.delete_on_stop = *enabled;
                                });
                            }
                            TorrentPreferenceAction::Enabled(_)
                            | TorrentPreferenceAction::OutputFolder(_)
                            | TorrentPreferenceAction::Session(_) => {}
                        },
                        _ => {}
                    }
                }
                if let Some(language) = self.preferences.update(action) {
                    i18n::set_language(language);
                }
                self.preferences.save();

                Task::none()
            }
        }
    }

    fn open(&self, route: Route) -> (Screen, Task<Message>) {
        let Status::Ready(boot) = &self.status else {
            unreachable!("open() called before boot finished")
        };
        boot.images.clear_memory();

        match route {
            Route::Home => {
                let (screen, task) = home::Home::new(boot.extensions.as_ref(), boot.images.clone());
                (Screen::Home(screen), task.map(Message::Home))
            }
            Route::Search => {
                let (screen, task) = search::Search::new(
                    boot.extensions.as_ref(),
                    boot.images.clone(),
                    self.search_query.clone(),
                );
                (Screen::Search(screen), task.map(Message::Search))
            }
            Route::Tracker => {
                let (screen, task) =
                    tracker::Tracker::new(boot.extensions.as_ref(), boot.images.clone());
                (Screen::Tracker(screen), task.map(Message::Tracker))
            }
            Route::Series { extension, series } => {
                let (screen, task) = series::Series::new(
                    boot.playback.clone(),
                    boot.images.clone(),
                    *extension,
                    *series,
                );

                (Screen::Series(Box::new(screen)), task.map(Message::Series))
            }
            Route::Settings(tab) => {
                let screen =
                    settings::Settings::new(boot.extensions.clone(), &self.preferences, tab);
                (Screen::Settings(screen), Task::none())
            }
        }
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let screen = match &self.screen {
            Screen::Home(screen) => screen.subscription().map(Message::Home),
            _ => Subscription::none(),
        };
        let logs_poll = if self.logs_window.is_some() {
            iced::time::every(Duration::from_millis(250))
                .map(|_| Message::Logs(logs::Message::Refresh))
        } else {
            Subscription::none()
        };
        let stats_poll = if matches!(self.status, Status::Ready(_)) && self.polling_playback {
            iced::time::every(Duration::from_secs(1)).map(|_| Message::PollPlaybackStats)
        } else {
            Subscription::none()
        };

        Subscription::batch([
            window::close_events().map(Message::WindowClosed),
            iced::event::listen_url().map(Message::CallbackReceived),
            self.interactions.subscription().map(Message::Interaction),
            screen,
            logs_poll,
            stats_poll,
        ])
    }

    pub fn view(&self, id: window::Id) -> Element<'_, Message> {
        if Some(id) == self.logs_window {
            return self.logs.view().map(Message::Logs);
        }

        let screen = match &self.status {
            Status::Starting => container(text(t!("common.loading")).body())
                .center(Fill)
                .into(),
            Status::Failed(error) => container(text(error.to_string()).body())
                .center(Fill)
                .into(),
            Status::Ready(_) => match &self.screen {
                Screen::Home(screen) => screen.view().map(Message::Home),
                Screen::Search(screen) => screen.view().map(Message::Search),
                Screen::Tracker(screen) => screen.view().map(Message::Tracker),
                Screen::Series(screen) => screen
                    .view(self.preferences.player_path().is_some())
                    .map(Message::Series),
                Screen::Settings(screen) => screen.view(&self.preferences).map(Message::Settings),
            },
        };

        let content = if matches!(self.status, Status::Ready(_)) {
            let active = match &self.screen {
                Screen::Home(_) => Some(Link::Home),
                Screen::Search(_) | Screen::Series(_) => None,
                Screen::Tracker(_) => Some(Link::Tracker),
                Screen::Settings(screen) => Some(match screen.tab() {
                    SettingsTab::App | SettingsTab::Torrents => Link::Settings,
                    SettingsTab::Extensions => Link::Extensions,
                }),
            };
            let bar = self.active_playback.as_ref().map(|playback| {
                playback_bar(self.playback_bar_visible, playback).map(|msg| match msg {
                    playback_bar::Message::Stop => Message::StopPlayback,
                    playback_bar::Message::Hidden => Message::PlaybackBarHidden,
                })
            });

            iced::widget::column![
                main_layout(
                    toolbar::toolbar(active, &self.search_query).map(Message::Toolbar),
                    screen,
                ),
                bar,
            ]
            .width(Fill)
            .height(Fill)
            .into()
        } else {
            screen
        };
        let overlay = match &self.screen {
            Screen::Series(screen) => screen.overlay().map(|overlay| overlay.map(Message::Series)),
            Screen::Settings(screen) => screen
                .overlay()
                .map(|overlay| overlay.map(Message::Settings)),
            _ => None,
        };

        stack![
            content,
            overlay,
            self.interactions.view().map(Message::Interaction)
        ]
        .into()
    }
}
