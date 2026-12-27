#!/bin/bash
# Everything that keeps the code healthy, in one run; any failure makes the exit code non-zero.
#   Rust (back/: engine, back, icons, window): rustfmt, the Slint formatter, clippy (pedantic, warnings are errors)
#   for macOS and for Windows, then the tests, measured by cargo-llvm-cov against a floor of covered lines.
#   Java: the engine library (core/, published for Unichat) with its plain-main tests (no JUnit: the build has no
#   dependencies), the parity table the Rust engine is checked against (back/engine/tests/java_parity.tsv,
#   regenerated from the Java library and compared), and LangTest (the English tables in lang/en against every
#   Spanish literal of the Rust sources and .slint files; it reads them with src/Lang.java, the only Java left of
#   the app).
#   Dependencies: cargo-machete (declared but unused) and cargo-deny (licences, RustSec advisories, sources).
# A missing tool prints SKIP and the rest still runs (cargo, slint-lsp, cargo-llvm-cov, the Windows target,
# cargo-machete, cargo-deny).
set -uo pipefail
cd "$(dirname "$0")"

# Lines of Rust the tests must run (cargo llvm-cov, examples / previews / binaries' main / test files left out).
# 80.27 % reached on 2026-12-27: raise it with the tests, never lower it to make a change pass.
COVERAGE_FLOOR=80
COVERAGE_IGNORE='(examples/|/bin/|src/main\.rs|src/preview\.rs|ui_tests\.rs|fetch_test\.rs|lang_check\.rs|/tests/)'

JDK="${JAVA_HOME:-/opt/homebrew/opt/openjdk}"
OUT=build/test-classes # LangTest
CORE_OUT=build/core-test-classes
rm -rf "$OUT" "$CORE_OUT"

failed=0
# step NAME COMMAND...: runs it, says FAIL (and remembers it) when it fails
step() {
    local name="$1"
    shift
    if ! "$@"; then
        echo "FAIL $name"
        failed=1
    fi
}

# in_back COMMAND...: runs it in back/ (the Rust workspace)
in_back() { (cd back && "$@"); }

# Shows only what matters of a test run: results, failures, panics.
results() {
    grep -E '^(test result|error|failures|---- )|FAILED|panicked|TOTAL'
}

CARGO="$(command -v cargo || true)"
[ -z "$CARGO" ] && [ -x /opt/homebrew/opt/rustup/bin/cargo ] && CARGO=/opt/homebrew/opt/rustup/bin/cargo
if [ -n "$CARGO" ]; then
    export PATH="$(dirname "$CARGO"):$HOME/.cargo/bin:$PATH" # rustup's cargo finds rustc next to it

    step rustfmt in_back cargo fmt --all --check

    # Slint: slint-lsp has no --check, so each file is formatted to stdout and compared
    if command -v slint-lsp >/dev/null; then
        slint_unformatted=()
        for f in back/window/ui/*.slint; do
            slint-lsp format "$f" 2>/dev/null | cmp -s - "$f" || slint_unformatted+=("$f")
        done
        if [ ${#slint_unformatted[@]} -gt 0 ]; then
            echo "FAIL slint format (slint-lsp format -i ${slint_unformatted[*]})"
            failed=1
        fi
    else
        echo "SKIP Slint format: no slint-lsp (cargo install slint-lsp)"
    fi

    step "clippy macOS" in_back cargo clippy -q --workspace --all-targets -- -D warnings
    if rustup target list --installed 2>/dev/null | grep -qx x86_64-pc-windows-gnu; then
        step "clippy Windows" in_back cargo clippy -q --workspace --all-targets --target x86_64-pc-windows-gnu \
            -- -D warnings
    else
        echo "SKIP clippy for Windows: no x86_64-pc-windows-gnu target (rustup target add x86_64-pc-windows-gnu)"
    fi

    # the tests: under cargo-llvm-cov when it is there (one run tests and measures), else plain cargo test
    if command -v cargo-llvm-cov >/dev/null; then
        (in_back env CARGO_INCREMENTAL=0 cargo llvm-cov --workspace --summary-only \
            --ignore-filename-regex "$COVERAGE_IGNORE" --fail-under-lines "$COVERAGE_FLOOR" 2>&1 | results
        exit "${PIPESTATUS[0]}") || { echo "FAIL Rust tests or coverage under ${COVERAGE_FLOOR}% of lines"; failed=1; }
    else
        echo "SKIP coverage: no cargo-llvm-cov (cargo install cargo-llvm-cov; rustup component add llvm-tools-preview)"
        (in_back cargo test -q --workspace 2>&1 | results; exit "${PIPESTATUS[0]}") \
            || { echo "FAIL Rust tests"; failed=1; }
    fi
    # the channel's fake back (fake parts, text commands to inspect it), for trying the window by hand
    step "fake_back" in_back cargo build -q -p instatray --example fake_back

    # dependencies: none declared and unused (cargo-machete), and the tree's licences, advisories and sources
    # (cargo-deny, back/deny.toml)
    if command -v cargo-machete >/dev/null; then
        step "cargo machete" in_back bash -c 'cargo machete >/dev/null || cargo machete'
    else
        echo "SKIP unused dependencies: no cargo-machete (cargo install cargo-machete)"
    fi
    if command -v cargo-deny >/dev/null; then
        # cargo-deny fetches the RustSec advisory database first; offline, the copy fetched last time is used
        deny_out="$(in_back cargo deny --log-level error check 2>&1)"
        if [ $? -ne 0 ]; then
            if grep -q "failed to fetch advisory database" <<<"$deny_out"; then
                if ls "${CARGO_HOME:-$HOME/.cargo}"/advisory-dbs/*/ >/dev/null 2>&1; then
                    echo "WARN cargo deny: no network, advisories checked against the RustSec database fetched before"
                    step "cargo deny" in_back cargo deny --offline --log-level error check
                else
                    echo "SKIP advisories: no network and no RustSec database fetched yet"
                    step "cargo deny" in_back cargo deny --log-level error check bans licenses sources
                fi
            else
                echo "$deny_out"
                echo "FAIL cargo deny"
                failed=1
            fi
        fi
    else
        echo "SKIP dependency policy: no cargo-deny (brew install cargo-deny)"
    fi
else
    echo "SKIP Rust: no cargo"
fi

# the engine library: on its own, it depends on nothing else here
step "javac core" "$JDK/bin/javac" --release 21 -d "$CORE_OUT" core/src/instatray/core/*.java core/test/instatray/core/*.java
for f in core/test/instatray/core/*Test.java; do
    step "$(basename "$f" .java)" "$JDK/bin/java" -cp "$CORE_OUT" "instatray.core.$(basename "$f" .java)"
done

# the Rust engine's parity table (java_parity.rs checks Rust against it): regenerated from the Java library, it must
# equal the committed one, else the two engines drifted (or the table wasn't regenerated after a Java change)
PARITY=back/engine/tests/java_parity.tsv
PARITY_OUT=build/parity-classes
rm -rf "$PARITY_OUT"
parity_same() {
    "$JDK/bin/javac" --release 21 -d "$PARITY_OUT" core/src/instatray/core/*.java back/engine/tests/JavaParity.java \
        && "$JDK/bin/java" -cp "$PARITY_OUT" instatray.core.JavaParity "$PARITY" | cmp -s - "$PARITY" \
        || { echo "java_parity.tsv differs from what the Java library answers (see JavaParity.java to regenerate it)"
             return 1; }
}
step "java parity" parity_same

# LangTest (src/Lang.java + test/T.java)
APP_SOURCES=(src/Lang.java test/T.java test/LangTest.java)
APP_TESTS=(test/LangTest.java)
step "javac LangTest" "$JDK/bin/javac" --release 21 -d "$OUT" "${APP_SOURCES[@]}"
cat lang/en/*.tsv > "$OUT/en.tsv"
for f in "${APP_TESTS[@]}"; do
    step "$(basename "$f" .java)" "$JDK/bin/java" -Djava.awt.headless=true -cp "$OUT" "$(basename "$f" .java)"
done

[ $failed -eq 0 ] && echo "ALL OK" || echo "SOMETHING FAILED"
exit $failed
