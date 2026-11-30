#!/bin/sh
# Render the Homebrew formula for one release to stdout.
# Usage: render.sh VERSION AARCH64_SHA256 X86_64_SHA256
set -eu
[ $# -eq 3 ] || { echo "usage: $0 VERSION AARCH64_SHA256 X86_64_SHA256" >&2; exit 2; }
version=$1 arm=$2 intel=$3
echo "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$' || { echo "bad version: $version" >&2; exit 1; }
for sha in "$arm" "$intel"; do
  echo "$sha" | grep -Eq '^[0-9a-f]{64}$' || { echo "bad sha256: $sha" >&2; exit 1; }
done
sed -e "s/REPLACE_VERSION/$version/g" \
    -e "s/REPLACE_WITH_AARCH64_SHA256/$arm/" \
    -e "s/REPLACE_WITH_X86_64_SHA256/$intel/" \
    "$(dirname "$0")/rfleet.rb"
