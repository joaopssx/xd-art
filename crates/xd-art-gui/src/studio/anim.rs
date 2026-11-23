//! Playing the animation, and the preview of it at 1x, 2x or 4x.
//!
//! The player walks the frames of the whole animation, or of one tag in the tag's
//! direction, waiting each frame's duration divided by the speed. The canvas, the
//! timeline and the preview all show the frame it is on. The preview lives in a dock
//! panel and can also be opened in a small window of its own, so it stays visible
//! next to a zoomed canvas.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyElement, App, Bounds, Context, Corners, Entity, Pixels, RenderImage, Window, canvas, div,
    point, prelude::*, px, size,
};
use image::{Frame, RgbaImage};
use xd_art_doc::color;
use xd_art_doc::image::Image;
use xd_art_doc::sprite::Sprite;
use xd_art_text::{fill, mark, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;

/// Playback speeds offered, as factors.
pub const SPEEDS: [f32; 5] = [0.25, 0.5, 1.0, 2.0, 4.0];

/// Largest side of the preview image, in pixels, whatever the scale.
pub const MAX_SIDE: u32 = 1024;

/// Keeps playback on time: every frame is due a fixed time after the one before, from
/// when playback started, so the time spent drawing does not add up into drift. After
/// a stall longer than [`Clock::STALL`] (a hidden window, a long recomposite) it starts
/// counting again from now instead of rushing through the frames it missed.
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    due: std::time::Instant,
}

impl Clock {
    /// How late playback may fall before the clock gives up catching up.
    pub const STALL: Duration = Duration::from_millis(250);

    /// A clock starting at `now`.
    #[must_use]
    pub fn new(now: std::time::Instant) -> Self {
        Self { due: now }
    }

    /// How long to wait, at `now`, for the next frame, which comes `wait` after the
    /// last one was due.
    pub fn next(&mut self, wait: Duration, now: std::time::Instant) -> Duration {
        if now.saturating_duration_since(self.due) > Self::STALL {
            self.due = now;
        }
        self.due += wait;
        self.due.saturating_duration_since(now)
    }
}

/// What is playing and how.
#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    /// Frames are moving.
    pub playing: bool,
    /// Start over at the end.
    pub looped: bool,
    /// Index into [`SPEEDS`].
    pub speed: usize,
    /// Only this tag's frames, in its direction.
    pub tag: Option<usize>,
    /// Where in the play order it is.
    pos: usize,
    /// Milliseconds played since it started, as the frames' durations add up.
    pub played: u64,
    /// Times the tag played through so far.
    rounds: u16,
    /// Go back to where playback started when it stops.
    pub rewind: bool,
    /// The frame playback started from.
    from: usize,
}

impl Default for Player {
    fn default() -> Self {
        Self {
            playing: false,
            looped: true,
            speed: 2,
            tag: None,
            pos: 0,
            played: 0,
            rounds: 0,
            rewind: false,
            from: 0,
        }
    }
}

impl Player {
    /// Starts from `frame`, or from the start of the order when it is not in it.
    pub fn start(&mut self, s: &Sprite, frame: usize) {
        let order = s.play_order(self.tag);
        self.pos = order.iter().position(|&f| f == frame).unwrap_or(0);
        self.played = 0;
        self.rounds = 0;
        self.from = frame;
        self.playing = true;
    }

    /// Stops; returns the frame to show, the one playback started from, when it
    /// rewinds.
    pub fn stop(&mut self) -> Option<usize> {
        let was = std::mem::replace(&mut self.playing, false);
        (was && self.rewind).then_some(self.from)
    }

    /// The frame to show now.
    #[must_use]
    pub fn frame(&self, s: &Sprite) -> usize {
        let order = s.play_order(self.tag);
        order.get(self.pos).copied().unwrap_or(0)
    }

    /// How long the current frame stays, at the chosen speed.
    #[must_use]
    pub fn wait(&self, s: &Sprite) -> Duration {
        let ms = s.frames().get(self.frame(s)).map_or(100, |f| f.duration);
        let k = f64::from(SPEEDS[self.speed.min(SPEEDS.len() - 1)]);
        Duration::from_micros(((f64::from(ms) * 1000.0 / k).round() as u64).max(1000))
    }

    /// Goes to the next frame; returns `false` and stops at the end of an unlooped
    /// play.
    pub fn advance(&mut self, s: &Sprite) -> bool {
        let order = s.play_order(self.tag);
        let ms = s
            .frames()
            .get(self.frame(s))
            .map_or(0, |f| u64::from(f.duration));
        self.played += ms;
        if self.pos + 1 < order.len() {
            self.pos += 1;
            return true;
        }
        // A tag with a repeat count stops after that many rounds, loop or not.
        self.rounds = self.rounds.saturating_add(1);
        let repeat = self
            .tag
            .and_then(|i| s.tags().get(i))
            .map_or(0, |t| t.repeat);
        if repeat > 0 && self.rounds >= repeat {
            self.playing = false;
            return false;
        }
        if self.looped || repeat > 0 {
            self.pos = 0;
            true
        } else {
            self.playing = false;
            false
        }
    }
}

/// `img` scaled up `k` times with every pixel a `k` by `k` square, over a checkerboard,
/// in the BGRA order gpui wants.
#[must_use]
pub fn upscale(img: &Image, k: u32, checker: [[u8; 3]; 2]) -> RgbaImage {
    let k = k.max(1);
    sample(img, (img.width() * k, img.height() * k), checker)
}

/// `img` drawn at `size`, each output pixel taking the sprite pixel under its center
/// (nearest, so pixels stay sharp at any size), over a checkerboard, as BGRA.
#[must_use]
pub fn sample(img: &Image, size: (u32, u32), checker: [[u8; 3]; 2]) -> RgbaImage {
    let (w, h) = (size.0.max(1), size.1.max(1));
    let mut out = RgbaImage::new(w, h);
    let (iw, ih) = (u64::from(img.width()), u64::from(img.height()));
    for (x, y, p) in out.enumerate_pixels_mut() {
        let sx = ((u64::from(x) * 2 + 1) * iw / (u64::from(w) * 2)) as u32;
        let sy = ((u64::from(y) * 2 + 1) * ih / (u64::from(h) * 2)) as u32;
        let c = color::unpack(img.at(sx, sy));
        let under = checker[usize::from(((x >> 3) + (y >> 3)) & 1 == 1)];
        let a = u32::from(c[3]);
        let mix =
            |i: usize| ((u32::from(c[i]) * a + u32::from(under[i]) * (255 - a) + 127) / 255) as u8;
        *p = image::Rgba([mix(2), mix(1), mix(0), 255]);
    }
    out
}

/// The largest of `want`, halved as needed, that keeps the image within [`MAX_SIDE`].
#[must_use]
pub fn fit_scale(w: u32, h: u32, want: u32) -> u32 {
    let mut k = want.max(1);
    while k > 1 && (w * k > MAX_SIDE || h * k > MAX_SIDE) {
        k /= 2;
    }
    k
}

/// Recent preview pictures of one document version, so playing a loop composites each
/// frame once. Kept up to [`CACHE_BYTES`] of pixels; the oldest go first, and they all
/// go when the document, its version or the picture size change.
pub struct FrameCache<T> {
    /// Document, version and size the entries were made for.
    of: Option<(usize, u64, (u32, u32))>,
    entries: std::collections::VecDeque<(usize, T)>,
}

impl<T> Default for FrameCache<T> {
    fn default() -> Self {
        Self {
            of: None,
            entries: std::collections::VecDeque::new(),
        }
    }
}

/// Pixel memory the preview cache may hold.
pub const CACHE_BYTES: u64 = 64 << 20;

impl<T: Clone> FrameCache<T> {
    /// The entry for `frame`, made with `make` when missing; also returns what was
    /// dropped to make room or because it went out of date.
    pub fn get(
        &mut self,
        of: (usize, u64, (u32, u32)),
        frame: usize,
        make: impl FnOnce() -> T,
    ) -> (T, Vec<T>) {
        let mut dropped = Vec::new();
        if self.of != Some(of) {
            dropped.extend(self.entries.drain(..).map(|(_, v)| v));
            self.of = Some(of);
        }
        if let Some(i) = self.entries.iter().position(|(f, _)| *f == frame) {
            return (self.entries[i].1.clone(), dropped);
        }
        let (w, h) = of.2;
        let cap = (CACHE_BYTES / (u64::from(w.max(1)) * u64::from(h.max(1)) * 4)).clamp(1, 512);
        while self.entries.len() as u64 >= cap {
            if let Some((_, v)) = self.entries.pop_front() {
                dropped.push(v);
            }
        }
        let v = make();
        self.entries.push_back((frame, v.clone()));
        (v, dropped)
    }
}

/// The preview image, made again only when the frame, the scale or the sprite changed;
/// recent frames are kept (see [`FrameCache`]).
#[derive(Default)]
pub struct Shown {
    cache: FrameCache<Arc<RenderImage>>,
}

impl Shown {
    /// The image for document `doc` showing frame `frame` at `size` pixels, and the
    /// old images to drop.
    pub fn get(
        &mut self,
        doc: usize,
        s: &Sprite,
        frame: usize,
        size: (u32, u32),
        checker: [[u8; 3]; 2],
    ) -> (Arc<RenderImage>, Vec<Arc<RenderImage>>) {
        self.cache
            .get((doc, s.history().version(), size), frame, || {
                let img = xd_art_paint::compose::frame_image(s, frame);
                Arc::new(RenderImage::new(vec![Frame::new(sample(
                    &img, size, checker,
                ))]))
            })
    }
}

/// Paints `img` at its size in device pixels, centered, and drops `retired`.
pub(crate) fn picture(img: Arc<RenderImage>, retired: Vec<Arc<RenderImage>>) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            for old in retired {
                window.drop_image(old).ok();
            }
            let scale = window.scale_factor();
            let s = img.size(0);
            let (w, h) = (s.width.0 as f32 / scale, s.height.0 as f32 / scale);
            let at = point(
                b.origin.x + (b.size.width - px(w)) / 2.0,
                b.origin.y + (b.size.height - px(h)) / 2.0,
            );
            window
                .paint_image(
                    Bounds::new(at, size(px(w), px(h))),
                    Corners::default(),
                    img,
                    0,
                    false,
                )
                .ok();
        },
    )
    .size_full()
}

impl Studio {
    /// Starts or stops playing.
    pub(crate) fn toggle_play(&mut self, cx: &mut Context<Self>) {
        if self.player.playing {
            let back = self.player.stop();
            self.playing = None;
            if let (Some(f), Some(doc)) = (back, self.docs.get_mut(self.active)) {
                doc.frame = f.min(doc.sprite.frame_count().saturating_sub(1));
                doc.refresh();
            }
            cx.notify();
            return;
        }
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        self.input.cancel(doc);
        self.player.start(&doc.sprite, doc.frame);
        self.show_player_frame();
        self.playing = Some(cx.spawn(async move |this, cx| {
            let mut clock = Clock::new(std::time::Instant::now());
            loop {
                let wait = this.update(cx, |s, _| s.doc().map(|d| s.player.wait(&d.sprite)));
                let Ok(Some(wait)) = wait else { break };
                let sleep = clock.next(wait, std::time::Instant::now());
                cx.background_executor().timer(sleep).await;
                let more = this.update(cx, |s, cx| {
                    let more = s.play_step();
                    cx.notify();
                    more
                });
                if !matches!(more, Ok(true)) {
                    break;
                }
            }
        }));
        cx.notify();
    }

    /// Moves the player one frame on; returns whether it goes on.
    fn play_step(&mut self) -> bool {
        let Some(doc) = self.docs.get(self.active) else {
            self.player.playing = false;
            return false;
        };
        if !self.player.playing || !self.player.advance(&doc.sprite) {
            return false;
        }
        self.show_player_frame();
        true
    }

    fn show_player_frame(&mut self) {
        if let Some(doc) = self.docs.get_mut(self.active) {
            let f = self.player.frame(&doc.sprite);
            if f != doc.frame {
                doc.frame = f;
                doc.refresh();
            }
        }
    }

    /// The play controls, for the top of the timeline.
    pub(crate) fn play_buttons(&self, t: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(doc) = self.doc() else {
            return div().into_any_element();
        };
        let p = &self.player;
        let tags = doc.sprite.tags();
        let tag_name = p
            .tag
            .and_then(|i| tags.get(i))
            .map_or_else(|| tr("all frames").to_owned(), |t| t.name.clone());
        let n_tags = tags.len();
        let total: u64 = doc
            .sprite
            .play_order(p.tag)
            .iter()
            .filter_map(|&f| doc.sprite.frames().get(f))
            .map(|f| u64::from(f.duration))
            .sum();
        let button = |id: &'static str, text: String, on: bool| {
            div()
                .id(id)
                .px_1()
                .rounded(px(3.0))
                .text_color(if on { t.text } else { t.muted })
                .when(on, |d| d.bg(t.elevated))
                .hover(|d| d.bg(t.elevated).text_color(t.text))
                .child(text)
        };
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                button("frame-first", "|<".to_owned(), false)
                    .on_click(cx.listener(|s, _, _, cx| s.move_frame_by(-1, true, cx))),
            )
            .child(
                button("frame-back", "<".to_owned(), false)
                    .on_click(cx.listener(|s, _, _, cx| s.move_frame_by(-1, false, cx))),
            )
            .child(
                button(
                    "play",
                    tr(if p.playing { "pause" } else { "play" }).to_owned(),
                    p.playing,
                )
                .on_click(cx.listener(|s, _, _, cx| s.toggle_play(cx))),
            )
            .child(
                button("frame-next", ">".to_owned(), false)
                    .on_click(cx.listener(|s, _, _, cx| s.move_frame_by(1, false, cx))),
            )
            .child(
                button("frame-last", ">|".to_owned(), false)
                    .on_click(cx.listener(|s, _, _, cx| s.move_frame_by(1, true, cx))),
            )
            .child(
                button("loop", tr("loop").to_owned(), p.looped).on_click(cx.listener(
                    |s, _, _, cx| {
                        s.player.looped = !s.player.looped;
                        cx.notify();
                    },
                )),
            )
            .child(
                button("rewind", tr("rewind on stop").to_owned(), p.rewind).on_click(cx.listener(
                    |s, _, _, cx| {
                        s.player.rewind = !s.player.rewind;
                        cx.notify();
                    },
                )),
            )
            .child(
                button("speed", format!("{}x", SPEEDS[p.speed]), false).on_click(cx.listener(
                    |s, _, _, cx| {
                        s.player.speed = (s.player.speed + 1) % SPEEDS.len();
                        cx.notify();
                    },
                )),
            )
            .child(
                button("play-tag", tag_name, p.tag.is_some()).on_click(cx.listener(
                    move |s, _, _, cx| {
                        s.player.tag = match s.player.tag {
                            None if n_tags > 0 => Some(0),
                            Some(i) if i + 1 < n_tags => Some(i + 1),
                            _ => None,
                        };
                        cx.notify();
                    },
                )),
            )
            .child(
                div()
                    .font(theme::number_font())
                    .text_color(t.muted)
                    .child(fill(
                        tr("{0} s of {1} s"),
                        &[
                            &format!("{:.1}", p.played as f32 / 1000.0),
                            &format!("{:.1}", total as f32 / 1000.0),
                        ],
                    )),
            )
            .into_any_element()
    }

    /// The preview: the shown frame at the chosen scale, with scale buttons and a
    /// button that opens it in its own window.
    pub(crate) fn anim_preview(
        &self,
        t: Palette,
        window_button: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(doc) = self.doc() else {
            return div().into_any_element();
        };
        let (w, h) = doc.sprite.size();
        let k = fit_scale(w, h, self.anim_scale);
        let bd = super::backdrop(
            t,
            super::canvas::Background::Checker,
            xd_art_paint::tiled::Wrap::Off,
        );
        let (img, retired) = self.anim_shown.borrow_mut().get(
            self.active,
            &doc.sprite,
            doc.frame,
            (w * k, h * k),
            bd.checker,
        );
        let scales = [1u32, 2, 4].map(|s| {
            div()
                .id(("anim-scale", s as usize))
                .px_1()
                .rounded(px(3.0))
                .text_color(if s == self.anim_scale {
                    t.text
                } else {
                    t.muted
                })
                .when(s == self.anim_scale, |d| d.bg(t.elevated))
                .hover(|d| d.text_color(t.text))
                .on_click(cx.listener(move |st, _, _, cx| {
                    st.anim_scale = s;
                    cx.notify();
                }))
                .child(format!("{s}x"))
        });
        let pop = window_button.then(|| {
            div()
                .id("anim-window")
                .px_1()
                .rounded(px(3.0))
                .text_color(t.muted)
                .hover(|d| d.bg(t.elevated).text_color(t.text))
                .on_click(cx.listener(|_, _, _, cx| {
                    let studio = cx.entity();
                    open_window(studio, cx);
                }))
                .child(tr(mark("window")).to_owned())
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .text_size(theme::size::small())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .p_1()
                    .children(scales)
                    .child(div().flex_1())
                    .child(div().text_color(t.muted).child(fill(
                        tr("frame {0}/{1}"),
                        &[&(doc.frame + 1), &doc.sprite.frame_count()],
                    )))
                    .children(pop),
            )
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .bg(t.canvas)
                    .child(picture(img, retired)),
            )
            .into_any_element()
    }
}

/// The preview in a window of its own.
pub struct AnimWindow {
    studio: Entity<Studio>,
    _watch: gpui::Subscription,
}

impl Render for AnimWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = crate::shell::colors(cx);
        let studio = self.studio.clone();
        let body = studio.update(cx, |s, cx| s.anim_preview(t, false, cx));
        div()
            .size_full()
            .bg(t.base)
            .text_color(t.text)
            .font(theme::ui_font())
            .child(body)
    }
}

/// Opens the preview window.
fn open_window(studio: Entity<Studio>, cx: &mut App) {
    let bounds = Bounds::centered(None, size(px(360.0), px(360.0)), cx);
    let options = gpui::WindowOptions {
        window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
        titlebar: Some(gpui::TitlebarOptions {
            title: Some(tr("xd-art preview").to_owned().into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    cx.open_window(options, move |_, cx| {
        cx.new(|cx| AnimWindow {
            _watch: cx.observe(&studio, |_, _, cx| cx.notify()),
            studio,
        })
    })
    .ok();
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::ColorMode;
    use xd_art_doc::tag::{Direction, Tag};

    fn sprite(n: usize) -> Sprite {
        let mut s = Sprite::new(2, 2, ColorMode::Rgba).unwrap();
        for _ in 1..n {
            s.add_frame(1);
        }
        for f in 0..n {
            s.set_duration(f..=f, 100 * (f as u16 + 1)).unwrap();
        }
        s
    }

    #[test]
    fn the_frame_cache_keeps_recent_frames_of_one_version() {
        let mut c: FrameCache<usize> = FrameCache::default();
        let mut made = 0;
        let mut get = |c: &mut FrameCache<usize>, of, f| {
            c.get(of, f, || {
                made += 1;
                f * 10
            })
        };
        let small = (0, 1, (4, 4));
        for f in [0, 1, 2, 0, 1, 2] {
            assert_eq!(get(&mut c, small, f).0, f * 10);
        }
        assert_eq!(made, 3, "a second loop composites nothing");
        // A new version drops everything.
        let (_, dropped) = c.get((0, 2, (4, 4)), 0, || 0);
        assert_eq!(dropped.len(), 3);
        // Large pictures leave room for few.
        let big = (0, 3, (4096, 4096));
        let mut dropped = 0;
        for f in 0..4 {
            dropped += c.get(big, f, || f).1.len();
        }
        assert!(
            c.entries.len() <= 1 && dropped >= 3,
            "64 MB holds one 4096 square"
        );
    }

    #[test]
    fn the_clock_does_not_drift_and_gives_up_after_a_stall() {
        let t0 = std::time::Instant::now();
        let ms = Duration::from_millis;
        let mut c = Clock::new(t0);
        // Drawing took 7 ms each time: the waits shrink to keep 100 ms per frame.
        assert_eq!(c.next(ms(100), t0), ms(100));
        assert_eq!(c.next(ms(100), t0 + ms(107)), ms(93));
        assert_eq!(c.next(ms(100), t0 + ms(207)), ms(93));
        // Late by less than a stall: no wait, catching up.
        assert_eq!(c.next(ms(100), t0 + ms(420)), ms(0));
        // A second behind: start again from now.
        assert_eq!(c.next(ms(100), t0 + ms(1600)), ms(100));
    }

    /// Stopped, playing, stopped at the end of a single play, playing again, stopped by
    /// hand with and without rewinding.
    #[test]
    fn the_player_goes_through_its_states() {
        let s = sprite(3);
        let mut p = Player {
            looped: false,
            ..Player::default()
        };
        assert!(!p.playing);
        assert_eq!(p.stop(), None, "stopping a stopped player does nothing");
        p.start(&s, 1);
        assert!(p.playing);
        assert!(p.advance(&s));
        assert!(!p.advance(&s), "played once to the end");
        assert!(!p.playing);
        p.start(&s, 0);
        p.advance(&s);
        assert_eq!(p.stop(), None, "no rewind: stays where it is");
        p.rewind = true;
        p.start(&s, 2);
        assert_eq!(p.frame(&s), 2);
        assert_eq!(p.stop(), Some(2), "rewinds to where it started");
        assert!(!p.playing);
    }

    #[test]
    fn the_player_walks_frames_and_loops() {
        let s = sprite(3);
        let mut p = Player::default();
        p.start(&s, 1);
        assert_eq!(p.frame(&s), 1);
        assert_eq!(p.wait(&s), Duration::from_millis(200));
        assert!(p.advance(&s));
        assert_eq!(p.frame(&s), 2);
        assert!(p.advance(&s));
        assert_eq!(p.frame(&s), 0, "looped");
        assert_eq!(p.played, 500);
        p.looped = false;
        p.advance(&s);
        p.advance(&s);
        assert!(!p.advance(&s));
        assert!(!p.playing);
    }

    #[test]
    fn a_tag_with_a_repeat_count_stops_after_it() {
        let mut s = sprite(3);
        s.add_tag(Tag {
            name: "twice".into(),
            from: 0,
            to: 1,
            color: [0; 3],
            direction: xd_art_doc::tag::Direction::Forward,
            repeat: 2,
        })
        .unwrap();
        let mut p = Player {
            tag: Some(0),
            ..Player::default()
        };
        p.start(&s, 0);
        let mut shown = vec![p.frame(&s)];
        while p.advance(&s) {
            shown.push(p.frame(&s));
        }
        assert_eq!(shown, [0, 1, 0, 1], "two rounds, then it stops");
        assert!(!p.playing);
    }

    #[test]
    fn tags_and_speed_change_what_plays() {
        let mut s = sprite(4);
        s.add_tag(Tag {
            name: "back".into(),
            from: 1,
            to: 3,
            color: [0, 0, 0],
            direction: Direction::Reverse,
            repeat: 0,
        })
        .unwrap();
        let mut p = Player {
            tag: Some(0),
            speed: 4,
            ..Player::default()
        };
        p.start(&s, 0);
        assert_eq!(p.frame(&s), 3, "a reversed tag starts at its end");
        assert_eq!(p.wait(&s), Duration::from_millis(100), "4x speed");
        p.advance(&s);
        assert_eq!(p.frame(&s), 2);
    }

    #[test]
    fn sampling_down_takes_the_pixel_under_each_center() {
        let mut img = Image::new(4, 4, ColorMode::Rgba).unwrap();
        img.set(3, 3, color::pack([255, 0, 0, 255]));
        let out = sample(&img, (2, 2), [[0, 0, 0], [0, 0, 0]]);
        assert_eq!(out.get_pixel(1, 1).0, [0, 0, 255, 255]);
        assert_eq!(out.get_pixel(0, 0).0, [0, 0, 0, 255]);
    }

    #[test]
    fn upscaling_makes_square_pixels() {
        let mut img = Image::new(2, 1, ColorMode::Rgba).unwrap();
        img.set(1, 0, color::pack([10, 20, 30, 255]));
        let out = upscale(&img, 4, [[0, 0, 0], [0, 0, 0]]);
        assert_eq!(out.dimensions(), (8, 4));
        assert_eq!(out.get_pixel(7, 3).0, [30, 20, 10, 255]);
        assert_eq!(out.get_pixel(3, 3).0, [0, 0, 0, 255]);
        assert_eq!(fit_scale(300, 100, 4), 2);
        assert_eq!(fit_scale(2000, 10, 4), 1);
        assert_eq!(fit_scale(16, 16, 4), 4);
    }
}
