#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod components;
mod error;
mod extensions;
mod fetch;
mod file_store;
mod i18n;
mod icons;
mod images;
mod interactions;
mod logs;
mod media;
mod pagination;
mod picker;
mod player;
mod preferences;
mod screens;
mod server;
mod theme;
mod widgets;

use rust_i18n::i18n;

use crate::app::State;

i18n!("locales", fallback = "en");

fn main() -> iced::Result {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let logs = logs::init();

    let app = iced::daemon(move || State::new(logs.clone()), State::update, State::view)
        .title(State::title)
        .subscription(State::subscription)
        .theme(theme::nero())
        .default_font(theme::UI_FONT)
        .font(icons::FONT);

    theme::UI_FONTS
        .into_iter()
        .fold(app, |app, font| app.font(font))
        .run()
}
