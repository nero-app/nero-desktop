use iced::widget::{
    button, column, container, pick_list, rich_text, row, scrollable, span, text, text_input,
};
use iced::{padding, Center, Color, Element, Fill, Font};
use rust_i18n::t;

use crate::components::layout::{scroll_padding, vertical_scroll};
use crate::components::styles;
use crate::components::typography::TextExt;
use crate::logs::{LogEntry, LogHandle, LogLevel};
use crate::theme::PALETTE;

pub struct Logs {
    handle: LogHandle,
    entries: Vec<LogEntry>,
    last_version: u64,
    filter: String,
}

#[derive(Debug, Clone)]
pub enum Message {
    Refresh,
    LevelSelected(LogLevel),
    FilterChanged(String),
    Clear,
}

impl Logs {
    pub fn new(handle: LogHandle) -> Self {
        let last_version = handle.version();
        let entries = handle.entries();
        Self {
            handle,
            entries,
            last_version,
            filter: String::new(),
        }
    }

    pub fn update(&mut self, message: Message) {
        match message {
            Message::Refresh => {
                let version = self.handle.version();
                if version != self.last_version {
                    self.last_version = version;
                    self.entries = self.handle.entries();
                }
            }
            Message::LevelSelected(level) => {
                self.handle.set_level(level);
                self.last_version = self.handle.version();
                self.entries = self.handle.entries();
            }
            Message::FilterChanged(filter) => {
                self.filter = filter;
            }
            Message::Clear => {
                self.handle.clear();
                self.last_version = self.handle.version();
                self.entries.clear();
            }
        }
    }

    pub fn view(&self) -> Element<'_, Message> {
        let level = self.handle.level();
        let needle = self.filter.trim().to_lowercase();

        let placeholder = match t!("logs.filter_placeholder") {
            std::borrow::Cow::Borrowed(text) => text,
            std::borrow::Cow::Owned(_) => "Filter...",
        };

        let toolbar = row![
            text_input(placeholder, &self.filter)
                .on_input(Message::FilterChanged)
                .padding([6, 10])
                .width(Fill)
                .style(styles::text_field),
            pick_list(Some(level), LogLevel::ALL, ToString::to_string)
                .on_select(Message::LevelSelected)
                .padding([6, 10])
                .style(styles::select),
            button(text(t!("logs.clear")).label())
                .on_press(Message::Clear)
                .padding([6, 12])
                .style(styles::outline_button),
        ]
        .spacing(8)
        .align_y(Center);

        let filtered: Vec<&LogEntry> = self
            .entries
            .iter()
            .filter(|entry| entry.level <= level)
            .filter(|entry| {
                needle.is_empty()
                    || entry.target.to_lowercase().contains(&needle)
                    || entry.spans.to_lowercase().contains(&needle)
                    || entry.message.to_lowercase().contains(&needle)
            })
            .collect();

        let list: Element<'_, Message> = if filtered.is_empty() {
            container(text(t!("logs.empty")).hint()).center(Fill).into()
        } else {
            let rows = column(filtered.into_iter().map(entry_row))
                .spacing(4)
                .padding(scroll_padding());

            scrollable(rows)
                .direction(vertical_scroll())
                .style(styles::thin_scrollable)
                .width(Fill)
                .height(Fill)
                .into()
        };

        container(column![toolbar, list].spacing(12))
            .width(Fill)
            .height(Fill)
            .padding(padding::all(16))
            .into()
    }
}

fn entry_row(entry: &LogEntry) -> Element<'_, Message> {
    let (level_label, level_color) = match entry.level {
        LogLevel::Error => ("ERROR", Color::from_rgb(0.80, 0.18, 0.18)),
        LogLevel::Warn => (" WARN", Color::from_rgb(0.75, 0.45, 0.05)),
        LogLevel::Info => (" INFO", Color::from_rgb(0.12, 0.55, 0.28)),
        LogLevel::Debug => ("DEBUG", Color::from_rgb(0.18, 0.42, 0.78)),
        LogLevel::Trace => ("TRACE", Color::from_rgb(0.58, 0.25, 0.72)),
    };

    let mono_bold = Font {
        weight: iced::font::Weight::Bold,
        ..Font::MONOSPACE
    };

    let mut spans: Vec<text::Span<'_, ()>> = vec![
        span(format!("{} ", entry.formatted_time()))
            .font(Font::MONOSPACE)
            .color(PALETTE.text_muted),
        span(format!("{level_label} "))
            .font(mono_bold)
            .color(level_color),
    ];

    if !entry.spans.is_empty() {
        spans.push(
            span(format!("{}: ", entry.spans))
                .font(mono_bold)
                .color(PALETTE.text_control),
        );
    }

    spans.push(
        span(format!("{}: ", entry.target))
            .font(Font::MONOSPACE)
            .color(PALETTE.text_muted),
    );
    spans.push(span(&entry.message).font(Font::MONOSPACE));

    rich_text(spans).size(12).width(Fill).into()
}
