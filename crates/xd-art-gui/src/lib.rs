//! The xd-art desktop interface, built on gpui. The `xd-art` binary only calls [`run`].
//!
//! Startup does as little as possible before the window is on screen: no image decode,
//! no palettes, no config parsing beyond one small file, no network, no Lua. Files given
//! on the command line (or dropped on the executable, which is the same thing) are
//! decoded on a background thread once the window exists. `docs/performance.md` lists
//! every step.

pub mod actions;
pub mod app;
pub mod commands;
pub mod config;
pub mod crash;
pub mod exporting;
pub mod frames;
pub mod gallery;
pub mod history;
pub mod panels;
pub mod preview;
pub mod resident;
pub mod retouch;
pub mod shell;
pub mod strip;
pub mod studio;
pub mod trace;
pub mod variations;

pub use xd_art_ui::{assets, theme};

use std::path::PathBuf;
use std::time::Instant;

use gpui::{
    App, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size,
};

/// Points in time during startup, kept for the trace and the status bar.
#[derive(Clone, Copy, Debug)]
pub struct Marks {
    /// When `main` started.
    pub start: Instant,
    /// When gpui finished setting up and called back.
    pub platform: Option<Instant>,
    /// When the config file was read.
    pub config: Option<Instant>,
    /// When the window was created.
    pub window: Option<Instant>,
    /// When the first frame was presented.
    pub first_frame: Option<Instant>,
    /// When the first image was decoded.
    pub image: Option<Instant>,
    /// When the first converted image was on screen.
    pub shown: Option<Instant>,
}

/// Starts the application and blocks until it quits.
pub fn run() {
    let start = Instant::now();
    // Only stores a function: nothing is read or written unless the program panics.
    crash::install();
    // Paths only; nothing is opened until the window is up.
    let mut paths: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let resident_flag = paths.iter().any(|p| p.as_os_str() == "--resident");
    paths.retain(|p| p.as_os_str() != "--resident");
    // The one file read before the window: a few hundred bytes of preferences.
    let config = config::load();
    xd_art_text::set(config.language.unwrap_or_else(xd_art_text::detect));
    let config_read = Instant::now();
    trace::mark(start, "config", config_read);
    let server = if resident_flag || config.resident {
        let info = resident::info_path();
        if info.as_deref().is_some_and(|i| resident::send(i, &paths)) {
            trace::mark(start, "handed over", Instant::now());
            return;
        }
        info.and_then(|i| resident::listen(&i))
    } else {
        None
    };
    Application::new()
        .with_assets(assets::Assets)
        .run(move |cx: &mut App| {
            let platform = Instant::now();
            trace::mark(start, "platform", platform);
            theme::Theme::set(theme::Variant::from_index(config.theme), cx);
            actions::bind(cx);
            studio::keys::bind(cx, &studio::prefs::Prefs::decode(&config.studio).keys);
            let bounds = Bounds::centered(None, size(px(1280.0), px(800.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("xd-art".into()),
                    ..Default::default()
                }),
                window_min_size: Some(size(px(640.0), px(420.0))),
                ..Default::default()
            };
            let marks = Marks {
                start,
                platform: Some(platform),
                config: Some(config_read),
                window: None,
                first_frame: None,
                image: None,
                shown: None,
            };
            let opened = cx.open_window(options, move |window, cx| {
                let root = cx.new(|cx| {
                    let mut root = app::Root::new(marks, config, window, cx);
                    root.build_controls(cx);
                    root
                });
                if let Some(server) = server {
                    root.update(cx, |root, cx| root.become_resident(server, window, cx));
                }
                let handle = root.clone();
                window
                    .on_next_frame(move |_, cx| handle.update(cx, |root, cx| root.first_frame(cx)));
                // The decode runs on a background thread, so starting it now cannot delay
                // the window; it only has to wait for the window to exist.
                if !paths.is_empty() {
                    root.update(cx, |root, cx| root.open_many(paths, window, cx));
                }
                cx.new(|_| shell::Shell::new(root))
            });
            if let Err(err) = opened {
                eprintln!("could not open window: {err}");
                cx.quit();
            }
        });
}
