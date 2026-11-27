//! Stopping a document script, by hand or by its time limit, ends it quickly and leaves
//! the caller's document as it was.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use xd_art_doc::color::ColorMode;
use xd_art_doc::sprite::Sprite;
use xd_art_lua::studio::{Rules, STOPPED, Start, run};

/// A sprite with a little drawing, as a caller would hold it.
fn sprite() -> Sprite {
    let mut s = Sprite::new(32, 32, ColorMode::Rgba).unwrap();
    s.add_frame(1);
    s.clear_history();
    s
}

/// Where a user would be in `s`: its first frame and its layer.
fn at(s: &Sprite) -> Start {
    Start {
        layer: s.image_layers().first().copied(),
        ..Start::default()
    }
}

/// A script that keeps changing the document until it is stopped.
const BUSY: &str = r"
local n = 0
while true do
  app.transaction('step', function()
    tools:line(0, n % 32, 31, n % 32, { color = color.rgba(n % 256, 0, 0) })
    sprite.layers[1].name = 'step ' .. n
  end)
  n = n + 1
  if n % 50 == 0 then app.yield() end
end
";

#[test]
fn stopping_a_long_loop_ends_it_quickly_and_leaves_the_document() {
    let mine = sprite();
    let before = mine.clone();
    let rules = Rules::default();
    let cancel = rules.control.cancel.clone();
    let copy = mine.clone();
    let worker = std::thread::spawn(move || {
        let t = Instant::now();
        let start = at(&copy);
        let r = run(copy, start, BUSY, "busy.lua", &rules);
        (r, t.elapsed())
    });
    std::thread::sleep(Duration::from_millis(150));
    let stopped_at = Instant::now();
    cancel.store(true, Ordering::Relaxed);
    let (r, ran) = worker.join().unwrap();
    let f = r.unwrap_err();
    assert!(f.message.contains(STOPPED), "{}", f.message);
    assert!(
        stopped_at.elapsed() < Duration::from_secs(1),
        "stopped {:?} after asking",
        stopped_at.elapsed()
    );
    assert!(ran >= Duration::from_millis(100), "it really was running");
    // The caller's document is the one it kept: untouched, nothing left half open.
    assert_eq!(
        mine.layer(mine.image_layers()[0]).unwrap().name,
        before.layer(before.image_layers()[0]).unwrap().name
    );
    assert!(!mine.history().is_open());
    assert_eq!(mine.history().version(), before.history().version());
    assert!(mine.cel(mine.image_layers()[0], 0).is_none());
}

#[test]
fn the_time_limit_stops_a_script_inside_a_transaction() {
    let rules = Rules {
        limit: Duration::from_millis(300),
        ..Rules::default()
    };
    let t = Instant::now();
    let s = sprite();
    let start = at(&s);
    let f = run(s, start, BUSY, "busy.lua", &rules).unwrap_err();
    assert!(f.message.contains("longer than"), "{}", f.message);
    assert!(
        f.message.contains("busy.lua:"),
        "names the script: {}",
        f.message
    );
    assert!(t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed());
}

#[test]
fn a_stopped_script_can_be_run_again_on_the_same_document() {
    let mine = sprite();
    let rules = Rules::default();
    rules.control.cancel.store(true, Ordering::Relaxed);
    let f = run(mine.clone(), at(&mine), BUSY, "busy.lua", &rules).unwrap_err();
    assert!(f.message.contains(STOPPED), "{}", f.message);
    let o = run(
        mine,
        Start::default(),
        "sprite.layers[1].name = 'again'",
        "again.lua",
        &Rules::default(),
    )
    .unwrap();
    let s = &o.sprite;
    assert_eq!(s.layer(s.image_layers()[0]).unwrap().name, "again");
    assert_eq!(s.history().done().count(), 1);
}
