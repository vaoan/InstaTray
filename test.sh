#!/bin/bash
# Compiles the engine library (core/), src/ and the tests, and runs every test main (no JUnit: the build has no
# dependencies): test/*Test.java (the app) and core/test/instatray/core/*Test.java (the library). With cargo it also
# runs the Rust back's tests (back/) and builds its fake back, which RemoteTest talks to (else: SKIP).
set -euo pipefail
cd "$(dirname "$0")"

JDK="${JAVA_HOME:-/opt/homebrew/opt/openjdk}"
OUT=build/test-classes
rm -rf "$OUT"
mkdir -p "$OUT"
"$JDK/bin/javac" --release 21 -d "$OUT" core/src/instatray/core/*.java core/test/instatray/core/*.java src/*.java test/*.java

cat lang/en/*.tsv > "$OUT/en.tsv"

failed=0
CARGO="$(command -v cargo || true)"
[ -z "$CARGO" ] && [ -x /opt/homebrew/opt/rustup/bin/cargo ] && CARGO=/opt/homebrew/opt/rustup/bin/cargo
if [ -n "$CARGO" ]; then
    export PATH="$(dirname "$CARGO"):$PATH" # rustup's cargo finds rustc next to it
    (cd back && "$CARGO" test -q --workspace 2>&1 | grep -E '^(test result|error|failures|---- )|FAILED|panicked' ; exit "${PIPESTATUS[0]}") || failed=1
    (cd back && "$CARGO" build -q -p instatray --example fake_back) || failed=1
else
    echo "SKIP Rust back: no cargo"
fi
for f in core/test/instatray/core/*Test.java; do
    "$JDK/bin/java" -Djava.awt.headless=true -cp "$OUT" "instatray.core.$(basename "$f" .java)" || failed=1
done
for f in test/*Test.java; do
    name=$(basename "$f" .java)
    "$JDK/bin/java" -Djava.awt.headless=true -cp "$OUT" "$name" || failed=1
done
exit $failed
