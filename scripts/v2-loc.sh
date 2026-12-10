#!/bin/sh
# Lines of code for the v2 size goal (docs/v2/GOAL.md): app and test Swift,
# and the Rust engine. Prints one line per group and a total.
cd "$(dirname "$0")/.."
count() { find "$@" -type f 2>/dev/null | xargs cat 2>/dev/null | wc -l | tr -d ' '; }
app=$(count RTI/Sources RTI/Core -name '*.swift')
tests=$(count RTI/Tests RTI/RenderTests -name '*.swift')
engine=$(count engine/src -name '*.rs')
mac=$(count mac/Sources -name '*.swift')
echo "swift_app $app"
echo "swift_tests $tests"
echo "rust_engine $engine"
echo "v2_mac_app $mac"
echo "app_total $((app + engine + mac))"
