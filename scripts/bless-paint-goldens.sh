#!/bin/sh
# Rewrites the reference images of the compositing tests in
# crates/xd-art-paint/tests/golden from the current code. Only after a deliberate
# change: look at every changed image before committing it.
set -e
cd "$(dirname "$0")/.."
XD_ART_BLESS=1 cargo test -p xd-art-paint --test golden
git status --short crates/xd-art-paint/tests/golden
