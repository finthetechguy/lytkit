#!/bin/sh
# Fills each fuzz target's corpus folder with the synthetic fixtures, making them first if needed.
set -eu
cd "$(dirname "$0")"
src=../tests/fixtures/synthetic
[ -f "$src/layout.bclyt" ] || (cd .. && cargo xtask fixtures)
seed() {
    target=$1
    shift
    mkdir -p "corpus/$target"
    for f in "$@"; do
        cp "$src/$f" "corpus/$target/"
    done
}
seed lz11 archive_LZ.bin data_LZ.bin
mkdir -p corpus/lz10
(cd .. && cargo run -q -p lytkit-cli -- compress --lz10 tests/fixtures/synthetic/archive.arc -o fuzz/corpus/lz10/archive_LZ10.bin)
seed darc archive.arc archive_LZ.bin
seed clyt layout.bclyt
seed clan animation.bclan
seed clim texture_00.bclim texture_05.bclim texture_09.bclim texture_10.bclim texture_12.bclim
seed cfnt font.bcfnt
seed stage archive.arc
