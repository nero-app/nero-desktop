#[cfg(any(target_os = "macos", target_os = "windows"))]
mod imp {
    use nero_media_proxy::stats::{
        HlsStats, MediaStats, TorrentState, TorrentStats, TransferStats,
    };
    use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

    pub struct PlaybackTray {
        tray: TrayIcon,
        title_item: MenuItem,
        state_item: MenuItem,
        speed_item: MenuItem,
        progress_item: MenuItem,
        peers_item: MenuItem,
        transfer_item: MenuItem,
        stop_id: MenuId,
    }

    impl PlaybackTray {
        pub fn new(media_title: &str, stats: &MediaStats) -> Option<Self> {
            let menu = Menu::new();
            let title_item = MenuItem::new("", false, None);
            let state_item = MenuItem::new("", false, None);
            let speed_item = MenuItem::new("", false, None);
            let progress_item = MenuItem::new("", false, None);
            let peers_item = MenuItem::new("", false, None);
            let transfer_item = MenuItem::new("", false, None);
            let stop_item = MenuItem::new("Stop Playback", true, None);
            let stop_id = stop_item.id().clone();

            let _ = menu.append(&title_item);
            let _ = menu.append(&state_item);
            let _ = menu.append(&PredefinedMenuItem::separator());
            let _ = menu.append(&speed_item);
            let _ = menu.append(&progress_item);
            let _ = menu.append(&peers_item);
            let _ = menu.append(&transfer_item);
            let _ = menu.append(&PredefinedMenuItem::separator());
            let _ = menu.append(&stop_item);

            let mut builder = TrayIconBuilder::new().with_menu(Box::new(menu));

            #[cfg(target_os = "macos")]
            {
                builder = builder.with_icon_as_template(true);
            }

            let tray = match builder.build() {
                Ok(tray) => tray,
                Err(error) => {
                    tracing::warn!(%error, "failed to create playback tray icon");
                    return None;
                }
            };

            let mut this = Self {
                tray,
                title_item,
                state_item,
                speed_item,
                progress_item,
                peers_item,
                transfer_item,
                stop_id,
            };
            this.update(media_title, stats);
            Some(this)
        }

        pub fn update(&mut self, media_title: &str, stats: &MediaStats) {
            let formatted = format_stats(media_title, stats);

            self.title_item.set_text(formatted.title);
            self.state_item.set_text(formatted.state);
            self.speed_item.set_text(formatted.speed);
            self.progress_item.set_text(formatted.progress);
            self.peers_item.set_text(formatted.peers);
            self.transfer_item.set_text(formatted.transfer);

            let _ = self.tray.set_tooltip(Some(formatted.tooltip));
            #[cfg(target_os = "macos")]
            self.tray.set_title(Some(formatted.bar_title));
        }

        pub fn poll_stop(&self) -> bool {
            let mut stopped = false;
            while let Ok(event) = MenuEvent::receiver().try_recv() {
                if event.id == self.stop_id {
                    stopped = true;
                }
            }
            stopped
        }
    }

    struct FormattedStats {
        bar_title: String,
        tooltip: String,
        title: String,
        state: String,
        speed: String,
        progress: String,
        peers: String,
        transfer: String,
    }

    fn format_stats(media_title: &str, stats: &MediaStats) -> FormattedStats {
        let title = media_title.to_owned();
        match stats {
            MediaStats::Torrent(t) => format_torrent(title, t),
            MediaStats::Http(h) => format_http(title, h),
            MediaStats::Hls(h) => format_hls(title, h),
        }
    }

    fn format_torrent(title: String, stats: &TorrentStats) -> FormattedStats {
        let state_label = match stats.state {
            TorrentState::Initializing => "Initializing",
            TorrentState::Live => {
                if stats.finished {
                    "Seeding"
                } else {
                    "Live"
                }
            }
            TorrentState::Paused => "Paused",
            TorrentState::Error => "Error",
        };
        let dl = format_rate(stats.download_bytes_per_sec);
        let ul = format_rate(stats.upload_bytes_per_sec);
        let ratio = if stats.total_bytes > 0 {
            (stats.progress_bytes as f64 / stats.total_bytes as f64).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let pct = ratio * 100.0;
        let bar = progress_bar(ratio, 10);

        let share_ratio = if stats.progress_bytes > 0 {
            stats.uploaded_bytes as f64 / stats.progress_bytes as f64
        } else {
            0.0
        };

        let bar_title = format!("↓ {dl}");
        let tooltip = format!("{title} · ↓ {dl} · ↑ {ul} · {} peers", stats.peers_live);
        let state = match &stats.time_remaining {
            Some(eta) => format!("Torrent · {state_label} · ETA {eta}"),
            None => format!("Torrent · {state_label}"),
        };
        let speed = format!("↓ {dl}   ↑ {ul}");
        let progress = format!(
            "{bar}  {pct:.1}% · {} / {}",
            format_bytes(stats.progress_bytes),
            format_bytes(stats.total_bytes),
        );
        let peers = format!(
            "Peers: {} live · {} conn · {} queued · {} dead ({} seen)",
            stats.peers_live,
            stats.peers_connecting,
            stats.peers_queued,
            stats.peers_dead,
            stats.peers_seen,
        );
        let transfer = match stats.average_piece_download_ms {
            Some(ms) => format!(
                "Uploaded: {} (ratio {share_ratio:.2}) · Piece: {ms} ms",
                format_bytes(stats.uploaded_bytes),
            ),
            None => format!(
                "Uploaded: {} (ratio {share_ratio:.2})",
                format_bytes(stats.uploaded_bytes),
            ),
        };

        FormattedStats {
            bar_title,
            tooltip,
            title,
            state,
            speed,
            progress,
            peers,
            transfer,
        }
    }

    fn format_http(title: String, stats: &TransferStats) -> FormattedStats {
        let downloaded = format_bytes(stats.downloaded_bytes);
        FormattedStats {
            bar_title: downloaded.clone(),
            tooltip: format!("{title} · HTTP ({downloaded})"),
            title,
            state: String::from("HTTP · Direct Stream"),
            speed: format!("Downloaded: {downloaded}"),
            progress: match stats.total_bytes {
                Some(total) => format!("Size: {}", format_bytes(total)),
                None => String::from("Size: —"),
            },
            peers: String::from("Protocol: HTTP"),
            transfer: String::from("Mode: Proxy stream"),
        }
    }

    fn format_hls(title: String, stats: &HlsStats) -> FormattedStats {
        let downloaded = format_bytes(stats.downloaded_bytes);
        FormattedStats {
            bar_title: format!("{} segs", stats.segments_served),
            tooltip: format!(
                "{title} · HLS ({downloaded}, {} segs)",
                stats.segments_served
            ),
            title,
            state: String::from("HLS · Adaptive Stream"),
            speed: format!("Segments served: {}", stats.segments_served),
            progress: format!("Downloaded: {downloaded}"),
            peers: String::from("Protocol: HLS"),
            transfer: String::from("Mode: Proxy stream"),
        }
    }

    fn progress_bar(ratio: f64, width: usize) -> String {
        let filled = ((ratio * width as f64).round() as usize).min(width);
        let mut s = String::with_capacity(width * 3);
        for _ in 0..filled {
            s.push('█');
        }
        for _ in filled..width {
            s.push('░');
        }
        s
    }

    fn format_rate(bytes_per_sec: u64) -> String {
        format!("{}/s", format_bytes(bytes_per_sec))
    }

    fn format_bytes(bytes: u64) -> String {
        const KB: f64 = 1024.0;
        const MB: f64 = 1024.0 * 1024.0;
        const GB: f64 = 1024.0 * 1024.0 * 1024.0;
        let b = bytes as f64;
        if b >= GB {
            format!("{:.2} GB", b / GB)
        } else if b >= MB {
            format!("{:.1} MB", b / MB)
        } else if b >= KB {
            format!("{:.0} KB", b / KB)
        } else {
            format!("{bytes} B")
        }
    }
}

// TODO: Implement Linux system tray support via StatusNotifierItem (e.g. `ksni`).
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod imp {
    use nero_media_proxy::stats::MediaStats;

    pub struct PlaybackTray;

    impl PlaybackTray {
        pub fn new(_media_title: &str, _stats: &MediaStats) -> Option<Self> {
            None
        }

        pub fn update(&mut self, _media_title: &str, _stats: &MediaStats) {}

        pub fn poll_stop(&self) -> bool {
            false
        }
    }
}

pub use imp::PlaybackTray;
