use std::collections::HashMap;
use std::time::{Duration, Instant};

use iced::widget::scrollable::{Direction, Scrollbar};
use iced::widget::{
    button, column, container, image, responsive, row, scrollable, space, stack, svg, text,
};
use iced::{Center, Color, ContentFit, Element, Fill, Length, Subscription, Task, border};
use nero_extensions::Discover;
use nero_extensions::types::{MediaResource, Section, Series, SeriesPage, Spotlight};
use rust_i18n::t;

use crate::components::image::cover;
use crate::components::layout::{media_layout, scroll_padding, vertical_scroll};
use crate::components::styles;
use crate::components::typography::{self, TextExt};
use crate::error::{Error, Result};
use crate::extensions::{LoadedExtension, Registry};
use crate::fetch::Fetch;
use crate::icons;
use crate::images::{self, Images};
use crate::screens::{Action, Route};
use crate::theme::PALETTE;
use crate::widgets::card::{SERIES_GRID_SPACING, series_card};

const SHOCKED_CAT: &[u8] = include_bytes!("../../assets/shocked_cat.svg");
const CAT_SIZE: f32 = 326.0;
const BANNER_HEIGHT: f32 = 180.0;
const CAROUSEL_INTERVAL: Duration = Duration::from_secs(6);
const TRANSITION_DURATION: Duration = Duration::from_millis(450);
const VISIBLE_PER_COLLECTION: usize = 4;

#[derive(Default)]
pub struct Home {
    state: Option<Box<Active>>,
}

struct Active {
    extension: LoadedExtension,
    images: Images,
    sections: Fetch<Vec<Section>>,
    collections: HashMap<String, Fetch<SeriesPage>>,
    featured_index: usize,
    previous_featured: Option<usize>,
    transition_started: Option<Instant>,
    transition_progress: f32,
}

#[derive(Debug, Clone)]
pub enum Message {
    SectionsLoaded(Result<Vec<Section>>),
    CollectionLoaded(String, Result<SeriesPage>),
    ImagesLoaded,
    NextFeatured,
    SelectFeatured(usize),
    Tick(Instant),
    ImageVisible(MediaResource),
    ImageHidden(MediaResource),
    Open(Box<Series>),
    Search,
}

impl Home {
    pub fn new(registry: &Registry, images: Images) -> (Self, Task<Message>) {
        let Some(extension) = registry
            .values()
            .into_iter()
            .find(|ext| ext.extension.supports_discover())
        else {
            return (Self::default(), Task::none());
        };

        let wasm = extension.extension.clone();
        let load = Task::perform(
            async move {
                wasm.get_sections()
                    .await
                    .map_err(|error| Error::extension("load discover sections", error))
            },
            Message::SectionsLoaded,
        );

        (
            Self {
                state: Some(Box::new(Active {
                    extension,
                    images,
                    sections: Fetch::Loading,
                    collections: HashMap::new(),
                    featured_index: 0,
                    previous_featured: None,
                    transition_started: None,
                    transition_progress: 1.0,
                })),
            },
            load,
        )
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let Some(state) = &self.state else {
            return Subscription::none();
        };
        let mut subs = Vec::new();
        if state.featured_count() > 1 {
            subs.push(iced::time::every(CAROUSEL_INTERVAL).map(|_| Message::NextFeatured));
        }
        if state.transition_started.is_some() {
            subs.push(iced::window::frames().map(Message::Tick));
        }
        Subscription::batch(subs)
    }

    pub fn update(&mut self, message: Message) -> Action<Message> {
        if matches!(message, Message::Search) {
            return Action::Navigate(Route::Search);
        }

        let Some(state) = &mut self.state else {
            return Action::None;
        };

        match message {
            Message::SectionsLoaded(result) => Action::run(state.on_sections_loaded(result)),
            Message::CollectionLoaded(id, result) => {
                Action::run(state.on_collection_loaded(id, result))
            }
            Message::ImageVisible(resource) => {
                Action::run(state.images.acquire(resource, Message::ImagesLoaded))
            }
            Message::ImageHidden(resource) => {
                state.images.release(&resource);
                Action::None
            }
            Message::ImagesLoaded => Action::None,
            Message::NextFeatured => {
                state.next_featured();
                Action::None
            }
            Message::SelectFeatured(index) => {
                state.select_featured(index);
                Action::None
            }
            Message::Tick(now) => {
                state.tick_transition(now);
                Action::None
            }
            Message::Open(series) => Action::Navigate(Route::Series {
                extension: Box::new(state.extension.clone()),
                series,
            }),
            Message::Search => unreachable!(),
        }
    }

    pub fn view(&self) -> Element<'_, Message> {
        let Some(state) = &self.state else {
            return empty_view();
        };

        let media = state.featured_view();

        let body: Element<'_, Message> = match &state.sections {
            Fetch::Loading => text(t!("common.loading")).body().into(),
            Fetch::Failed(error) => text(error.to_string()).body().into(),
            Fetch::Loaded(sections) => {
                let mut rows: Vec<Element<'_, Message>> = Vec::new();
                for section in sections {
                    match section {
                        Section::Featured(_) => {}
                        Section::Collection(collection) => {
                            rows.push(state.collection_view(&collection.id, &collection.title));
                        }
                        Section::Spotlight(spotlight) => {
                            rows.push(state.spotlight_view(spotlight));
                        }
                    }
                }
                column(rows).spacing(12).width(Fill).into()
            }
        };

        let content = scrollable(container(body).padding(scroll_padding()))
            .direction(vertical_scroll())
            .style(styles::thin_scrollable)
            .width(Fill)
            .height(Fill);

        media_layout(media, content).into()
    }
}

impl Active {
    fn on_sections_loaded(&mut self, result: Result<Vec<Section>>) -> Task<Message> {
        self.featured_index = 0;

        let task = match &result {
            Ok(sections) => {
                let images = Task::batch(
                    sections
                        .iter()
                        .flat_map(section_resources)
                        .map(|resource| self.images.acquire(resource, Message::ImagesLoaded)),
                );
                let collections = sections.iter().filter_map(|section| match section {
                    Section::Collection(collection) => {
                        Some(self.load_collection(collection.id.clone()))
                    }
                    _ => None,
                });
                Task::batch(std::iter::once(images).chain(collections))
            }
            Err(_) => Task::none(),
        };

        self.sections = result.into();
        task
    }

    fn on_collection_loaded(&mut self, id: String, result: Result<SeriesPage>) -> Task<Message> {
        self.collections.insert(id, result.into());
        Task::none()
    }

    fn load_collection(&mut self, id: String) -> Task<Message> {
        self.collections.insert(id.clone(), Fetch::Loading);
        let wasm = self.extension.extension.clone();
        Task::perform(
            async move {
                let result = wasm
                    .get_collection(&id, None)
                    .await
                    .map_err(|error| Error::extension("load collection", error));
                (id, result)
            },
            |(id, result)| Message::CollectionLoaded(id, result),
        )
    }

    fn next_featured(&mut self) {
        let count = self.featured_count();
        if count > 1 {
            self.start_transition((self.featured_index + 1) % count);
        }
    }

    fn select_featured(&mut self, index: usize) {
        if index < self.featured_count() && index != self.featured_index {
            self.start_transition(index);
        }
    }

    fn tick_transition(&mut self, now: Instant) {
        let Some(started) = self.transition_started else {
            return;
        };
        let elapsed = now.saturating_duration_since(started).as_secs_f32();
        let t = (elapsed / TRANSITION_DURATION.as_secs_f32()).clamp(0.0, 1.0);
        // Ease-out cubic
        self.transition_progress = 1.0 - (1.0 - t).powi(3);
        if t >= 1.0 {
            self.transition_started = None;
            self.previous_featured = None;
            self.transition_progress = 1.0;
        }
    }

    fn featured_series(&self) -> &[Series] {
        self.sections
            .loaded()
            .and_then(|sections| {
                sections.iter().find_map(|section| match section {
                    Section::Featured(series) if !series.is_empty() => Some(series.as_slice()),
                    _ => None,
                })
            })
            .unwrap_or(&[])
    }

    fn featured_count(&self) -> usize {
        self.featured_series().len()
    }

    fn start_transition(&mut self, next: usize) {
        self.previous_featured = Some(self.featured_index);
        self.featured_index = next;
        self.transition_started = Some(Instant::now());
        self.transition_progress = 0.0;
    }

    fn featured_view(&self) -> Element<'_, Message> {
        let series_list = self.featured_series();
        let active = self.featured_index % series_list.len().max(1);
        let Some(series) = series_list.get(active) else {
            return placeholder_media();
        };

        let current_handle = series
            .poster_resource
            .as_ref()
            .and_then(|resource| self.images.handle(resource));

        let current_layer: Element<'_, Message> = match current_handle {
            Some(handle) if self.previous_featured.is_some() => image(handle)
                .width(Fill)
                .height(Fill)
                .content_fit(ContentFit::Cover)
                .border_radius(8.0)
                .opacity(self.transition_progress)
                .into(),
            other => cover(other, 8.0, 72.0),
        };

        let poster_content: Element<'_, Message> = if let Some(prev_series) = self
            .previous_featured
            .and_then(|prev_idx| series_list.get(prev_idx))
        {
            let prev_handle = prev_series
                .poster_resource
                .as_ref()
                .and_then(|resource| self.images.handle(resource));
            stack![cover(prev_handle, 8.0, 72.0), current_layer]
                .width(Fill)
                .height(Fill)
                .into()
        } else {
            current_layer
        };

        let poster_btn: Element<'_, Message> = button(poster_content)
            .on_press(Message::Open(Box::new(series.clone())))
            .padding(0)
            .width(Fill)
            .height(Fill)
            .style(styles::bare_button)
            .into();

        if series_list.len() <= 1 {
            return poster_btn;
        }

        let dots = row((0..series_list.len()).map(|index| {
            let is_active = index == active;
            button(container(space()).width(6.5).height(6.5).style(move |_| {
                container::Style {
                    background: Some(
                        if is_active {
                            Color::WHITE
                        } else {
                            Color::from_rgba(1.0, 1.0, 1.0, 0.45)
                        }
                        .into(),
                    ),
                    border: border::rounded(3.25),
                    ..container::Style::default()
                }
            }))
            .on_press(Message::SelectFeatured(index))
            .padding(1)
            .style(styles::bare_button)
            .into()
        }))
        .spacing(3)
        .align_y(Center);

        let indicator = container(container(dots).padding([4, 7]).style(|_| container::Style {
            background: Some(Color::from_rgba(0.0, 0.0, 0.0, 0.35).into()),
            border: border::rounded(999.0),
            ..container::Style::default()
        }))
        .width(Fill)
        .height(Fill)
        .align_bottom(Fill)
        .center_x(Fill)
        .padding(10);

        stack![poster_btn, indicator]
            .width(Fill)
            .height(Fill)
            .into()
    }

    fn collection_view<'a>(&'a self, id: &'a str, title: &'a str) -> Element<'a, Message> {
        let items: Element<'a, Message> = match self.collections.get(id) {
            None | Some(Fetch::Loading) => text(t!("common.loading")).body().into(),
            Some(Fetch::Failed(error)) => text(error.to_string()).body().into(),
            Some(Fetch::Loaded(page)) => {
                let spacing = SERIES_GRID_SPACING;
                let count = VISIBLE_PER_COLLECTION as f32;

                container(responsive(move |size| {
                    let card_width = ((size.width - spacing * (count - 1.0)) / count).max(100.0);
                    let card_height = (card_width * 1.65).min(size.height);

                    let cards = row(page.items.iter().map(|series| {
                        let card = series_card(
                            series,
                            series
                                .poster_resource
                                .as_ref()
                                .and_then(|resource| self.images.handle(resource)),
                            Message::Open(Box::new(series.clone())),
                        );
                        container(images::observed(
                            card,
                            series.poster_resource.as_ref(),
                            Message::ImageVisible,
                            Message::ImageHidden,
                        ))
                        .width(card_width)
                        .height(card_height)
                        .into()
                    }))
                    .spacing(spacing);

                    scrollable(cards)
                        .direction(Direction::Horizontal(Scrollbar::hidden()))
                        .width(Fill)
                }))
                .width(Fill)
                .height(Length::Fixed(240.0))
                .into()
            }
        };

        column![text(title).section(), items]
            .spacing(8)
            .width(Fill)
            .into()
    }

    fn spotlight_view<'a>(&'a self, spotlight: &'a Spotlight) -> Element<'a, Message> {
        if let Some(banner) = &spotlight.media_resource {
            let handle = self.images.handle(banner);
            return button(
                container(cover(handle, 8.0, 48.0))
                    .width(Fill)
                    .height(BANNER_HEIGHT),
            )
            .on_press(Message::Open(Box::new(spotlight.series.clone())))
            .padding(0)
            .width(Fill)
            .style(styles::bare_button)
            .into();
        }

        let poster = spotlight
            .series
            .poster_resource
            .as_ref()
            .and_then(|resource| self.images.handle(resource));

        let synopsis = text(spotlight.series.synopsis.as_deref().unwrap_or_default())
            .body()
            .line_height(typography::LINE_HEIGHT)
            .width(Fill)
            .height(Length::Fixed(
                typography::BODY * typography::LINE_HEIGHT * 4.0,
            ))
            .wrapping(text::Wrapping::WordOrGlyph)
            .ellipsis(text::Ellipsis::End);

        let watch_now = button(
            container(
                row![
                    icons::play().size(18).color(PALETTE.on_accent),
                    text(t!("media.start_watching")).body(),
                ]
                .spacing(8)
                .align_y(Center),
            )
            .center_x(Fill),
        )
        .on_press(Message::Open(Box::new(spotlight.series.clone())))
        .padding(10)
        .width(Fill)
        .style(styles::primary_button);

        container(
            row![
                container(cover(poster, 6.0, 48.0))
                    .width(140.0)
                    .height(210.0),
                column![
                    text(&spotlight.series.titles.canonical).section(),
                    synopsis,
                    watch_now,
                ]
                .spacing(12)
                .width(Fill),
            ]
            .spacing(16)
            .align_y(Center),
        )
        .padding(12)
        .width(Fill)
        .style(|_| container::Style {
            background: Some(PALETTE.raised.into()),
            border: border::rounded(8.0),
            ..container::Style::default()
        })
        .into()
    }
}

fn placeholder_media<'a>() -> Element<'a, Message> {
    container(space())
        .width(Fill)
        .height(Fill)
        .style(|_| container::Style {
            background: Some(PALETTE.placeholder.into()),
            border: border::rounded(16.0),
            ..container::Style::default()
        })
        .into()
}

fn section_resources(section: &Section) -> Vec<MediaResource> {
    match section {
        Section::Featured(series) => series
            .iter()
            .filter_map(|item| item.poster_resource.clone())
            .collect(),
        Section::Spotlight(spotlight) => spotlight
            .media_resource
            .clone()
            .or_else(|| spotlight.series.poster_resource.clone())
            .into_iter()
            .collect(),
        Section::Collection(_) => Vec::new(),
    }
}

fn empty_view<'a>() -> Element<'a, Message> {
    let search = button(
        container(
            row![
                icons::search().size(20).color(PALETTE.on_accent),
                text(t!("media.search_placeholder")).body(),
            ]
            .spacing(8)
            .align_y(Center),
        )
        .center_x(Fill),
    )
    .on_press(Message::Search)
    .padding(10)
    .width(Fill)
    .style(styles::primary_button);

    let feed = column![
        svg(svg::Handle::from_memory(SHOCKED_CAT))
            .width(CAT_SIZE)
            .height(CAT_SIZE),
        text(t!("common.error_title")).body().center().width(Fill),
        text(t!("common.empty")).body().center().width(Fill),
        search,
    ]
    .spacing(8)
    .align_x(Center)
    .padding([0, 32]);

    media_layout(placeholder_media(), container(feed).center(Fill)).into()
}
