#!/bin/bash
# Build the minimal static aarch64 FFmpeg used for drive thumbnails.
# LGPL-only: no --enable-gpl, no --enable-nonfree.
set -euo pipefail
VERSION=7.1.1
SHA256=733984395e0dbbe5c046abda2dc49a5544e7e0e1e2366bba849222ae9e3a03b1
URL="https://ffmpeg.org/releases/ffmpeg-${VERSION}.tar.xz"
WORKDIR=${1:-/tmp/ffmpeg-build}
OUT=${2:-/tmp/ffmpeg-aarch64}
mkdir -p "$WORKDIR"
cd "$WORKDIR"
if [ ! -f "ffmpeg-${VERSION}.tar.xz" ]; then
  curl -fsSL -o "ffmpeg-${VERSION}.tar.xz" "$URL"
fi
echo "$SHA256  ffmpeg-${VERSION}.tar.xz" | sha256sum -c
rm -rf "ffmpeg-${VERSION}"
tar -xf "ffmpeg-${VERSION}.tar.xz"
cd "ffmpeg-${VERSION}"
./configure \
  --enable-cross-compile --arch=aarch64 --target-os=linux \
  --cc=aarch64-linux-gnu-gcc \
  --disable-everything --disable-autodetect --disable-network \
  --disable-doc --disable-debug --disable-shared --enable-static \
  --extra-ldflags=-static \
  --enable-protocol=file --enable-demuxer=mov --enable-decoder=h264 \
  --enable-parser=h264 --enable-filter=scale --enable-encoder=mjpeg \
  --enable-muxer=image2 \
  --disable-ffplay --disable-ffprobe --disable-avdevice \
  --disable-swresample --disable-postproc
make -j"$(nproc)" libavcodec/libavcodec.a || true
# h264 SEI references film-grain cleanup that this minimal config does not
# otherwise compile. The object is LGPL and adds no decoder.
aarch64-linux-gnu-gcc -c -I. -O2 -o libavcodec/aom_film_grain.o libavcodec/aom_film_grain.c
aarch64-linux-gnu-ar r libavcodec/libavcodec.a libavcodec/aom_film_grain.o
make ffmpeg
aarch64-linux-gnu-strip -o "$OUT" ffmpeg_g
echo "wrote $OUT"
