# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

# Build image of the fuzz targets (ClusterFuzzLite, workflow Fuzzing): Rust nightly and cargo fuzz.
# The whole repository is copied: the daemon includes files of data/.
# Pinned by digest (read from a first run), updated by Dependabot
FROM gcr.io/oss-fuzz-base/base-builder-rust:v1@sha256:b8b9f2da8f7e1a987ab1360e952c0a15caf63e028aa5603a6c335acce298a406
COPY . $SRC/bascule
WORKDIR $SRC/bascule
COPY .clusterfuzzlite/build.sh $SRC/
