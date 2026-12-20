# Third-party software

## FFmpeg

Drive thumbnails use a minimal FFmpeg build. FFmpeg is licensed under the
GNU Lesser General Public License, version 2.1 or later. This build is
LGPL-only: it is configured without `--enable-gpl` and without
`--enable-nonfree`.

The corresponding source is the upstream release tarball:

https://ffmpeg.org/releases/ffmpeg-7.1.1.tar.xz

SHA-256: `733984395e0dbbe5c046abda2dc49a5544e7e0e1e2366bba849222ae9e3a03b1`

The license text is in `setup/pi/COPYING.LGPLv2.1`. The configure flags are
recorded in `tools/build-ffmpeg.sh`.
