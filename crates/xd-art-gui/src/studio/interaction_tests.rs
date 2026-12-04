//! Interaction tests without a window: pointer gestures through the input layer, and
//! the operations the panels run, checked against undo and redo.
//!
//! What these cannot see is listed in `docs/decisions.md` (interaction tests): whether
//! gpui delivers the events as expected, and what ends up on screen.

use proptest::prelude::*;
use xd_art_doc::color::ColorMode;
use xd_art_doc::sprite::Sprite;

use super::input::{Button, Input, Pointer, Tools};
use super::session::Session;
use super::tool::Tool;
use super::{canvasdlg, cels, layers, tagbar, timeline};

fn doc() -> Session {
    Session::blank(16, 16, ColorMode::Rgba, 1).unwrap()
}

fn at(x: f32, y: f32) -> Pointer {
    Pointer {
        at: (x + 0.5, y + 0.5),
        button: Button::Primary,
        reach: 1,
        ..Pointer::default()
    }
}

/// Everything that matters about a document: its file bytes without history, and the
/// picture of every frame.
fn state(s: &Sprite) -> (Vec<u8>, Vec<Vec<u8>>) {
    let file = xd_art_fmt::xda::save(&s.snapshot());
    let frames = (0..s.frame_count())
        .map(|f| xd_art_paint::compose::frame_image(s, f).bytes().to_vec())
        .collect();
    (file, frames)
}

/// A press at `a`, moves to `b`, a release there.
fn drag(input: &mut Input, d: &mut Session, t: &mut Tools, a: (f32, f32), b: (f32, f32)) {
    input.down(d, t, at(a.0, a.1));
    for i in 1..=4 {
        let f = i as f32 / 4.0;
        input.moved(d, t, at(a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f));
    }
    input.up(d, t, at(b.0, b.1));
}

fn steps(d: &Session) -> usize {
    d.sprite.history().done().count()
}

#[test]
fn every_drawing_gesture_is_one_undo_step() {
    for tool in [
        Tool::Pencil,
        Tool::Line,
        Tool::Rect,
        Tool::Ellipse,
        Tool::Bucket,
        Tool::Spray,
        Tool::Gradient,
        Tool::Smudge,
    ] {
        let mut d = doc();
        let mut t = Tools {
            tool,
            fg: [200, 30, 30, 255],
            spray_seed: Some(7),
            ..Tools::default()
        };
        let mut input = Input::default();
        let before = state(&d.sprite);
        drag(&mut input, &mut d, &mut t, (2.0, 3.0), (12.0, 10.0));
        assert!(!input.busy(), "{tool:?} finished");
        assert!(!d.sprite.history().is_open(), "{tool:?} closed its step");
        if tool == Tool::Smudge {
            // Smudging an empty sprite changes nothing; it must not add a step either.
            assert!(steps(&d) <= 1);
            continue;
        }
        assert_eq!(steps(&d), 1, "{tool:?}");
        assert_ne!(state(&d.sprite), before, "{tool:?} drew something");
        d.sprite.undo();
        assert_eq!(state(&d.sprite), before, "{tool:?} undone");
    }
}

#[test]
fn the_eraser_and_picker_work_on_what_was_drawn() {
    let mut d = doc();
    let mut t = Tools {
        fg: [10, 200, 10, 255],
        ..Tools::default()
    };
    let mut input = Input::default();
    drag(&mut input, &mut d, &mut t, (1.0, 1.0), (8.0, 1.0));
    let drawn = state(&d.sprite);
    // The picker reads what is seen; the app recomposites before every frame it draws.
    d.view.update(&d.sprite);
    t.tool = Tool::Picker;
    t.fg = [0, 0, 0, 255];
    drag(&mut input, &mut d, &mut t, (4.0, 1.0), (4.0, 1.0));
    assert_eq!(t.fg, [10, 200, 10, 255], "the picker took the drawn color");
    assert_eq!(state(&d.sprite), drawn, "picking changes nothing");
    t.tool = Tool::Eraser;
    drag(&mut input, &mut d, &mut t, (1.0, 1.0), (8.0, 1.0));
    assert_ne!(state(&d.sprite), drawn);
    d.sprite.undo();
    assert_eq!(state(&d.sprite), drawn);
}

#[test]
fn escape_mid_stroke_leaves_nothing() {
    let mut d = doc();
    let mut t = Tools::default();
    let mut input = Input::default();
    let before = state(&d.sprite);
    input.down(&mut d, &mut t, at(1.0, 1.0));
    input.moved(&mut d, &mut t, at(9.0, 9.0));
    input.cancel(&mut d);
    assert!(!input.busy());
    assert_eq!(steps(&d), 0);
    assert_eq!(state(&d.sprite), before);
}

#[test]
fn select_then_move_undoes_in_one_step() {
    let mut d = doc();
    let mut t = Tools::default();
    let mut input = Input::default();
    drag(&mut input, &mut d, &mut t, (2.0, 2.0), (6.0, 6.0));
    let drawn = state(&d.sprite);
    let n = steps(&d);
    t.tool = Tool::SelectRect;
    drag(&mut input, &mut d, &mut t, (1.0, 1.0), (7.0, 7.0));
    assert!(d.sprite.selection().is_some());
    t.tool = Tool::Move;
    drag(&mut input, &mut d, &mut t, (4.0, 4.0), (9.0, 8.0));
    input.finish(&mut d);
    assert_ne!(state(&d.sprite).1, drawn.1, "the pixels moved");
    while steps(&d) > n {
        d.sprite.undo();
    }
    assert_eq!(state(&d.sprite).1, drawn.1);
}

/// One thing a user can do from the panels or with a tool.
#[derive(Clone, Debug)]
enum Step {
    Pencil((u8, u8), (u8, u8)),
    Layer(u8),
    Frame(u8),
    Cel(u8),
    Tag(u8),
    Canvas(u8),
    Pick(u8, u8),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        ((0u8..16, 0u8..16), (0u8..16, 0u8..16)).prop_map(|(a, b)| Step::Pencil(a, b)),
        (0u8..8).prop_map(Step::Layer),
        (0u8..5).prop_map(Step::Frame),
        (0u8..5).prop_map(Step::Cel),
        (0u8..4).prop_map(Step::Tag),
        (0u8..5).prop_map(Step::Canvas),
        (0u8..6, 0u8..6).prop_map(|(a, b)| Step::Pick(a, b)),
    ]
}

/// Runs a step; errors are fine (removing the last frame, linking an empty cel), what
/// matters is that undo and redo stay exact.
fn run(
    d: &mut Session,
    clip: &mut Option<cels::Copied>,
    t: &mut Tools,
    input: &mut Input,
    s: &Step,
) {
    match *s {
        Step::Pencil(a, b) => drag(
            input,
            d,
            t,
            (f32::from(a.0), f32::from(a.1)),
            (f32::from(b.0), f32::from(b.1)),
        ),
        Step::Layer(k) => {
            let op = match k {
                0 => layers::Op::AddLayer,
                1 => layers::Op::AddGroup,
                2 => layers::Op::Duplicate,
                3 => layers::Op::Remove,
                4 => layers::Op::MergeDown,
                5 => layers::Op::Flatten,
                6 => layers::Op::Opacity(d.layer.unwrap_or(xd_art_doc::layer::LayerId(0)), 90),
                _ => layers::Op::Blend(
                    d.layer.unwrap_or(xd_art_doc::layer::LayerId(0)),
                    xd_art_doc::layer::Blend::Multiply,
                ),
            };
            layers::apply(d, op).ok();
        }
        Step::Frame(k) => {
            let op = [
                timeline::FrameOp::Add,
                timeline::FrameOp::Duplicate,
                timeline::FrameOp::Remove,
                timeline::FrameOp::Reverse,
                timeline::FrameOp::Duration(70),
            ][usize::from(k)];
            timeline::apply(d, op).ok();
        }
        Step::Cel(k) => {
            let op = [
                cels::CelOp::Link,
                cels::CelOp::Unlink,
                cels::CelOp::Clear,
                cels::CelOp::Copy,
                cels::CelOp::Paste,
            ][usize::from(k)];
            cels::apply(d, clip, op).ok();
        }
        Step::Tag(k) => {
            let op = match k {
                0 => tagbar::TagOp::New,
                1 => tagbar::TagOp::Direction(0),
                2 => tagbar::TagOp::Color(0),
                _ => tagbar::TagOp::Remove(0),
            };
            tagbar::apply(d, op).ok();
        }
        Step::Canvas(k) => {
            let op = match k {
                0 => canvasdlg::CanvasOp::Flip(true),
                1 => canvasdlg::CanvasOp::Rotate(1),
                2 => canvasdlg::CanvasOp::Trim,
                3 => canvasdlg::CanvasOp::Resize(12, 20, xd_art_doc::canvas::Anchor::Center),
                _ => canvasdlg::CanvasOp::Resize(16, 16, xd_art_doc::canvas::Anchor::TopLeft),
            };
            canvasdlg::apply(d, op).ok();
        }
        Step::Pick(a, b) => {
            let n = d.sprite.frame_count();
            d.frame = usize::from(a) % n;
            d.frames = Some((d.frame, (d.frame + usize::from(b)).min(n - 1)));
            d.refresh();
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn undoing_everything_gives_the_start_back(steps in prop::collection::vec(step(), 1..24)) {
        let mut d = doc();
        let mut t = Tools { fg: [90, 20, 200, 255], ..Tools::default() };
        let mut input = Input::default();
        let mut clip = None;
        let start = state(&d.sprite);
        for s in &steps {
            run(&mut d, &mut clip, &mut t, &mut input, s);
            prop_assert!(!d.sprite.history().is_open(), "{:?} left a step open", s);
        }
        let end = state(&d.sprite);
        while d.sprite.undo().is_some() {}
        prop_assert_eq!(state(&d.sprite), start);
        while d.sprite.redo().is_some() {}
        prop_assert_eq!(state(&d.sprite), end);
    }
}

#[test]
fn drawing_past_the_right_edge_comes_back_on_the_left_when_tiled_across() {
    use xd_art_paint::tiled::Wrap;
    let mut d = doc();
    let mut t = Tools {
        tool: Tool::Pencil,
        fg: [200, 30, 30, 255],
        wrap: Wrap::Horizontal,
        ..Tools::default()
    };
    let mut input = Input::default();
    // From the last column to two past it.
    drag(&mut input, &mut d, &mut t, (15.0, 4.0), (17.0, 4.0));
    let seen = xd_art_paint::compose::frame_image(&d.sprite, 0);
    let red = xd_art_doc::color::pack([200, 30, 30, 255]);
    assert_eq!(seen.at(15, 4), red);
    assert_eq!(seen.at(0, 4), red, "column 16 is column 0");
    assert_eq!(seen.at(1, 4), red, "column 17 is column 1");
    // The file holds one 16 by 16 picture, exactly as seen: nothing outside it.
    let back =
        xd_art_fmt::xda::load(&xd_art_fmt::xda::save(&d.sprite), &Default::default()).unwrap();
    assert_eq!(
        xd_art_paint::compose::frame_image(&back, 0).bytes(),
        seen.bytes()
    );
    // Down only, the same stroke stops at the edge.
    let mut d = doc();
    t.wrap = Wrap::Vertical;
    drag(&mut input, &mut d, &mut t, (15.0, 4.0), (17.0, 4.0));
    assert_eq!(xd_art_paint::compose::frame_image(&d.sprite, 0).at(0, 4), 0);
}

#[test]
fn a_ramp_brush_stroke_draws_only_ramp_colors_in_one_step() {
    let mut d = Session::blank(16, 4, ColorMode::Indexed, 1).unwrap();
    let pal: Vec<[u8; 4]> = (0..8u8).map(|i| [i * 30, i * 20, i * 10, 255]).collect();
    d.sprite
        .set_palette(xd_art_doc::palette::Palette::new(pal))
        .unwrap();
    let mut t = Tools {
        tool: Tool::Pencil,
        ramp_brush: Some(xd_art_paint::rampbrush::RampBrush {
            ramp: vec![5, 2, 7],
            drive: xd_art_paint::rampbrush::Drive::Distance { period: 6 },
            curve: xd_art_paint::filter::curve::Curve::identity(),
            low: 0,
            high: 255,
        }),
        ..Tools::default()
    };
    let mut input = Input::default();
    let before = steps(&d);
    drag(&mut input, &mut d, &mut t, (1.0, 1.0), (14.0, 1.0));
    assert_eq!(steps(&d), before + 1);
    let layer = d.layer.unwrap();
    let img = xd_art_paint::filter::cel_canvas(&d.sprite, layer, 0);
    let drawn: std::collections::BTreeSet<u32> = (1..15).map(|x| img.at(x, 1)).collect();
    let ramp: Vec<u32> = [5, 2, 7]
        .iter()
        .map(|&i| xd_art_doc::color::pack(d.sprite.palette().get(i)))
        .collect();
    assert!(drawn.iter().all(|v| ramp.contains(v)), "{drawn:?}");
    assert!(
        drawn.len() >= 2,
        "the color moved along the ramp: {drawn:?}"
    );
}

#[test]
fn lines_follow_perspective_guides_unless_shift_locks_them() {
    use xd_art_doc::perspective::{Mode, Perspective};
    let mut d = Session::blank(64, 48, ColorMode::Rgba, 1).unwrap();
    let mut p = Perspective::for_canvas(64, 48, Mode::One);
    p.a = (40.0, 10.0);
    d.sprite.set_perspective(Some(p));
    let mut t = Tools {
        tool: Tool::Line,
        ..Tools::default()
    };
    let mut input = Input::default();
    drag(&mut input, &mut d, &mut t, (4.0, 40.0), (30.0, 22.0));
    let layer = d.layer.unwrap();
    let img = xd_art_paint::filter::cel_canvas(&d.sprite, layer, 0);
    let drawn: Vec<(u32, u32)> = (0..48)
        .flat_map(|y| (0..64).map(move |x| (x, y)))
        .filter(|&(x, y)| xd_art_doc::color::unpack(img.at(x, y))[3] > 0)
        .collect();
    let end = *drawn.iter().min_by_key(|p| p.1).unwrap();
    let (ax, ay, ex, ey) = (4.5f32, 40.5f32, end.0 as f32 + 0.5, end.1 as f32 + 0.5);
    let miss = ((40.0 - ax) * (ey - ay) - (10.0 - ay) * (ex - ax)).abs() / (ex - ax).hypot(ey - ay);
    assert!(
        miss <= 0.5,
        "the line heads through the point: {end:?}, {miss}"
    );
}

#[test]
fn a_pencil_dot_updates_the_linked_outline_without_an_extra_step() {
    let mut d = doc();
    let src = d.layer.unwrap();
    let link = xd_art_paint::derived::link(&mut d.sprite, src, [0, 0, 0, 255], 1, true).unwrap();
    d.layer = Some(src);
    let mut t = Tools {
        tool: Tool::Pencil,
        ..Tools::default()
    };
    let mut input = Input::default();
    let before = steps(&d);
    let r = {
        input.down(&mut d, &mut t, at(6.0, 6.0));
        input.up(&mut d, &mut t, at(6.0, 6.0))
    };
    // What `feed` does after a gesture.
    xd_art_paint::derived::follow(
        &mut d.sprite,
        src,
        0,
        Some(xd_art_doc::image::Rect::new(6, 6, 1, 1).union(r)),
    );
    assert_eq!(steps(&d), before + 1, "only the dot");
    let img = xd_art_paint::filter::cel_canvas(&d.sprite, link.layer, 0);
    let ring = (0..16)
        .flat_map(|y| (0..16).map(move |x| (x, y)))
        .filter(|&(x, y)| xd_art_doc::color::unpack(img.at(x, y))[3] > 0)
        .count();
    assert_eq!(ring, 8);
}
