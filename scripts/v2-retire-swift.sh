#!/bin/sh
# M5, path A (docs/v2/GOAL.md): retire the Swift app once Hex wins the
# capture bake-off and v2 has run for two weeks of real calls. Hex records,
# `rti` keeps the record, `RTI v2.app` asks and shows research progress, and
# `rti upgrade` keeps Soniox for the after-call transcript.
#
#   scripts/v2-retire-swift.sh           dry run: what goes, and the line counts
#   scripts/v2-retire-swift.sh --apply   git rm it all and install the v2 contract
#
# The generated research fixture already lives in engine/eval/corpus, so the
# Swift fixtures can go with the app.
set -e
cd "$(dirname "$0")/.."

GONE="RTI Packaging Makefile .github/workflows/ci.yml
scripts/RecordingWriterBenchmark.swift scripts/TranscriptMergeBenchmark.swift
scripts/build-beta.sh scripts/install-local.sh scripts/make-dmg.sh scripts/verify-dmg.sh
scripts/release.sh scripts/stamp-package-pins.py scripts/make-recording-acceptance-fixtures.py
scripts/recording-acceptance-report.py scripts/recording-writer-benchmark.py
scripts/transcript-merge-benchmark.py scripts/meeting-close-climb.py
scripts/meeting-close-eval.py scripts/research-replay-fixture.py"

lines() { find "$@" -type f \( -name '*.swift' -o -name '*.rs' -o -name '*.py' -o -name '*.sh' -o -name '*.yml' -o -name Makefile \) 2>/dev/null | xargs cat 2>/dev/null | wc -l | tr -d ' '; }

echo "Removes:"
for p in $GONE; do
  [ -e "$p" ] && printf '  %-48s %s lines\n' "$p" "$(lines "$p")"
done
echo "Total removed: $(lines $GONE) lines"
echo "Kept: engine/ $(lines engine/src) lines of Rust, mac/ $(lines mac/Sources) lines of Swift"

if [ "$1" != "--apply" ]; then
  echo "Dry run. Pass --apply to remove them."
  exit 0
fi

existing=""
for p in $GONE; do [ -e "$p" ] && existing="$existing $p"; done
# shellcheck disable=SC2086
git rm -r -q $existing
git mv -f docs/v2/CLAUDE.md CLAUDE.md
echo "Removed. CLAUDE.md is now the v2 contract; review docs/ for history to keep."
