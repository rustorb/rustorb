#!/usr/bin/env bash
# Shows how the public Rust API of the published crates differs between a
# base commit (default origin/main) and the working tree, for the
# refactoring PRs (docs/refactoring.md, "公開 API を確かめる"). Prints
# nothing but the crate names when nothing changed, and exits 1 if
# something did.
#
#     tools/public-api-diff.sh [BASE] [CRATE...]
#
# Needs a nightly toolchain (rustdoc's JSON output) and cargo-public-api:
#
#     rustup toolchain install nightly --profile minimal
#     cargo install cargo-public-api --locked
#
# The listing covers every `pub` item reachable from outside, with its full
# signature, and the `#[no_mangle]` functions of rustorb-ffi (the C ABI).
# The base commit is checked out in a temporary git worktree; its listings
# are built there, so the working tree may have uncommitted changes.
#
# PUBLIC_API_TOOLCHAIN picks the toolchain (default: nightly). The CI job
# (.github/workflows/public-api.yml) pins a dated nightly, because the
# shape of rustdoc's JSON changes between nightlies.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"
toolchain="${PUBLIC_API_TOOLCHAIN:-nightly}"
base="${1:-origin/main}"
shift || true
crates=("$@")
if [ ${#crates[@]} -eq 0 ]; then
  crates=(rustorb-cdr rustorb-giop rustorb-core rustorb-naming rustorb-ifr
          rustorb-typesupport rustorb-ffi)
fi

work="$(mktemp -d)"
cleanup() {
  git -C "$root" worktree remove --force "$work/base" >/dev/null 2>&1 || true
  rm -rf "$work"
}
trap cleanup EXIT

git -C "$root" worktree add --detach "$work/base" "$base" >/dev/null 2>&1

listing() { # DIR CRATE OUT
  if ! (cd "$1" && cargo "+$toolchain" public-api -p "$2" -sss --color never) \
      > "$3" 2> "$3.log"; then
    cat "$3.log" >&2
    exit 2
  fi
}

status=0
for crate in "${crates[@]}"; do
  echo "== $crate"
  # The base worktree shares target/ with the working tree so the
  # dependencies are built once.
  CARGO_TARGET_DIR="$root/target" listing "$work/base" "$crate" "$work/$crate.base"
  listing "$root" "$crate" "$work/$crate.head"
  if ! diff -u --label "$crate@$base" --label "$crate@HEAD" \
      "$work/$crate.base" "$work/$crate.head"; then
    status=1
  fi
done
exit $status
