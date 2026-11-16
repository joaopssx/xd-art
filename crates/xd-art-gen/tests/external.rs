//! Runs the example generator program through `External`, end to end.
//!
//! `cargo test` builds the crate's examples first, so the program is next to the test
//! binary's target folder. With a custom target folder it may not be found; the test
//! says so and checks nothing rather than fail for a reason that is not a bug.

use std::path::PathBuf;

use xd_art_doc::color::pack;
use xd_art_gen::external::External;
use xd_art_gen::generator::{Cancel, Param, Registry};

fn program() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    // target/<profile>/deps/external-xxxx -> target/<profile>/examples/stripes
    let profile = exe.parent()?.parent()?;
    let p = profile
        .join("examples")
        .join(format!("stripes{}", std::env::consts::EXE_SUFFIX));
    p.exists().then_some(p)
}

#[test]
fn the_example_program_works_as_a_generator() {
    let Some(program) = program() else {
        eprintln!("stripes example not built next to the tests; nothing checked");
        return;
    };
    let mut r = Registry::new();
    r.register(Box::new(External {
        name: "stripes".into(),
        program,
        args: Vec::new(),
        params: vec![Param::new("band", 1.0, 32.0, 2.0)],
    }));
    let img = r
        .run("stripes", (8, 2), &[], 1, &Cancel::default())
        .unwrap();
    assert_eq!(img.get(0, 0), Some(pack([53, 97, 160, 255])));
    assert_eq!(img.get(2, 0), Some(pack([30, 30, 31, 255])));
    // The same seed gives the same image.
    let again = r
        .run("stripes", (8, 2), &[], 1, &Cancel::default())
        .unwrap();
    assert_eq!(img, again);
}
