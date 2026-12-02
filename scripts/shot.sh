#!/usr/bin/env bash
set -euo pipefail

usage() {
    printf 'Usage: scripts/shot.sh [--demo] <label>\n' >&2
    exit 2
}

demo=0
label=''
for arg in "$@"; do
    case "$arg" in
        --demo) demo=1 ;;
        -*) usage ;;
        *)
            [[ -z "$label" ]] || usage
            label=$arg
            ;;
    esac
done
[[ "$label" =~ ^[a-zA-Z0-9_-]+$ ]] || usage

repo_root=$(CDPATH= cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd "$repo_root"
cargo build --release
shot_tmp=$(mktemp -d "${TMPDIR:-/tmp}/synapse-shot-${label}.XXXXXX")
keep_tmp=0
trap 'if (( ! keep_tmp )); then rm -rf "$shot_tmp"; fi' EXIT

shots=(jobs:93x37:light thread:93x37:light commits:93x37:light jobs:93x37:dark)
if (( demo )); then
    shots=(jobs:93x37:light thread:93x50:light commits:93x24:light jobs:93x37:dark thread:93x50:dark commits:93x24:dark)
else
    shots+=(jobs:83x55:light)
fi
if (( demo )); then
    out=docs/images
else
    out=.shots
fi
mkdir -p "$out"
chrome=${CHROME_BIN:-/Applications/Google Chrome.app/Contents/MacOS/Google Chrome}
failed=0

for shot in "${shots[@]}"; do
    IFS=: read -r view size theme <<<"$shot"
    name="${view}-${size}"
    [[ "$theme" == light ]] || name="${name}-${theme}"
    if (( demo )); then
        name="${view}-${theme}"
    else
        name="${label}-${name}"
    fi
    svg="$shot_tmp/${name}.svg"
    (( demo )) || svg="$out/${name}.svg"
    args=(--screenshot "$svg" --size "$size" --view "$view" --theme "$theme")
    if (( demo )); then
        args+=(--demo --job "UI 정리")
    fi
    if ! ./target/release/synapse "${args[@]}"; then
        failed=1
        printf '건너뜀: %s\n' "$name"
        continue
    fi
    dimensions=$(sed -nE '1s/.*width="([0-9.]+)" height="([0-9.]+)".*/\1 \2/p' "$svg")
    read -r width height <<<"$dimensions"
    read -r width height < <(python3 - "$width" "$height" <<'PYSIZE'
import math
import sys
print(*(math.ceil(float(value)) for value in sys.argv[1:]))
PYSIZE
    )
    png="$shot_tmp/${name}.png"
    profile=$(mktemp -d "$shot_tmp/chrome.XXXXXX")
    if perl -e 'alarm 40; exec @ARGV' "$chrome" \
        --headless=new --disable-gpu --no-first-run --no-default-browser-check \
        --hide-scrollbars --force-device-scale-factor=2 --default-background-color=00000000 \
        --user-data-dir="$profile" --window-size="$width,$height" \
        --screenshot="$png" "file://$(cd "$(dirname "$svg")" && pwd)/$(basename "$svg")" \
        >"$shot_tmp/${name}-chrome.log" 2>&1 \
        && python3 - "$png" "$width" "$height" <<'PYPNG'
import struct
import sys
with open(sys.argv[1], 'rb') as image:
    header = image.read(24)
assert header[:8] == b'\x89PNG\r\n\x1a\n', 'Invalid PNG'
actual = struct.unpack('>II', header[16:24])
expected = tuple(int(value) * 2 for value in sys.argv[2:])
assert actual == expected, f'PNG size {actual}, expected {expected}'
PYPNG
    then
        mv "$png" "$out/${name}.png"
        printf '%s\n' "$out/${name}.png"
    else
        keep_tmp=1
        failed=1
        printf 'PNG 변환 실패, SVG 보존: %s\n' "$svg" >&2
    fi
done
if (( demo && ! failed )); then
    rm -f docs/images/*-93x37*.png
fi
exit "$failed"
