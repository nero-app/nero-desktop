use iced::widget::{button, column, container, grid, sensor, space, text};
use iced::{Element, Fill, Task};
use nero_extensions::types::{RelatedSeriesPage, Series};
use nero_extensions::Extractor;
use rust_i18n::t;

use crate::components::styles;
use crate::components::typography::TextExt;
use crate::error::{Error, Result};
use crate::extensions::LoadedExtension;
use crate::fetch::Fetch;
use crate::images::{self, Images};
use crate::pagination::{Paginated, LOAD_MORE_MARGIN};
use crate::screens::{Action, Route};
use crate::theme::PALETTE;
use crate::widgets::card::{series_card, SERIES_CARD_RATIO, SERIES_GRID_SPACING};

pub struct Related {
    extension: LoadedExtension,
    series_id: String,
    images: Images,

    related: Paginated<RelatedSeriesPage>,
    started: bool,
}

#[derive(Debug, Clone)]
pub enum Message {
    Loaded(Result<RelatedSeriesPage>),
    ImageVisible(nero_extensions::types::MediaResource),
    ImageHidden(nero_extensions::types::MediaResource),
    ImagesLoaded,
    LoadMore,
    Retry,
    Open(Box<Series>),
}

impl Related {
    pub fn new(images: Images, extension: LoadedExtension, series_id: String) -> Self {
        Self {
            extension,
            series_id,
            images,
            related: Paginated::default(),
            started: false,
        }
    }

    pub fn ensure_loaded(&mut self) -> Task<Message> {
        if self.started {
            return Task::none();
        }
        self.started = true;
        self.load(None)
    }

    pub fn update(&mut self, message: Message) -> Action<Message> {
        match message {
            Message::Loaded(result) => {
                self.related.loaded(result);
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
                let Some(cursor) = self.related.start_loading_more() else {
                    return Action::None;
                };
                Action::run(self.load(Some(cursor)))
            }
            Message::Retry => {
                let Some(cursor) = self.related.retry() else {
                    return Action::None;
                };
                Action::run(self.load(cursor))
            }
            Message::Open(series) => Action::Navigate(Route::Series {
                extension: Box::new(self.extension.clone()),
                series,
            }),
        }
    }

    pub fn view(&self) -> Element<'_, Message> {
        let related = match self.related.data() {
            Fetch::Loading => return text(t!("common.loading")).body().into(),
            Fetch::Failed(error) => return pagination_error(error),
            Fetch::Loaded(related) => related,
        };

        let cards = grid(related.items.iter().map(|item| {
            let card = series_card(
                &item.series,
                item.series
                    .poster_resource
                    .as_ref()
                    .and_then(|resource| self.images.handle(resource)),
                Message::Open(Box::new(item.series.clone())),
            );
            images::observed(
                card,
                item.series.poster_resource.as_ref(),
                Message::ImageVisible,
                Message::ImageHidden,
            )
        }))
        .columns(4)
        .spacing(SERIES_GRID_SPACING)
        .height(SERIES_CARD_RATIO);

        let is_loading_more = self.related.is_loading_more();
        let item_count = self.related.items().count();
        let footer = (is_loading_more || self.related.can_load_more()).then(|| {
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

        let error = self.related.error().map(pagination_error);

        column![cards, footer, error].spacing(8).into()
    }

    fn load(&self, cursor: Option<String>) -> Task<Message> {
        let extension = self.extension.extension.clone();
        let series_id = self.series_id.clone();

        Task::perform(
            async move {
                extension
                    .get_related_series(&series_id, cursor.as_deref())
                    .await
                    .map_err(|error| Error::extension("load related series", error))
            },
            Message::Loaded,
        )
    }
}

fn pagination_error(error: &Error) -> Element<'_, Message> {
    column![
        text(error.to_string()).body(),
        button(text(t!("common.retry")).label())
            .on_press(Message::Retry)
            .style(styles::outline_button),
    ]
    .spacing(8)
    .into()
}
