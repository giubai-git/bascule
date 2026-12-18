#!/bin/bash -eu
# Builds the fuzz targets of daemon/fuzz (sanitizer and flags set by ClusterFuzzLite) and their
# seed corpora (daemon/fuzz/seeds/<target>/).
cd "$SRC/reprise/daemon"
cargo fuzz build --release --debug-assertions
built=fuzz/target/x86_64-unknown-linux-gnu/release
for src in fuzz/fuzz_targets/*.rs; do
    name=$(basename "$src" .rs)
    cp "$built/$name" "$OUT/"
    (cd "fuzz/seeds/$name" && zip -q -r "$OUT/${name}_seed_corpus.zip" .)
done
