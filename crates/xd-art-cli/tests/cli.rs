//! Runs the real binary.

use std::path::PathBuf;
use std::process::Command;

use xd_art_core::buffer::Image;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_xd-art-cli"))
}

fn workdir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("xd-art-cli-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn sample(dir: &std::path::Path) -> PathBuf {
    let mut img = Image::new(80, 50, [0; 3]).unwrap();
    for y in 0..50 {
        for x in 0..80 {
            img.set(x, y, [(x * 3) as u8, (y * 5) as u8, 90, 255]);
        }
    }
    let p = dir.join("in.png");
    xd_art_core::io::save(&img, &p).unwrap();
    p
}

#[test]
fn convert_writes_the_requested_size() {
    let d = workdir("size");
    let input = sample(&d);
    let out = d.join("out.png");
    let st = bin()
        .args([
            "convert",
            input.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
            "-w",
            "20",
            "-h",
            "10",
            "-s",
            "3",
            "-q",
        ])
        .status()
        .unwrap();
    assert!(st.success());
    let img = xd_art_core::io::load(&out).unwrap();
    assert_eq!((img.width(), img.height()), (60, 30));
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn exit_codes() {
    let d = workdir("codes");
    let input = sample(&d);
    let bad_flag = bin()
        .args(["convert", input.to_str().unwrap(), "--nope"])
        .status()
        .unwrap();
    assert_eq!(bad_flag.code(), Some(2));
    let bad_value = bin()
        .args(["convert", input.to_str().unwrap(), "-d", "wobbly"])
        .status()
        .unwrap();
    assert_eq!(bad_value.code(), Some(2));
    let missing = d.join("missing.png");
    let out = d.join("o.png");
    let failed = bin()
        .args([
            "convert",
            missing.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert_eq!(failed.code(), Some(1));
    let ok = bin().args(["list", "dithers"]).output().unwrap();
    assert!(ok.status.success());
    assert!(String::from_utf8_lossy(&ok.stdout).contains("floyd"));
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn refuses_to_overwrite_without_force() {
    let d = workdir("force");
    let input = sample(&d);
    let out = d.join("o.png");
    std::fs::write(&out, b"keep me").unwrap();
    let st = bin()
        .args([
            "convert",
            input.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
            "-q",
        ])
        .status()
        .unwrap();
    assert_eq!(st.code(), Some(1));
    assert_eq!(std::fs::read(&out).unwrap(), b"keep me");
    let st = bin()
        .args([
            "convert",
            input.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
            "-q",
            "-f",
        ])
        .status()
        .unwrap();
    assert!(st.success());
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn recipe_round_trip_gives_the_same_pixels() {
    let d = workdir("recipe");
    let input = sample(&d);
    let (a, b, r) = (d.join("a.png"), d.join("b.png"), d.join("r.json"));
    let s = |args: &[&str]| assert!(bin().args(args).status().unwrap().success());
    s(&[
        "convert",
        input.to_str().unwrap(),
        "-o",
        a.to_str().unwrap(),
        "-w",
        "24",
        "-d",
        "bayer8x8",
        "--hue",
        "40",
        "--save-recipe",
        r.to_str().unwrap(),
        "-q",
    ]);
    s(&[
        "convert",
        input.to_str().unwrap(),
        "-o",
        b.to_str().unwrap(),
        "--recipe",
        r.to_str().unwrap(),
        "-q",
    ]);
    assert_eq!(
        xd_art_core::io::load(&a).unwrap(),
        xd_art_core::io::load(&b).unwrap()
    );
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn batch_with_json_lines() {
    let d = workdir("batch");
    let input = sample(&d);
    std::fs::copy(&input, d.join("second.png")).unwrap();
    std::fs::write(d.join("broken.png"), b"not a png").unwrap();
    let out = d.join("out");
    let pattern = d.join("*.png");
    let o = bin()
        .args([
            "batch",
            pattern.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
            "--json",
            "-w",
            "16",
            "--texture-names",
        ])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1), "one file is broken");
    let text = String::from_utf8_lossy(&o.stdout);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 4, "{text}");
    assert!(lines.iter().filter(|l| l.contains(r#""ok":true"#)).count() == 2);
    assert!(
        lines
            .iter()
            .any(|l| l.contains(r#""ok":false"#) && l.contains("broken.png"))
    );
    assert_eq!(lines[3], r#"{"summary":true,"converted":2,"failed":1}"#);
    assert!(out.join("second_16.png").exists());
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn lua_scripts_run_and_report_errors_with_lines() {
    let d = workdir("lua");
    let input = sample(&d);
    let out = d.join("lua.png");
    let script = d.join("s.lua");
    let fwd = |p: &std::path::Path| p.display().to_string().replace('\\', "/");
    std::fs::write(
        &script,
        format!(
            "local i = xd.load(\"{}\")
xd.convert(i, {{sample = {{width = 8, height = 8}}}}):save(\"{}\")
",
            fwd(&input),
            fwd(&out)
        ),
    )
    .unwrap();
    assert!(
        bin()
            .args(["run", script.to_str().unwrap()])
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(xd_art_core::io::load(&out).unwrap().width(), 8);
    std::fs::write(
        &script,
        "print(arg[1])
error('stop here')
",
    )
    .unwrap();
    let o = bin()
        .args(["--script", script.to_str().unwrap(), "first"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "first");
    assert!(String::from_utf8_lossy(&o.stderr).contains("s.lua:2"));
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn export_writes_studio_formats_with_settings() {
    let d = workdir("export");
    let input = sample(&d);
    let out = d.join("big.bmp");
    let st = bin()
        .args([
            "export",
            input.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
            "--scale",
            "2",
        ])
        .status()
        .unwrap();
    assert!(st.success());
    let bmp = std::fs::read(&out).unwrap();
    // BMP stores the width at byte 18 and the height at 22.
    assert_eq!(u32::from_le_bytes(bmp[18..22].try_into().unwrap()), 160);
    assert_eq!(
        i32::from_le_bytes(bmp[22..26].try_into().unwrap()).unsigned_abs(),
        100
    );
    let gif = d.join("once.gif");
    let st = bin()
        .args([
            "export",
            input.to_str().unwrap(),
            "-o",
            gif.to_str().unwrap(),
            "--set",
            "loop=0,palette=local",
        ])
        .status()
        .unwrap();
    assert!(st.success());
    assert!(
        !std::fs::read(&gif)
            .unwrap()
            .windows(8)
            .any(|w| w == b"NETSCAPE")
    );
    // A typo in --set and an unknown output format are errors, not silence.
    let bad = bin()
        .args([
            "export",
            input.to_str().unwrap(),
            "-o",
            gif.to_str().unwrap(),
            "--set",
            "qualty=3",
        ])
        .output()
        .unwrap();
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("qualty"));
    let bad = bin()
        .args([
            "export",
            input.to_str().unwrap(),
            "-o",
            d.join("x.doc").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!bad.status.success());
    let bad = bin()
        .args([
            "export",
            input.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
            "--frame",
            "5",
        ])
        .output()
        .unwrap();
    assert!(!bad.status.success());
}

/// The repository's `examples/studio` folder.
fn studio_example(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/studio")
        .join(name)
}

#[test]
fn script_runs_a_document_script_without_a_window() {
    let d = workdir("script");
    let input = sample(&d);
    let out = bin()
        .args(["script"])
        .arg(studio_example("gradient.lua"))
        .args(["--on"])
        .arg(&input)
        .arg("--json")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.starts_with(
            r#"{"script":"gradient.lua","ok":true,"log":["gradient over\t80\tby\t50"]"#
        ),
        "{text}"
    );
}

#[test]
fn script_permissions_come_from_the_command_line() {
    let d = workdir("script-perm");
    let input = sample(&d);
    let resize = studio_example("batch-resize.lua");
    // Without --allow the script may not read or write.
    let out = bin()
        .arg("script")
        .arg(&resize)
        .arg(&input)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("no permission"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = bin()
        .arg("script")
        .arg(&resize)
        .args(["--allow", "read,write"])
        .arg(&input)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(d.join("in-32.png").is_file());
    let st = bin()
        .arg("script")
        .arg(&resize)
        .args(["--allow", "fly"])
        .status()
        .unwrap();
    assert_eq!(st.code(), Some(2), "a mistake in the command line");
}

#[test]
fn script_errors_name_the_line_in_json() {
    let d = workdir("script-err");
    let bad = d.join("bad.lua");
    std::fs::write(&bad, "print('before')\nlocal x = nil\nx.y = 1\n").unwrap();
    let out = bin()
        .arg("script")
        .arg(&bad)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.starts_with(r#"{"script":"bad.lua","ok":false,"error":"bad.lua:3:"#),
        "{text}"
    );
}

#[test]
fn noise_with_a_fixed_seed_gives_the_same_picture() {
    let d = workdir("noise");
    let out = d.join("clouds.png");
    let run = bin()
        .args([
            "noise", "--kind", "simplex", "--seed", "7", "--size", "48x32",
        ])
        .args([
            "--scale", "12", "--levels", "6", "--low", "203040", "--high", "f0e0d0",
        ])
        .arg(&out)
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let img = xd_art_core::io::load(&out).unwrap();
    assert_eq!((img.width(), img.height()), (48, 32));
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for y in 0..32 {
        for x in 0..48 {
            for b in img.get(x, y).unwrap() {
                h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
            }
        }
    }
    // Recorded once; a change here means every saved noise picture changed too.
    assert_eq!(h, 0x2d71_4504_27df_0d18);
    let anim = d.join("loop.gif");
    let run = bin()
        .args([
            "noise", "--seed", "1", "--size", "16x16", "--frames", "4", "--fps", "10",
        ])
        .arg(&anim)
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(
        bin()
            .args(["noise", "--seed", "x", "a.png"])
            .status()
            .unwrap()
            .code()
            == Some(2)
    );
}

#[test]
fn the_hue_filter_runs_from_the_command_line() {
    let d = workdir("hue");
    let a = sample(&d);
    let out_dir = d.join("turned");
    let out = bin()
        .args(["command", "HueFilter", "hue=180", "grays=ignore"])
        .arg(&a)
        .arg("--out")
        .arg(&out_dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let before = xd_art_core::io::load(&a).unwrap();
    let after = xd_art_core::io::load(&out_dir.join("in.png")).unwrap();
    let [r0, g0, b0, _] = before.get(40, 20).unwrap();
    let [r1, g1, b1, _] = after.get(40, 20).unwrap();
    let hue = |c: [u8; 3]| xd_art_core::hsl::to_hsl(c)[0];
    let turn = (hue([r1, g1, b1]) - hue([r0, g0, b0])).rem_euclid(1.0);
    assert!((turn - 0.5).abs() < 0.01, "half a turn: {turn}");
}

#[test]
fn command_runs_one_studio_command_over_many_files() {
    let d = workdir("command");
    let a = sample(&d);
    let b = d.join("in2.png");
    std::fs::copy(&a, &b).unwrap();
    let out_dir = d.join("gray");
    let out = bin()
        .args(["command", "ChangeColorMode", "mode=gray"])
        .arg(&a)
        .arg(&b)
        .arg("--out")
        .arg(&out_dir)
        .arg("--json")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    assert_eq!(text.lines().count(), 2, "{text}");
    assert!(text.lines().all(|l| l.contains(r#""ok":true"#)), "{text}");
    for name in ["in.png", "in2.png"] {
        let img = xd_art_core::io::load(&out_dir.join(name)).unwrap();
        let [r, g, b, _] = img.get(10, 10).unwrap();
        assert!(r == g && g == b, "gray: {name}");
    }
    // A missing parameter fails that file with the command's own message.
    let out = bin()
        .args(["command", "ChangeColorMode"])
        .arg(&a)
        .arg("--out")
        .arg(&out_dir)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("needs mode"));
    for args in [
        &["command", "FitView", "x.png", "--in-place"][..],
        &["command", "SelectAll", "x.png"],
    ] {
        assert_eq!(
            bin().args(args).status().unwrap().code(),
            Some(2),
            "{args:?}"
        );
    }
}

#[test]
fn shell_runs_lua_typed_line_by_line() {
    use std::io::Write as _;
    let d = workdir("shell");
    let input = sample(&d);
    let mut child = bin()
        .arg("shell")
        .arg("--on")
        .arg(&input)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(
            b"w = sprite.width
w * 2
!!
:history
",
        )
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains(
            "> 160
> 160
"
        ),
        "{text}"
    );
    assert!(text.contains("   3  w * 2"), "{text}");
}

/// A formats folder holding the repository's example format scripts.
fn formats_folder(d: &std::path::Path) -> PathBuf {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/formats");
    let dir = d.join("formats");
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["ppm.lua", "c-array.lua"] {
        std::fs::copy(src.join(name), dir.join(name)).unwrap();
    }
    dir
}

/// `input` written as `ext` through a format script and read back as PNG: the pixels
/// must come back unchanged.
fn round_trip(name: &str, ext: &str, extra: &[&str]) {
    let d = workdir(name);
    let input = sample(&d);
    let formats = formats_folder(&d);
    let there = d.join(format!("there.{ext}"));
    let back = d.join("back.png");
    for (from, to, more) in [(&input, &there, extra), (&there, &back, &[][..])] {
        let out = bin()
            .arg("export")
            .arg(from)
            .arg("-o")
            .arg(to)
            .arg("--formats")
            .arg(&formats)
            .args(more)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{} to {}: {}",
            from.display(),
            to.display(),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let a = xd_art_core::io::load(&input).unwrap();
    let b = xd_art_core::io::load(&back).unwrap();
    assert_eq!((a.width(), a.height()), (b.width(), b.height()));
    for y in 0..a.height() {
        for x in 0..a.width() {
            assert_eq!(a.get(x, y), b.get(x, y), "{name} at {x},{y}");
        }
    }
}

#[test]
fn the_ppm_format_script_round_trips_through_the_cli() {
    round_trip("ppm", "ppm", &[]);
}

#[test]
fn the_c_array_format_script_round_trips_through_the_cli() {
    round_trip("c-array", "h", &["--set", "name=hero"]);
    let d = workdir("c-array");
    let text = std::fs::read_to_string(d.join("there.h")).unwrap();
    assert!(
        text.contains("#define HERO_WIDTH 80"),
        "the option reached the script"
    );
}

/// Every script in `examples/scripts` runs through the command line on a synthetic
/// picture, with the permissions its header declares, and ends without an error. The
/// README lists each of them.
#[test]
fn every_example_script_runs_through_the_cli() {
    let d = workdir("examples");
    let input = sample(&d);
    let out = d.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let readme = std::fs::read_to_string(root.join("examples/README.md")).unwrap();
    let mut n = 0;
    for e in std::fs::read_dir(root.join("examples/scripts")).unwrap() {
        let path = e.unwrap().path();
        if path.extension().is_none_or(|x| x != "lua") {
            continue;
        }
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            readme.contains(&format!("`{name}`")),
            "{name} is not in examples/README.md"
        );
        let code = std::fs::read_to_string(&path).unwrap();
        let allow: Vec<&str> = code
            .lines()
            .filter_map(|l| l.trim().strip_prefix("-- permissions:"))
            .flat_map(|p| p.split(',').map(str::trim))
            .collect();
        let mut cmd = bin();
        cmd.arg("script").arg(&path).arg("--on").arg(&input);
        if !allow.is_empty() {
            cmd.arg("--allow").arg(allow.join(","));
        }
        // A seed or count first, a folder second: what the scripts that take
        // arguments expect.
        let o = cmd.arg("3").arg(&out).output().unwrap();
        assert!(
            o.status.success(),
            "{name}: {}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        );
        n += 1;
    }
    assert!(n >= 10, "{n} scripts");
}
