use std::time::Duration;

use iced::animation::Easing;
use iced::widget::{button, column, container, float, image, progress_bar, row, text, transition};
use iced::{padding, Alignment, Animation, Border, ContentFit, Element, Fill, Vector};
use nero_media_proxy::stats::MediaStats;
use rust_i18n::t;

use crate::components::styles;
use crate::components::typography::TextExt;
use crate::icons;
use crate::media::PlaybackStats;
use crate::theme::PALETTE;

const THUMB_SIZE: f32 = 34.0;
const TRANSITION_DURATION: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, Copy)]
pub enum Message {
    Stop,
    Hidden,
}

fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.1} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.0} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

pub fn playback_bar<'a>(visible: bool, playback: &'a PlaybackStats) -> Element<'a, Message> {
    let (source_label, stats_label, progress, is_error) = if let Some(error) = &playback.error {
        ("Error", error.clone(), None, true)
    } else {
        match &playback.stats {
            Some(MediaStats::Torrent(t)) => {
                let ratio = if t.total_bytes > 0 {
                    (t.progress_bytes as f32 / t.total_bytes as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let mbps = t.download_bytes_per_sec as f64 / 1_048_576.0;
                (
                    "Torrent",
                    format!("{mbps:.1} MB/s · {} peers", t.peers_live),
                    Some(ratio),
                    false,
                )
            }
            Some(MediaStats::Http(h)) => {
                let downloaded = format_bytes(h.downloaded_bytes);
                let (label, ratio) = match h.total_bytes.filter(|&total| total > 0) {
                    Some(total) => (
                        format!("{downloaded} / {}", format_bytes(total)),
                        Some((h.downloaded_bytes as f32 / total as f32).clamp(0.0, 1.0)),
                    ),
                    None => (downloaded, None),
                };
                ("HTTP", label, ratio, false)
            }
            Some(MediaStats::Hls(hls)) => (
                "HLS",
                format!(
                    "{} segs · {}",
                    hls.segments_served,
                    format_bytes(hls.downloaded_bytes)
                ),
                None,
                false,
            ),
            None => ("Streaming", t!("common.loading").to_string(), None, false),
        }
    };
    let series_title = if playback.series_title.is_empty() {
        "Playback"
    } else {
        playback.series_title.as_str()
    };
    let file_name = match &playback.stats {
        Some(MediaStats::Torrent(t)) => t.current_file.as_deref(),
        _ => None,
    };
    let thumbnail = playback.thumbnail.clone();

    transition(
        visible,
        || {
            Animation::new(false)
                .duration(TRANSITION_DURATION)
                .easing(Easing::EaseInOut)
        },
        move |animation, now| -> Element<'_, Message> {
            let visibility = animation.interpolate(0.0, 1.0, now);

            let pct_label = progress
                .map(|p| format!("{}%", (p.clamp(0.0, 1.0) * 100.0).round() as u32));
            let center: Element<'_, Message> = if is_error {
                container(text(stats_label.clone()).size(12).color(PALETTE.text))
                    .width(Fill)
                    .center_x(Fill)
                    .into()
            } else {
                let bar_widget = progress_bar(0.0..=1.0, progress.unwrap_or(0.0).clamp(0.0, 1.0))
                    .girth(3.0)
                    .style(|_| progress_bar::Style {
                        background: PALETTE.border.into(),
                        bar: PALETTE.accent.into(),
                        border: Border {
                            radius: 2.0.into(),
                            ..Border::default()
                        },
                    });
                let progress_row = row![
                    pct_label.map(|pct| text(pct).hint()),
                    bar_widget,
                    text(stats_label.clone()).hint(),
                ]
                .spacing(10)
                .width(Fill)
                .align_y(Alignment::Center);

                column![
                    file_name.map(|name| {
                        text(name)
                            .size(12)
                            .color(PALETTE.text)
                            .truncate()
                            .center()
                    }),
                    progress_row,
                ]
                .spacing(2)
                .width(Fill)
                .into()
            };

            let thumb: Element<'_, Message> = match thumbnail.clone() {
                Some(handle) => image(handle)
                    .width(THUMB_SIZE)
                    .height(THUMB_SIZE)
                    .content_fit(ContentFit::Cover)
                    .border_radius(4.0)
                    .into(),
                None => container(icons::play().size(13).color(PALETTE.text))
                    .width(THUMB_SIZE)
                    .height(THUMB_SIZE)
                    .center_x(THUMB_SIZE)
                    .center_y(THUMB_SIZE)
                    .style(|_| container::Style {
                        background: Some(PALETTE.border.into()),
                        border: Border {
                            radius: 4.0.into(),
                            ..Border::default()
                        },
                        ..container::Style::default()
                    })
                    .into(),
            };

            let info = column![
                text(source_label).hint().truncate(),
                text(series_title).size(13).color(PALETTE.text).truncate(),
            ]
            .width(220)
            .align_x(Alignment::Start)
            .spacing(1);

            let right = row![
                thumb,
                info,
                button(icons::x().size(14).color(PALETTE.text))
                    .padding(6)
                    .style(styles::bare_button)
                    .on_press(Message::Stop),
            ]
            .spacing(10)
            .align_y(Alignment::Center);

            let body = container(
                row![center, right]
                    .spacing(28)
                    .align_y(Alignment::Center),
            )
            .width(Fill)
            .padding(padding::vertical(8).horizontal(24))
            .style(|_| container::Style {
                background: Some(PALETTE.raised.into()),
                border: Border::default(),
                ..container::Style::default()
            });

            float(body)
                .translate(move |bounds, _viewport| {
                    Vector::new(0.0, (1.0 - visibility) * bounds.height)
                })
                .into()
        },
    )
    .on_finish(Message::Hidden)
    .into()
}
