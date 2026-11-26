#!/bin/sh
# Writes docs/studio/shortcuts.md from Studio's shortcut table, the one the app binds.
#
# usage: scripts/gen-shortcuts.sh
#
# The page is made by keys::shortcuts_markdown; the test that checks it is up to date
# writes it when XD_ART_WRITE_SHORTCUTS is set.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
XD_ART_WRITE_SHORTCUTS=1 cargo test -q -p xd-art-gui the_shortcuts_page_matches_the_table
echo "wrote docs/studio/shortcuts.md"
