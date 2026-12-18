# Build image of the fuzz targets (ClusterFuzzLite, workflow Fuzzing): Rust nightly and cargo fuzz.
# The whole repository is copied: the daemon includes files of data/.
FROM gcr.io/oss-fuzz-base/base-builder-rust:v1
COPY . $SRC/reprise
WORKDIR $SRC/reprise
COPY .clusterfuzzlite/build.sh $SRC/
