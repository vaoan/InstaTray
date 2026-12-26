#!/bin/bash
# Runs every test: the Rust workspace (back/: engine, back, icons, window) with cargo, the Java engine library
# (core/, published for Unichat) with its plain-main tests (no JUnit: the build has no dependencies), and LangTest
# (the English tables in lang/en against every Spanish literal of the Rust sources and .slint files; it reads them
# with src/Lang.java, the only Java left of the app).
set -euo pipefail
cd "$(dirname "$0")"

JDK="${JAVA_HOME:-/opt/homebrew/opt/openjdk}"
OUT=build/test-classes # LangTest
CORE_OUT=build/core-test-classes
rm -rf "$OUT" "$CORE_OUT"

failed=0
CARGO="$(command -v cargo || true)"
[ -z "$CARGO" ] && [ -x /opt/homebrew/opt/rustup/bin/cargo ] && CARGO=/opt/homebrew/opt/rustup/bin/cargo
if [ -n "$CARGO" ]; then
    export PATH="$(dirname "$CARGO"):$PATH" # rustup's cargo finds rustc next to it
    (cd back && "$CARGO" test -q --workspace 2>&1 | grep -E '^(test result|error|failures|---- )|FAILED|panicked' ; exit "${PIPESTATUS[0]}") || failed=1
    # the channel's fake back (fake parts, text commands to inspect it): RemoteTest talks to it (else: SKIP)
    (cd back && "$CARGO" build -q -p instatray --example fake_back) || failed=1
else
    echo "SKIP Rust: no cargo"
fi

# the engine library: on its own, it depends on nothing else here
"$JDK/bin/javac" --release 21 -d "$CORE_OUT" core/src/instatray/core/*.java core/test/instatray/core/*.java
for f in core/test/instatray/core/*Test.java; do
    "$JDK/bin/java" -Djava.awt.headless=true -cp "$CORE_OUT" "instatray.core.$(basename "$f" .java)" || failed=1
done

# LangTest (src/Lang.java + test/T.java)
APP_SOURCES=(src/Lang.java test/T.java test/LangTest.java)
APP_TESTS=(test/LangTest.java)
"$JDK/bin/javac" --release 21 -d "$OUT" "${APP_SOURCES[@]}"
cat lang/en/*.tsv > "$OUT/en.tsv"
for f in "${APP_TESTS[@]}"; do
    "$JDK/bin/java" -Djava.awt.headless=true -cp "$OUT" "$(basename "$f" .java)" || failed=1
done
exit $failed
