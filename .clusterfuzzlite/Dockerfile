# Build image of the fuzz targets (ClusterFuzzLite, workflow Fuzzing): Rust nightly and cargo fuzz.
# The whole repository is copied: the daemon includes files of data/.
# Pinned by digest (read from a first run), updated by Dependabot
FROM gcr.io/oss-fuzz-base/base-builder-rust:v1@sha256:6dcc9747714999670c3e4d03fdbd598f39161f6a3dc7424d694e1ea8c097d8f2
COPY . $SRC/reprise
WORKDIR $SRC/reprise
COPY .clusterfuzzlite/build.sh $SRC/
