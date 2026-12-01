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
(( demo )) || shots+=(jobs:83x55:light)
if (( demo )); then
    out=docs/images
else
    out=.shots
fi
mkdir -p "$out"

for shot in "${shots[@]}"; do
    IFS=: read -r view size theme <<<"$shot"
    name="${view}-${size}"
    [[ "$theme" == light ]] || name="${name}-${theme}"
    (( demo )) || name="${label}-${name}"
    svg="$shot_tmp/${name}.svg"
    (( demo )) || svg="$out/${name}.svg"
    args=(--screenshot "$svg" --size "$size" --view "$view" --theme "$theme")
    if (( demo )); then
        args+=(--demo)
        [[ "$view" != thread ]] || args+=(--job "UI 정리")
    fi
    if ! ./target/release/synapse "${args[@]}"; then
        printf '건너뜀: %s\n' "$name"
        continue
    fi
    columns=${size%x*}
    rows=${size#*x}
    long_side=$(( columns * 96 / 10 ))
    (( rows * 20 <= long_side )) || long_side=$(( rows * 20 ))
    square="$shot_tmp/${name}-square.svg"
    sed -E "1s/width=\"[0-9.]+\" height=\"[0-9.]+\" viewBox=\"0 0 [0-9.]+ [0-9.]+\"/width=\"${long_side}\" height=\"${long_side}\" viewBox=\"0 0 ${long_side} ${long_side}\"/" \
        "$svg" > "$square"
    preview="$shot_tmp/$(basename "$square").png"
    trimmed="$shot_tmp/${name}.png"
    if qlmanage -t -s "$(( long_side * 2 ))" -o "$shot_tmp" "$square" >"$shot_tmp/qlmanage.log" 2>&1 \
        && magick "$preview" -fuzz 2% -trim +repage "$trimmed" >"$shot_tmp/magick.log" 2>&1; then
        mv "$trimmed" "$out/${name}.png"
        printf '%s\n' "$out/${name}.png"
    else
        keep_tmp=1
        printf 'PNG 변환 실패, SVG만 생성: %s\n' "$svg"
    fi
done
