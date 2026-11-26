#!/bin/sh
# Lists, for Portuguese and for each language file given, which interface strings have
# no translation yet.
#
# usage: scripts/missing-translations.sh [language files...]
#        scripts/missing-translations.sh --template new.txt
#
# The strings come from the sources of the app and the command line tool, the same
# list the completeness test of xd-art-text checks Portuguese against. --template
# writes a language file with every string and no translations, to start from.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
# A path as the test program reads it: under Git Bash on Windows, a Windows path.
native() {
    p="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
    if command -v cygpath >/dev/null 2>&1; then cygpath -m "$p"; else printf '%s' "$p"; fi
}
files=""
template=""
while [ $# -gt 0 ]; do
    case "$1" in
        --template) template=$(native "$2"); shift 2 ;;
        *) files="$files$(native "$1");"; shift ;;
    esac
done
cd "$root"
XD_ART_LANG_FILES="$files" XD_ART_LANG_TEMPLATE="$template" \
    cargo test -q -p xd-art-text missing_translations_report -- --ignored --nocapture
