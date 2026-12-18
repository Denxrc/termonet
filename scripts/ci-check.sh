#!/usr/bin/env sh
# Full local CI verification mirroring .github/workflows/ci.yml and release.yml.
# Usage:
#   ./scripts/ci-check.sh           # fmt, clippy, tests (default + all-features + full 8-way feature matrix)
#   ./scripts/ci-check.sh --release # also verify `cargo build --release --locked`
set -eu

SCRIPT_DIR="$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)"
REPO_ROOT="$(CDPATH='' cd -- "$SCRIPT_DIR/.." && pwd)"
cd "$REPO_ROOT"

CHECK_RELEASE=0
for arg in "$@"; do
    case "$arg" in
        --release)
            CHECK_RELEASE=1
            ;;
        -h|--help)
            printf '%s\n' \
                "Usage: $0 [--release]" \
                "Runs formatting, clippy, and all unit/integration tests across default," \
                "all-features, and every Cargo feature-matrix combination."
            exit 0
            ;;
        *)
            printf 'Unknown option: %s\n' "$arg" >&2
            exit 2
            ;;
    esac
done

START_TS="$(date +%s)"

step() {
    printf '\n==> %s\n' "$1"
}

run_matrix_case() {
    label="$1"
    shift
    step "Feature matrix [$label]: clippy + tests"
    cargo clippy --all-targets "$@" -- -D warnings
    cargo test --locked "$@" --quiet
}

step "Format check (cargo fmt --all -- --check)"
cargo fmt --all -- --check

step "Default features: clippy + tests"
cargo clippy --all-targets -- -D warnings
cargo test --locked --quiet

step "All features: clippy + tests"
cargo clippy --all-targets --all-features -- -D warnings
cargo test --locked --all-features --quiet

# Full feature matrix matching .github/workflows/ci.yml
run_matrix_case "no-default-features" --no-default-features
run_matrix_case "tui-only" --no-default-features --features tui
run_matrix_case "images" --no-default-features --features images
run_matrix_case "video" --no-default-features --features video
run_matrix_case "wayland" --no-default-features --features wayland
run_matrix_case "wayland,video" --no-default-features --features wayland,video
run_matrix_case "x11" --no-default-features --features x11
run_matrix_case "de" --no-default-features --features de
run_matrix_case "tui,images" --no-default-features --features tui,images
run_matrix_case "tui,registry" --no-default-features --features tui,registry

if [ "$CHECK_RELEASE" -eq 1 ]; then
    step "Release binary build check (cargo build --release --locked)"
    cargo build --release --locked
fi

END_TS="$(date +%s)"
ELAPSED=$((END_TS - START_TS))
printf '\n✔ All CI checks passed in %ss.\n' "$ELAPSED"
