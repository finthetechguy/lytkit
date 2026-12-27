#!/bin/sh
# Fills each fuzz target's corpus folder with the synthetic fixtures, making them first if needed.
set -eu
cd "$(dirname "$0")"
src=../tests/fixtures/synthetic
[ -f "$src/archive.szs" ] || (cd .. && cargo xtask fixtures)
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
seed clyt layout.bclyt layout_2.bflyt layout_5.bflyt
seed clan animation.bclan animation.bflan
seed clim texture_00.bclim texture_05.bclim texture_09.bclim texture_10.bclim texture_12.bclim texture_09_4.bflim
seed cfnt font.bcfnt font.bffnt
seed stage archive.arc
seed yaz0 data.yaz0
seed sarc archive.sarc archive.szs
seed gx2 texture_01_2.bflim texture_03_4.bflim texture_05_4.bflim texture_09_2.bflim texture_09_4.bflim \
    texture_12_4.bflim texture_14_4.bflim texture_15_2.bflim texture_16_4.bflim texture_17_4.bflim font.bffnt
