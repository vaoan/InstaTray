# Sourced by build.sh and test.sh: CARGO = the cargo found ("" when there is none); its folder goes first on PATH
# (rustup's cargo finds rustc next to it; both scripts then just say `cargo`), then ~/.cargo/bin (slint-lsp,
# cargo-llvm-cov, cargo-deny, cargo-machete).
# An app or a shell started outside a login shell may not have rustup's folder on PATH: Homebrew's rustup is tried.
CARGO="$(command -v cargo || true)"
if [ -z "$CARGO" ] && [ -x /opt/homebrew/opt/rustup/bin/cargo ]; then
    CARGO=/opt/homebrew/opt/rustup/bin/cargo
fi
if [ -n "$CARGO" ]; then
    PATH="$(dirname "$CARGO"):$HOME/.cargo/bin:$PATH"
    export PATH
fi

# windows_target: 0 when rustup has the x86_64-pc-windows-gnu target (`rustup target add x86_64-pc-windows-gnu`):
# enough for clippy; linking the .exe files also needs mingw-w64 (build.sh checks that)
windows_target() {
    rustup target list --installed 2>/dev/null | grep -qx x86_64-pc-windows-gnu
}
