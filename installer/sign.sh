#!/usr/bin/env bash
# Writes and signs update.json for the installer in FOLDER (see src/update.rs).
# Usage: UPDATE_KEY="<private key>" installer/sign.sh FOLDER VERSION
set -euo pipefail
folder=$1
version=$2
root=$(cd "$(dirname "$0")/.." && pwd)

if [ -z "${UPDATE_KEY:-}" ]; then
  echo "::error::The UPDATE_KEY secret is missing, so this version can't be signed."
  exit 1
fi

shopt -s nullglob
installers=("$folder"/*-setup.exe)
if [ ${#installers[@]} != 1 ] || [[ "${installers[0]}" != *"_${version}_"* ]]; then
  echo "::error::Expected one installer for $version, found: ${installers[*]:-none}"
  exit 1
fi
file=$(basename "${installers[0]}")

umask 077
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# A key pasted on Windows can have other line endings, or miss the last one.
printf '%s\n' "$UPDATE_KEY" | tr -d '\r' > "$work/key"
if ! grep -q -- '-----BEGIN OPENSSH PRIVATE KEY-----' "$work/key" || ! grep -q -- '-----END OPENSSH PRIVATE KEY-----' "$work/key"; then
  echo "::error::UPDATE_KEY isn't a whole private key file, from its BEGIN line to its END line."
  exit 1
fi
if ! why=$(ssh-keygen -y -P "" -f "$work/key" 2>&1 > /dev/null); then
  case $why in
    *passphrase*) echo "::error::The key in UPDATE_KEY has a passphrase. Make one without." ;;
    *) echo "::error::The key in UPDATE_KEY is damaged." ;;
  esac
  exit 1
fi

printf '{"version":"%s","file":"%s","size":%s,"sha256":"%s"}' \
  "$version" "$file" "$(stat -c %s "$folder/$file")" "$(sha256sum "$folder/$file" | cut -d' ' -f1)" > "$folder/update.json"
rm -f "$folder/update.json.sig"
ssh-keygen -Y sign -f "$work/key" -n game-tracker-update "$folder/update.json"

# Signed with another key than the one in the app, no copy would accept it.
echo "app $(cut -d' ' -f1,2 "$root/assets/update-key.pub")" > "$work/allowed"
if ! ssh-keygen -Y verify -f "$work/allowed" -I app -n game-tracker-update -s "$folder/update.json.sig" < "$folder/update.json"; then
  echo "::error::UPDATE_KEY doesn't belong to assets/update-key.pub."
  exit 1
fi
