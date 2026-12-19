# Fork notes

This tree is [Defib-TDE/Sentry-Mode-Activated](https://github.com/Defib-TDE/Sentry-Mode-Activated), a personal fork of [Sentry-Six/Sentry-USB-Rusty](https://github.com/Sentry-Six/Sentry-USB-Rusty). The license is unchanged (PolyForm Noncommercial 1.0.0, including the Required Notice in `LICENSE`). Upstream attribution stays in the README.

The notes below are the assessment of the upstream build this fork started from (v2026.50.7), then what this fork adds and how to run it on the Pi in place of an upstream release.

## How the project is put together

SentryUSB is a Rust workspace (`Cargo.toml`) plus a React/Vite UI in `web/`. The `sentryusb` binary embeds the built UI (`crates/sentryusb/static`, produced by copying `web/dist`) and serves it with Axum. Other crates split the work: `drives` (SQLite `drive-data.db`, clip metadata, the RecentClips filter), `api` (HTTP), `setup` (disk images and first-boot provisioning), `usb_gadget`, BLE (`tesla_ble`, `tesla_telemetry`, `server/ble`), archive shell in `run/`, and Pi image tweaks in `setup/pi/` and `pi-gen-sources/`.

On the device the interesting paths are:

- `/backingfiles/drive-data.db` — telemetry and routes. This is a database file, not a disk image.
- `/backingfiles/cam_disk.bin` — the image the car writes.
- `/mutable` — logs, config preferences, and the archive's checked-clip list.
- `/opt/sentryusb/sentryusb-current` — the running binary. `install-pi.sh` installs it and a systemd unit.

The web UI is a client-side router (`web/src/App.tsx`) behind the same session cookie as `/api/*`. Loopback skips that login so the Pi's own scripts can call the API. A reverse proxy that forwards someone else's browser to 127.0.0.1 would skip it too, which is why the old energy page had to proxy to the LAN address.

## How it builds

From `BUILD.md`, which matches the repo:

1. `cd web && npm ci && npm run build`, then copy `web/dist` to `crates/sentryusb/static`.
2. Native: `cargo build --release -p sentryusb`.
3. The Pi cross target the project documents is `aarch64-unknown-linux-gnu` via `cross` (Pi 4/5 and 64-bit Pi OS). `armv7-unknown-linux-gnueabihf` is the 32-bit image. Release binaries are named `sentryusb-linux-arm64-a53`, `-a72`, and `-a76` (Pi 5 is a76).

`cargo test --workspace` is the Rust suite. `web` uses `npm test` and `npm run lint`. Shell harnesses live in `test/*.test.sh`. CI (`.github/workflows/build.yml`) builds the release artifacts and attaches them to a GitHub release. A separate workflow builds the SD card image with `image/build-image.sh`.

## How it gets onto the Pi, and how updates used to work

`install-pi.sh` downloads a release binary from GitHub, or installs a binary you pass on the command line, then writes the systemd unit. Day-to-day updates are **Settings → Updates**, which calls the GitHub releases API. Before this fork that client was hard-wired to `Sentry-Six/Sentry-USB-Rusty` (the `REPO` config value replaced only the owner, and the repository name stayed `Sentry-USB-Rusty`). An automatic or manual update on a Pi that still had the upstream client, or a config of `REPO=Sentry-Six`, would replace a fork build with the next upstream release.

This fork's updater defaults to `Defib-TDE/Sentry-Mode-Activated`. A saved `REPO=Sentry-Six` or `REPO=Sentry-Six/Sentry-USB-Rusty` is treated as this fork as well, so a leftover upstream setting does not pull upstream. Any other `owner/name` is honored. `install-pi.sh`, `image/build-image.sh`, and `setup/pi/envsetup.sh` use the same default. There is no release on the fork until you publish one, so the first install is a local binary or **Settings → Updates → Install from a file**. After a release exists, Check for updates follows the fork. See "Install this build" below.

## Tests

Coverage is real and uneven, in the way a device project usually is.

- `crates/drives` has extensive unit tests around grouping, telemetry aggregation, and the RecentClips filter (`recent_driving.rs`), including on-disk mp4 fixtures built in the test.
- `crates/api` tests the update installer, auth, and a lot of handler behavior. Many of those tests build a fake Pi layout.
- `web` tests settings metadata, several pages, and setup steps with `node --test`.
- `test/*.test.sh` locks shell behavior (archive settings, install safety). They are not all wired into one `cargo test` invocation.

The new parked-clip behavior, energy math, power-health parsing, boot-file edits, and the update-repo resolver have unit tests next to the code. The pages are exercised by rendering them with sample data (the screenshots on the pull request).

## What this fork adds

Defaults are unchanged unless a setting is turned on. The parked-clip change is a bug fix and is always on. The timesyncd fix turns itself on only when `/etc/resolv.conf` points into `/tmp`, which is the read-only root layout SentryUSB already creates (`setup/pi/fix-readonly-networking.sh`).

| Feature | Setting | Default |
|---|---|---|
| Energy page | `ENERGY_PAGE_ENABLED` | off |
| Health page | none (read-only) | sidebar entry is always there |
| USB watchdog | `USB_WATCHDOG_ENABLED` | off |
| Clean shutdown + trace | `CLEAN_SHUTDOWN_ENABLED` | off |
| Clock persistence | `SAVETIME_ENABLED` | off |
| Low-priority archive | `ARCHIVE_LOW_PRIORITY` | off |
| timesyncd PrivateTmp | `TIMESYNCD_PRIVATETMP` | automatic when resolv.conf is in /tmp; `false` forces off |
| Pi 5 USB current | `USB_MAX_CURRENT_ENABLE` | off, reboot to apply |
| USB storage quirk | `USB_STORAGE_QUIRK` | empty. `152d:0580:u` is the JMicron bridge on the current enclosure. Reboot to apply |

All of those except the quirk and the NTP tri-state are switches under **Settings → System → Car data & Pi extras**. Saving the config reconciles systemd units when `/backingfiles` exists (a dev machine and the test suite do not touch systemd). The same reconcile runs once at startup.

### Energy

`GET /api/energy` reads `drive-data.db` in process (read-only) and returns the same estimate the Python timer used to write to `energy.json`: kWh per rated mile, calibrated from charge sessions of at least 3 kWh and 10 rated miles, accepted only inside 0.18–0.32, otherwise 0.236. Drives split on odometer movement with a gap over 10 minutes. Parked drain is Sentry/recording when the BLE log's `cam_age` is within 120 seconds, awake otherwise, and "asleep" when range samples gap by more than 5 minutes. Results are cached for 60 seconds. The page is behind the normal session. It shows location names only, not coordinates. `?meta=1` is the cheap flag the sidebar uses.

The 5-minute Python generator, its timer, and the Caddy page are not installed.

### Health

`/health` reads `/api/status`, `/api/drives/status`, `/api/storage/health`, and a new `/api/system/power-health`. The new route decodes `vcgencmd get_throttled` (now vs occurred), `EXT5V_V`, the Pi undervoltage alarm, USB mass-storage link speed (480 vs 5000), gadget/UDC state, the shutdown-trace marker, watchdog reconnects, and recent `gadget_stall_*.log` files. A USB 2 SSD or an undervoltage bit is called out at the top of the page. CPU, fan, free space, and Wi-Fi come from the existing status payload.

### Parked RecentClips

With `ARCHIVE_RECENTCLIPS_DRIVING_ONLY=true`, a clip with no in-clip gear used to stay `nodata`. On a car that never writes gear into parked Sentry clips, every such clip is `nodata`, the "this car writes Tesla data" flag never sticks, and the safe rule archives them all. The filter now, only for a gear-less clip, looks at `telemetry_samples` over that minute (filename time, same local-clock conversion as the drive map):

- Odometer span over 0.01 mile, with samples near both ends of the minute: driving, archive it.
- Odometer flat across that window: parked, skip it.
- No odometer, but GPS moves more than about 80 m, or stays inside about 40 m: same idea.
- Anything else, including a telemetry gap: still `nodata`, and still archived when the car has not shown in-clip gear.

Telemetry verdicts are remembered as `driving-telemetry` / `parked-telemetry` so they do not count as "this car embeds gear." Unclassifiable clips keep the old safe behavior.

### Pi extras, and why the defaults are off

- **USB watchdog** re-presents the gadget when BLE says the car should be recording, the UDC is configured, and there has been no car I/O for 5 minutes. It rate-limits itself. That changes what the car sees, so it is opt-in. The script is the one that was at `/usr/local/bin/usb-watchdog`, installed to the same path.
- **Clean shutdown** releases the gadget, unmounts anything on `/backingfiles`, and detaches loops, then writes `/mutable/.shutdown-trace-clean`. The next boot logs whether that marker was there. It never fails the shutdown. Opt-in because it reorders shutdown; turn it on. The Health page reads the log.
- **savetime** stores the UTC epoch on `/mutable` every 5 minutes and restores it before timesyncd if the saved time is ahead. It never moves the clock backward. Opt-in, for a Pi with no RTC battery. The existing RTC battery setting is separate and still default off.
- **Low-priority archive** is the drop-in that was `local-io.conf` (best-effort IO priority 7, nice 19). Opt-in so archive throughput is unchanged until you want the car's writes to win. It applies the next time `sentryusb-archive` starts.
- **timesyncd** gets `PrivateTmp=no` when resolv.conf lives under `/tmp`. That is a bug fix for this image's own DNS layout, not a new behavior on a normal writable root. Set the setting to `false` to force the old private `/tmp`.
- **usb_max_current_enable** and **usb-storage.quirks** edit `/boot/firmware/config.txt` and `cmdline.txt` only when you ask, and only take effect after reboot. The JMicron `152d:0580` value is not the default; it is specific to that enclosure. The quirk remover only deletes a token this setting previously wrote.

## What was not ported

- **Caddy cutover.** When the car is parked, the native listener stops `sentry-h2proxy` without deleting `/etc/caddy-sentry`, then binds HTTPS on 443 with the existing CA. If the bind or the certificate fails, Caddy is started again. `VIEWER_HTTP2=false` also restores Caddy. The nftables table `sentryusb_viewer` redirects port 80 to 8080 only while HTTPS is up; otherwise plain port 80 serves the viewer. The old injected sidebar script only added an Energy link, and Energy is already a sidebar entry.
- **Automations, default off.** `AUTO_SENTRY_SCHEDULE`, `AUTO_SENTRY_GEOFENCE`, `BLE_KEEP_AWAKE_SMART`, and `SENTRY_EVENT_CONTEXT`. None of them lock or unlock the car.
- **The standalone `/mutable/energy` site** and its 5-minute timer. The backend computes the report.
- **Dirty-byte capping inside the watchdog.** It was already disabled (`DIRTY_BYTES=0`) because SentryUSB sets `vm.dirty_ratio`. The shipped script keeps that default.

## Install this build on the Pi

The Pi is on upstream v2026.50.7 today. Replace the binary; do not point Updates at Sentry-Six.

1. On a machine with Rust 1.89+ and Node 22, from this branch:

   ```bash
   cd web && npm ci && npm run build && cd ..
   rm -rf crates/sentryusb/static && cp -r web/dist crates/sentryusb/static
   cross build --release --target aarch64-unknown-linux-gnu -p sentryusb
   ```

   Pi 5 uses the a76 build in upstream's release names. A native `cargo build --release -p sentryusb` on the Pi itself is the same binary without `cross`.

2. Copy `target/aarch64-unknown-linux-gnu/release/sentryusb` and this repo's `install-pi.sh` to the Pi. From the repo directory on the Pi (so the installer can see `setup/pi` locally instead of downloading it):

   ```bash
   sudo bash install-pi.sh /path/to/sentryusb
   ```

   `REPO` defaults to `Defib-TDE/Sentry-Mode-Activated`. Do not export `REPO=Sentry-Six/Sentry-USB-Rusty`.

3. Open the web UI. Under **Settings → Updates → Update source**, leave the field blank (or set `Defib-TDE/Sentry-Mode-Activated`). Turn off **Install stable updates automatically** until the fork has a GitHub release you intend to install. Until then, ship a new build with **Install from a file** or another `install-pi.sh` run.

4. Turn on the extras you want under **Settings → System**. Energy adds the sidebar item after a refresh. USB max current and a storage quirk need a reboot. Clean shutdown, savetime, and the watchdog start when the setting is saved.

5. When you want unattended updates, publish a GitHub release on `Defib-TDE/Sentry-Mode-Activated` with the same asset names `install-pi.sh` already expects (`sentryusb-linux-arm64-a76` and the telemetry/BLE binaries). The workflow in `.github/workflows/build.yml` is the upstream one; it will only publish to this fork if the workflow runs here.
