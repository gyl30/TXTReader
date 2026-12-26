#!/bin/sh
# Refresh the 32x32 RGBA app icons after changing the original Qt resources.
set -eu
cd "$(dirname "$0")"
source_dir=../../../../../src/ui/themes/icons
render() {
    sed -e "s/@accent/$2/g" -e "s/@on_accent/$3/g" "$source_dir/$1/app.svg" |
        rsvg-convert -w 32 -h 32 | convert png:- -depth 8 rgba:"$4.rgba"
    test "$(wc -c < "$4.rgba")" -eq 4096
}
render flat '#7A5230' '#FFFFFF' light
render flat '#D9A86C' '#1E1E1E' dark
render xp '' '' xp
render macos '' '' macos
