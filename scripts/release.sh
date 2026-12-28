#!/usr/bin/env bash
# Publish the keyboard now. The Mac, Windows and Linux downloads follow.
set -euo pipefail
cd "$(dirname "$0")/.."
[ -z "$(git status --porcelain)" ] || { echo "commit first" >&2; exit 1; }
SHA="$(git rev-parse HEAD)"
TAG="v0.1.$(git rev-list --count "$SHA")"
if gh release view "$TAG" >/dev/null 2>&1; then
  echo "$TAG is released. Retry the Mac upload with scripts/release-mac.sh $TAG" >&2
  exit 1
fi
GRADLE_ONCE=1 NO_INSTALL=1 scripts/build.sh
[ "$(git rev-parse HEAD)" = "$SHA" ] && [ -z "$(git status --porcelain)" ] ||
  { echo "source changed during build" >&2; exit 1; }

OUT="$(mktemp -d)"
trap 'rm -rf "$OUT"' EXIT
APK="ccez-keys-$TAG.apk"
cp android/app/build/outputs/apk/release/app-release.apk "$OUT/$APK"
(cd "$OUT" && shasum -a 256 "$APK" > "$APK.sha256")

# Reuse a tag left by an interrupted attempt only for the same commit.
git rev-parse -q --verify "refs/tags/$TAG" >/dev/null || git tag "$TAG" "$SHA"
[ "$(git rev-parse "refs/tags/$TAG^{commit}")" = "$SHA" ] || { echo "tag mismatch" >&2; exit 1; }
git push -q origin "refs/tags/$TAG"
gh release create "$TAG" "$OUT/$APK" "$OUT/$APK.sha256" --verify-tag --title "ccez-keys $TAG" --notes "$(git log -1 --format=%s "$SHA")" --latest
echo "Android released $TAG"

if [ "$(uname)" = Darwin ]; then
  # Keep signing local. The caller can immediately download the published APK.
  LOG="$(mktemp "${TMPDIR:-/tmp}/ccez-keys-mac-$TAG.XXXXXXXX")"
  nohup scripts/release-mac.sh "$TAG" </dev/null >"$LOG" 2>&1 &
  echo "Mac upload running. Log at $LOG"
fi
