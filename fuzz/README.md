# Fuzz targets

cargo-fuzz targets for the Studio file readers: `xda`, `png`, `gif` and `palette`. They
are not part of the workspace, since libFuzzer needs a nightly compiler.

```sh
cargo install cargo-fuzz
cargo +nightly fuzz run xda -- -max_total_time=60
```

Crashes land in `fuzz/artifacts/`; turn each one into a test in
`crates/xd-art-fmt/tests/robust.rs` before fixing it. The same readers also get damaged
and random input on every `cargo test` from that file.
