use std::path::{Path, PathBuf};

use iced::task::Handle;
use iced::widget::{button, column, container, grid, sensor, space, text};
use iced::{Element, Fill, Task};
use nero_extensions::Extractor;
use nero_extensions::types::{Episode, EpisodesPage, MediaResource, Series, Video};
use rust_i18n::t;

use crate::components::styles;
use crate::components::typography::TextExt;
use crate::error::{Error, Result};
use crate::extensions::LoadedExtension;
use crate::fetch::Fetch;
use crate::images::{self, Images};
use crate::pagination::{LOAD_MORE_MARGIN, Paginated};
use crate::player::Playback;
use crate::screens::Action;
use crate::theme::PALETTE;
use crate::widgets::card::{EPISODE_CARD_RATIO, EPISODE_GRID_SPACING, episode_card};
use crate::widgets::video_selector;

struct SelectedEpisode {
    episode: Episode,
    videos: Fetch<Vec<Video>>,
    _loading: Option<Handle>,
}

pub struct Episodes {
    extension: LoadedExtension,
    series: Series,
    playback: Playback,
    images: Images,

    episodes: Paginated<EpisodesPage>,
    selected: Option<SelectedEpisode>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Loaded(Result<EpisodesPage>),
    ImageVisible(MediaResource),
    ImageHidden(MediaResource),
    ImagesLoaded,
    LoadMore,
    Retry,
    Selected(Episode),
    ToggleWatched(u32),
    VideosLoaded(Result<Vec<Video>>),
    VideoSelected(MediaResource),
    PlayerStarted(Result<()>),
    Back,
}

impl Episodes {
    pub fn new(
        playback: Playback,
        images: Images,
        extension: LoadedExtension,
        series: Series,
    ) -> (Self, Task<Message>) {
        let episodes = Self {
            extension,
            series,
            playback,
            images,

            episodes: Paginated::default(),
            selected: None,
        };

        let load = episodes.load(None);

        (episodes, load)
    }

    pub fn set_series(&mut self, series: Series) {
        self.series = series;
    }

    pub fn update(&mut self, message: Message, player_path: Option<&Path>) -> Action<Message> {
        match message {
            Message::Loaded(result) => {
                self.episodes.loaded(result);
                Action::None
            }
            Message::ImageVisible(resource) => {
                Action::run(self.images.acquire(resource, Message::ImagesLoaded))
            }
            Message::ImageHidden(resource) => {
                self.images.release(&resource);
                Action::None
            }
            Message::ImagesLoaded => Action::None,
            Message::LoadMore => {
                let Some(cursor) = self.episodes.start_loading_more() else {
                    return Action::None;
                };
                Action::run(self.load(Some(cursor)))
            }
            Message::Retry => {
                let Some(cursor) = self.episodes.retry() else {
                    return Action::None;
                };
                Action::run(self.load(cursor))
            }
            Message::Selected(episode) => self.open_videos(episode, player_path.is_some()),
            Message::ToggleWatched(_) => Action::None,
            Message::VideosLoaded(result) => {
                if let Some(selected) = &mut self.selected {
                    selected._loading = None;
                    selected.videos = result.into();
                }

                Action::None
            }
            Message::VideoSelected(media) => {
                let Some(selected) = &self.selected else {
                    return Action::None;
                };
                let Some(player_path) = player_path else {
                    return Action::None;
                };
                let play = self.play(
                    media,
                    u32::from(selected.episode.number),
                    player_path.to_path_buf(),
                );
                self.selected = None;

                Action::run(play)
            }
            Message::PlayerStarted(Ok(())) => Action::None,
            Message::PlayerStarted(Err(error)) => {
                tracing::error!(%error, "failed to start the video player");
                Action::None
            }
            Message::Back => {
                self.selected = None;
                Action::None
            }
        }
    }

    pub fn play_first(&mut self, has_player: bool) -> Action<Message> {
        let first = self.episodes.items().next().cloned();

        match first {
            Some(episode) => self.open_videos(episode, has_player),
            None => Action::None,
        }
    }

    fn open_videos(&mut self, episode: Episode, has_player: bool) -> Action<Message> {
        if !has_player {
            self.selected = Some(SelectedEpisode {
                episode,
                videos: Fetch::Loading,
                _loading: None,
            });
            return Action::None;
        }

        let (load, handle) = self.load_videos(&episode.id);

        self.selected = Some(SelectedEpisode {
            episode,
            videos: Fetch::Loading,
            _loading: Some(handle),
        });

        Action::run(load)
    }

    pub fn selected_view(&self, has_player: bool) -> Option<Element<'_, Message>> {
        let selected = self.selected.as_ref()?;
        Some(video_selector::view(
            &selected.episode,
            &selected.videos,
            has_player,
            Message::VideoSelected,
            Message::Back,
        ))
    }

    pub fn view(
        &self,
        progress: Option<super::tracking::Progress>,
        blur_unwatched_thumbnails: bool,
    ) -> Element<'_, Message> {
        let episodes = match self.episodes.data() {
            Fetch::Loading => return text(t!("common.loading")).body().into(),
            Fetch::Failed(error) => return pagination_error(error),
            Fetch::Loaded(episodes) => episodes,
        };

        let cards = grid(episodes.items.iter().map(|episode| {
            let number = u32::from(episode.number);
            let watched = progress.map(|p| number <= p.watched);
            let blur = blur_unwatched_thumbnails && watched != Some(true);
            let on_toggle_watched = progress.filter(|p| p.editable).map(|p| {
                let next = if number <= p.watched {
                    number.saturating_sub(1)
                } else {
                    number
                };
                Message::ToggleWatched(next)
            });
            let card = episode_card(
                episode,
                episode.thumbnail_resource.as_ref().and_then(|resource| {
                    if blur {
                        self.images.blurred_handle(resource)
                    } else {
                        self.images.handle(resource)
                    }
                }),
                watched,
                Message::Selected(episode.clone()),
                on_toggle_watched,
            );
            images::observed(
                card,
                episode.thumbnail_resource.as_ref(),
                Message::ImageVisible,
                Message::ImageHidden,
            )
        }))
        .columns(3)
        .spacing(EPISODE_GRID_SPACING)
        .height(EPISODE_CARD_RATIO);

        let is_loading_more = self.episodes.is_loading_more();
        let item_count = self.episodes.items().count();
        let footer = (is_loading_more || self.episodes.can_load_more()).then(|| {
            let content = if is_loading_more {
                Element::from(
                    container(
                        text(t!("common.loading"))
                            .label()
                            .color(PALETTE.text_muted)
                            .center()
                            .width(Fill),
                    )
                    .width(Fill)
                    .padding([8, 0]),
                )
            } else {
                Element::from(space().height(1))
            };

            sensor(content)
                .key((item_count, is_loading_more))
                .anticipate(LOAD_MORE_MARGIN)
                .on_show(|_| Message::LoadMore)
        });

        let error = self.episodes.error().map(pagination_error);

        column![cards, footer, error].spacing(8).into()
    }

    fn load(&self, cursor: Option<String>) -> Task<Message> {
        let extension = self.extension.extension.clone();
        let series_id = self.series.id.clone();

        Task::perform(
            async move {
                extension
                    .get_series_episodes(&series_id, cursor.as_deref())
                    .await
                    .map_err(|error| Error::extension("load episodes", error))
            },
            Message::Loaded,
        )
    }

    fn load_videos(&self, episode_id: &str) -> (Task<Message>, Handle) {
        let extension = self.extension.extension.clone();
        let series_id = self.series.id.clone();
        let episode_id = episode_id.to_owned();

        let task = Task::perform(
            async move {
                extension
                    .get_series_videos(&series_id, &episode_id)
                    .await
                    .map_err(|error| Error::extension("load videos", error))
            },
            Message::VideosLoaded,
        );
        let (task, handle) = task.abortable();

        (task, handle.abort_on_drop())
    }

    fn play(
        &self,
        media: MediaResource,
        episode_number: u32,
        player_path: PathBuf,
    ) -> Task<Message> {
        let playback = self.playback.clone();
        let extension = self.extension.clone();
        let series = self.series.clone();
        let thumbnail = self
            .series
            .poster_resource
            .as_ref()
            .and_then(|resource| self.images.handle(resource));
        let max_episode = (!self.episodes.can_load_more())
            .then(|| {
                self.episodes
                    .items()
                    .map(|episode| u32::from(episode.number))
                    .max()
            })
            .flatten();

        Task::perform(
            async move {
                playback
                    .play(
                        player_path,
                        media,
                        extension,
                        series,
                        episode_number,
                        thumbnail,
                        max_episode,
                    )
                    .await
            },
            Message::PlayerStarted,
        )
    }
}

fn pagination_error(error: &Error) -> Element<'_, Message> {
    column![
        text(error.to_string()).body(),
        button(text(t!("common.retry")).label())
            .on_press(Message::Retry)
            .padding(10)
            .style(styles::outline_button),
    ]
    .spacing(8)
    .into()
}
