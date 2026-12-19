#!/bin/bash -eu

# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

# Builds the fuzz targets of daemon/fuzz (sanitizer and flags set by ClusterFuzzLite) and their
# seed corpora (daemon/fuzz/seeds/<target>/).
cd "$SRC/bascule/daemon"
cargo fuzz build --release --debug-assertions
built=fuzz/target/x86_64-unknown-linux-gnu/release
# Seed boot image kept as base64 text: no binary file in the repository
mkdir -p fuzz/seeds/boot_image
base64 -d fuzz/seeds/boot_image.b64 > fuzz/seeds/boot_image/uki.efi
for src in fuzz/fuzz_targets/*.rs; do
    name=$(basename "$src" .rs)
    cp "$built/$name" "$OUT/"
    (cd "fuzz/seeds/$name" && zip -q -r "$OUT/${name}_seed_corpus.zip" .)
done
