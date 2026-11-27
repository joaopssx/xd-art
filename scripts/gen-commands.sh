#!/bin/sh
# Writes docs/studio/commands.md from Studio's shortcut table and the scripts' command
# table, the ones app.command reads.
#
# usage: scripts/gen-commands.sh
#
# The page is made by keys::commands_markdown; the test that checks it is up to date
# writes it when XD_ART_WRITE_COMMANDS is set.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
XD_ART_WRITE_COMMANDS=1 cargo test -q -p xd-art-gui the_command_page_matches_the_tables
echo "wrote docs/studio/commands.md"
