# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

# Build image of the fuzz targets (ClusterFuzzLite, workflow Fuzzing): Rust nightly and cargo fuzz.
# The whole repository is copied: the daemon includes files of data/.
# Pinned by digest (read from a first run), updated by Dependabot
FROM gcr.io/oss-fuzz-base/base-builder-rust:v1@sha256:b88dc4e013749c3b0470b3bce850e3b5ad73c196696461c980c067e1b9a2a6d0
COPY . $SRC/bascule
WORKDIR $SRC/bascule
COPY .clusterfuzzlite/build.sh $SRC/
