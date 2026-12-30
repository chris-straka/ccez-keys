#!/usr/bin/env bash
# Install a prebuilt host helper. Leave the existing private proxy in place.
set -euo pipefail
binary=${1:?Pass the built keys-faces executable}
repo=$(cd "$(dirname "$0")/../.." && pwd)
root="$HOME/Library/Application Support/ccez-keys/faces"
label=uk.ccez.keys.faces
domain="gui/$(id -u)"
plist="$HOME/Library/LaunchAgents/$label.plist"
dest="$HOME/.local/bin/keys-faces"

codesign --verify --strict "$binary"
mkdir -p "$root/data" "$(dirname "$dest")" "$(dirname "$plist")"
install -m 644 "$repo/docs/faces.html" "$root/index.html"
install -m 644 "$repo/docs/faces.html" "$root/faces.html"
install -m 644 "$repo/data/faces.json" "$root/data/faces.json"
install -m 755 "$binary" "$dest.new"
mv -f "$dest.new" "$dest"

plutil -create xml1 "$plist.new"
plutil -insert Label -string "$label" "$plist.new"
plutil -insert ProgramArguments -array "$plist.new"
plutil -insert ProgramArguments.0 -string "$dest" "$plist.new"
plutil -insert KeepAlive -bool YES "$plist.new"
plutil -lint "$plist.new"
if launchctl print "$domain/$label" >/dev/null 2>&1; then
    launchctl bootout "$domain/$label"
fi
mv -f "$plist.new" "$plist"
launchctl bootstrap "$domain" "$plist"
for path in / /faces.html /data/faces.json; do
    file=${path#/}
    curl -fsS --retry 4 --retry-connrefused --max-time 5 "http://127.0.0.1:8819$path" |
        cmp - "$root/${file:-index.html}"
done
