//! Property tests: any sequence of edits can be undone back to the start and redone
//! back to the end.

use std::fmt::Write;

use proptest::prelude::*;

use crate::canvas::Anchor;
use crate::color::ColorMode;
use crate::image::Rect;
use crate::layer::{Blend, LayerId};
use crate::sprite::Sprite;
use crate::tag::{Direction, Tag};

/// One edit. Indices are taken modulo what exists, so every random edit means
/// something; edits the model refuses are part of the test too (they must change
/// nothing).
#[derive(Clone, Debug)]
enum Edit {
    Draw {
        layer: usize,
        frame: usize,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
        v: u32,
    },
    AddFrame(usize),
    DuplicateFrame(usize),
    RemoveFrame(usize),
    MoveFrame(usize, usize),
    ReverseFrames(usize, usize),
    AddLayer(usize),
    AddGroup,
    MoveLayer(usize, usize),
    RemoveLayer(usize),
    DuplicateLayer(usize),
    SetLayer(usize, bool, u8),
    Link(usize, usize, usize),
    Unlink(usize, usize),
    ClearCel(usize, usize),
    AddTag(usize, usize),
    PaletteInsert(usize, u8),
    PaletteRemove(usize),
    PaletteMove(usize, usize),
    Resize(u32, u32),
    Flip(bool),
    Rotate(u8),
    Trim,
}

fn edit() -> impl Strategy<Value = Edit> {
    let i = 0usize..8;
    prop_oneof![
        4 => (0usize..4, 0usize..4, -2i32..10, -2i32..10, 1u32..6, 1u32..6, 0u32..6)
            .prop_map(|(layer, frame, x, y, w, h, v)| Edit::Draw { layer, frame, x, y, w, h, v }),
        1 => i.clone().prop_map(Edit::AddFrame),
        1 => i.clone().prop_map(Edit::DuplicateFrame),
        1 => i.clone().prop_map(Edit::RemoveFrame),
        1 => (i.clone(), i.clone()).prop_map(|(a, b)| Edit::MoveFrame(a, b)),
        1 => (i.clone(), i.clone()).prop_map(|(a, b)| Edit::ReverseFrames(a, b)),
        1 => i.clone().prop_map(Edit::AddLayer),
        1 => Just(Edit::AddGroup),
        1 => (i.clone(), i.clone()).prop_map(|(a, b)| Edit::MoveLayer(a, b)),
        1 => i.clone().prop_map(Edit::RemoveLayer),
        1 => i.clone().prop_map(Edit::DuplicateLayer),
        1 => (i.clone(), any::<bool>(), any::<u8>()).prop_map(|(a, b, c)| Edit::SetLayer(a, b, c)),
        1 => (i.clone(), i.clone(), i.clone()).prop_map(|(a, b, c)| Edit::Link(a, b, c)),
        1 => (i.clone(), i.clone()).prop_map(|(a, b)| Edit::Unlink(a, b)),
        1 => (i.clone(), i.clone()).prop_map(|(a, b)| Edit::ClearCel(a, b)),
        1 => (i.clone(), i.clone()).prop_map(|(a, b)| Edit::AddTag(a, b)),
        1 => (i.clone(), any::<u8>()).prop_map(|(a, c)| Edit::PaletteInsert(a, c)),
        1 => i.clone().prop_map(Edit::PaletteRemove),
        1 => (i.clone(), i.clone()).prop_map(|(a, b)| Edit::PaletteMove(a, b)),
        1 => (1u32..12, 1u32..12).prop_map(|(w, h)| Edit::Resize(w, h)),
        1 => any::<bool>().prop_map(Edit::Flip),
        1 => (1u8..4).prop_map(Edit::Rotate),
        1 => Just(Edit::Trim),
    ]
}

/// Takes a result and ignores it: a refused edit must leave the sprite as it was, which
/// the round trip checks.
fn tried<T>(_: crate::Result<T>) {}

fn pick<T: Copy>(list: &[T], i: usize) -> Option<T> {
    (!list.is_empty()).then(|| list[i % list.len()])
}

fn apply(s: &mut Sprite, e: &Edit) {
    let layers: Vec<LayerId> = s.tree().into_iter().map(|(id, _)| id).collect();
    let images = s.image_layers();
    let frames = s.frame_count();
    match *e {
        Edit::Draw {
            layer,
            frame,
            x,
            y,
            w,
            h,
            v,
        } => {
            let Some(l) = pick(&images, layer) else {
                return;
            };
            let f = frame % frames;
            s.begin("draw");
            if let Ok(id) = s.ensure_cel(l, f, Rect::new(x, y, w, h)) {
                let c = *s.cel(l, f).unwrap();
                let r = Rect::new(x - c.x, y - c.y, w, h);
                if let Some(img) = s.edit(id, r) {
                    for py in r.y..r.bottom() {
                        for px in r.x..r.right() {
                            img.set(px, py, v);
                        }
                    }
                }
            }
            s.commit();
        }
        Edit::AddFrame(at) => {
            s.add_frame(at);
        }
        Edit::DuplicateFrame(i) => tried(s.duplicate_frame(i % frames)),
        Edit::RemoveFrame(i) => tried(s.remove_frame(i % frames)),
        Edit::MoveFrame(a, b) => tried(s.move_frame(a % frames, b % frames)),
        Edit::ReverseFrames(a, b) => tried(s.reverse_frames(a % frames..=b % frames)),
        Edit::AddLayer(at) => tried(s.add_layer("l", None, at)),
        Edit::AddGroup => tried(s.add_group("g", None, 0)),
        Edit::MoveLayer(a, b) => {
            if let (Some(a), Some(b)) = (pick(&layers, a), pick(&layers, b)) {
                let parent = s.layer(b).filter(|l| l.is_group()).map(|l| l.id);
                tried(s.move_layer(a, parent, 0));
            }
        }
        Edit::RemoveLayer(i) => {
            if let Some(l) = pick(&layers, i) {
                tried(s.remove_layer(l));
            }
        }
        Edit::DuplicateLayer(i) => {
            if let Some(l) = pick(&layers, i) {
                tried(s.duplicate_layer(l));
            }
        }
        Edit::SetLayer(i, visible, opacity) => {
            if let Some(l) = pick(&layers, i) {
                tried(s.set_layer(l, Some(visible), None, Some(opacity), Some(Blend::Screen)));
            }
        }
        Edit::Link(l, a, b) => {
            if let Some(l) = pick(&images, l) {
                tried(s.link_cel(l, a % frames, b % frames));
            }
        }
        Edit::Unlink(l, f) => {
            if let Some(l) = pick(&images, l) {
                tried(s.unlink_cel(l, f % frames));
            }
        }
        Edit::ClearCel(l, f) => {
            if let Some(l) = pick(&images, l) {
                s.clear_cel(l, f % frames);
            }
        }
        Edit::AddTag(a, b) => {
            let (from, to) = ((a % frames).min(b % frames), (a % frames).max(b % frames));
            let tag = Tag {
                name: "t".into(),
                from,
                to,
                color: [1, 2, 3],
                direction: Direction::PingPong,
                repeat: 0,
            };
            tried(s.add_tag(tag));
        }
        Edit::PaletteInsert(at, c) => tried(s.palette_insert(at, [c, c / 2, 255 - c, 255])),
        Edit::PaletteRemove(i) => tried(s.palette_remove(i)),
        Edit::PaletteMove(a, b) => {
            let n = s.palette().len().max(1);
            s.palette_move(a % n, b % n);
        }
        Edit::Resize(w, h) => tried(s.resize_canvas(w, h, Anchor::Center)),
        Edit::Flip(h) => s.flip(h),
        Edit::Rotate(q) => s.rotate(q),
        Edit::Trim => tried(s.trim()),
    }
}

/// Everything visible about a sprite, compared by value: structure plus the pixels of
/// every cel.
fn snapshot(s: &Sprite) -> String {
    let mut out = format!(
        "{:?} {:?} {:?} {:?} {:?} {:?} {:?}\n",
        s.size(),
        s.mode(),
        s.palette(),
        s.frames(),
        s.tags(),
        s.slices(),
        s.tree()
    );
    for (id, _) in s.tree() {
        writeln!(out, "{:?}", s.layer(id)).unwrap();
    }
    for (l, f, c) in s.cels() {
        let px: Vec<u32> = s
            .image(c.image)
            .map(|i| i.pixels().collect())
            .unwrap_or_default();
        writeln!(out, "{l:?} {f} {c:?} {px:?}").unwrap();
    }
    out
}

fn start() -> Sprite {
    let mut s = Sprite::new(8, 6, ColorMode::Indexed).unwrap();
    s.set_palette(crate::palette::Palette::new(
        (0..6u8).map(|i| [i * 40, 0, 0, 255]),
    ))
    .unwrap();
    s.set_history_limits(10_000, usize::MAX);
    s.clear_history();
    s
}

/// What must hold after any edit: every tag, slice key and cel points at frames that
/// exist, tags run forward, and every cel shows an image the sprite has.
fn consistent(s: &Sprite) -> Result<(), String> {
    let n = s.frame_count();
    for t in s.tags() {
        if t.from > t.to || t.to >= n {
            return Err(format!(
                "tag {} is {}..={} with {n} frames",
                t.name, t.from, t.to
            ));
        }
    }
    for sl in s.slices() {
        if let Some(k) = sl.keys.iter().find(|k| k.frame >= n) {
            return Err(format!(
                "slice {} has a key at frame {} of {n}",
                sl.name, k.frame
            ));
        }
    }
    for (l, f, c) in s.cels() {
        if f >= n || s.image(c.image).is_none() || s.layer(l).is_none() {
            return Err(format!("cel on layer {} frame {f} is dangling", l.0));
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 200, ..ProptestConfig::default() })]

    /// Frames come and go, move and repeat; tags, slices and cels follow and stay valid
    /// after every single edit, and after undoing each one.
    #[test]
    fn edits_keep_tags_slices_and_cels_valid(edits in prop::collection::vec(edit(), 1..40)) {
        let mut s = start();
        for e in &edits {
            apply(&mut s, e);
            prop_assert_eq!(consistent(&s), Ok(()), "after {:?}", e);
        }
        while s.undo().is_some() {
            prop_assert_eq!(consistent(&s), Ok(()), "while undoing");
        }
    }

    #[test]
    fn undo_all_and_redo_all(edits in prop::collection::vec(edit(), 1..40)) {
        let mut s = start();
        let first = snapshot(&s);
        for e in &edits {
            apply(&mut s, e);
        }
        let last = snapshot(&s);
        let steps = s.history().done().count();
        s.undo_to(0);
        prop_assert_eq!(snapshot(&s), first);
        s.undo_to(steps);
        prop_assert_eq!(snapshot(&s), last);
    }

    #[test]
    fn undo_one_then_redo_one(edits in prop::collection::vec(edit(), 1..25)) {
        let mut s = start();
        let mut states = vec![snapshot(&s)];
        for e in &edits {
            let before = s.history().done().count();
            apply(&mut s, e);
            if s.history().done().count() > before {
                states.push(snapshot(&s));
            }
        }
        for want in states.iter().rev().skip(1) {
            s.undo();
            prop_assert_eq!(&snapshot(&s), want);
        }
        for want in states.iter().skip(1) {
            s.redo();
            prop_assert_eq!(&snapshot(&s), want);
        }
    }

    /// What the history panel does: jump straight to any point, back or forward, in any
    /// order, and land on the state recorded there.
    #[test]
    fn jumps_land_on_the_recorded_state(
        edits in prop::collection::vec(edit(), 1..25),
        jumps in prop::collection::vec(0usize..100, 1..12),
    ) {
        let mut s = start();
        let mut states = vec![snapshot(&s)];
        for e in &edits {
            let before = s.history().done().count();
            apply(&mut s, e);
            if s.history().done().count() > before {
                states.push(snapshot(&s));
            }
        }
        for j in jumps {
            let at = j % states.len();
            s.undo_to(at);
            prop_assert_eq!(s.history().done().count(), at);
            prop_assert_eq!(&snapshot(&s), &states[at]);
        }
    }
}
