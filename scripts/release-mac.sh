#!/usr/bin/env bash
# Attach Keys Translate to an existing keyboard release. Safe to retry
# after a signing or network failure, even if the checkout has moved on.
set -euo pipefail
cd "$(dirname "$0")/.."
TAG="${1:?usage: scripts/release-mac.sh v0.1.NUMBER}"
[[ "$(uname)" = Darwin && "$TAG" =~ ^v0\.1\.[0-9]+$ ]] || { echo "expected a Keys tag on macOS" >&2; exit 1; }
SHA="$(git rev-parse "refs/tags/$TAG^{commit}")"
[ "$(git ls-remote --refs origin "refs/tags/$TAG" | cut -f1)" = "$SHA" ] || { echo "tag mismatch" >&2; exit 1; }
[ "$(gh release view "$TAG" --json isDraft --jq .isDraft)" = false ] || { echo "release is not published" >&2; exit 1; }

OUT="$(mktemp -d)"
trap 'rm -rf "$OUT"' EXIT
# Compile the tagged source in isolation. Reuse the Rust build cache.
git archive "$SHA" | tar -x -C "$OUT"
mkdir -p target
ln -s "$PWD/target" "$OUT/target"
ZIP="ccez-keys-mac-$TAG.zip"
(
  cd "$OUT"
  unset CARGO_TARGET_DIR
  scripts/mac-bundle.sh "${TAG#v}"
  ditto -c -k --keepParent dist/ccez-keys.app "$ZIP"
  shasum -a 256 "$ZIP" > "$ZIP.sha256"
)
gh release upload "$TAG" "$OUT/$ZIP" "$OUT/$ZIP.sha256" --clobber
echo "Mac released $TAG"
