//! Keep systemd's `mnt-cam.mount` from failing when `/mnt/cam` is already
//! gone or briefly busy.
//!
//! fstab mounts the footage image with type `sentryusb`, so `umount` calls
//! `umount.sentryusb`. That helper retries and treats "not mounted" as
//! success. It never unmounts a path under `/backingfiles` or a `*.bin`
//! image.

pub const HELPER: &str = r#"#!/bin/bash
# Unmount a sentryusb fstab mount. Already-unmounted is success, so
# mnt-cam.mount does not fail with exit 32 on the next boot.
set -u
target=""
lazy=0
for arg in "$@"; do
  case "$arg" in
    -*l*) lazy=1 ;;
    -*) ;;
    *) target="$arg" ;;
  esac
done
[ -n "$target" ] || exit 0
case "$target" in
  *.bin|*/backingfiles/*|*/snapshots/*) exit 0 ;;
esac
if ! findmnt -n --mountpoint "$target" >/dev/null 2>&1; then
  exit 0
fi
sync
if /bin/umount -i "$target" >/dev/null 2>&1; then
  exit 0
fi
sleep 0.4
if /bin/umount -i "$target" >/dev/null 2>&1; then
  exit 0
fi
/bin/umount -i -l "$target" >/dev/null 2>&1 || true
if findmnt -n --mountpoint "$target" >/dev/null 2>&1; then
  exit 1
fi
exit 0
"#;

pub const DROPIN: &str = "\
# Shutdown must not unmount this unit on its own. A second umount, after\n\
# the footage directory is already gone, is what logs exit status 32.\n\
# The archive loop stops the unit while the mount still exists.\n\
[Unit]\n\
DefaultDependencies=no\n\
After=backingfiles.mount\n\
\n\
[Mount]\n\
LazyUnmount=yes\n\
TimeoutSec=15\n";

/// A path the helper may unmount. Footage images and snapshots are refused.
pub fn unmount_allowed(target: &str) -> bool {
    let target = target.trim();
    if target.is_empty() || target.ends_with(".bin") {
        return false;
    }
    if target.contains("/backingfiles/") || target.contains("/snapshots/") {
        return false;
    }
    !target.contains('\n') && !target.contains('\0')
}

/// Install the helper and the mnt-cam drop-in when this process can write
/// the root. Missing directories and a read-only root are left alone.
pub fn install() {
    if !unmount_allowed("/mnt/cam") || !is_root() {
        return;
    }
    let _rw = sentryusb_config::rootfs::WritableRoot::acquire();
    let helper = std::path::Path::new("/sbin/umount.sentryusb");
    let dropin_dir = std::path::Path::new("/etc/systemd/system/mnt-cam.mount.d");
    let dropin = dropin_dir.join("unmount.conf");
    let helper_changed = write_if_different(helper, HELPER.as_bytes());
    if helper_changed {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(helper, std::fs::Permissions::from_mode(0o755));
        }
    }
    let _ = std::fs::create_dir_all(dropin_dir);
    let dropin_changed = write_if_different(&dropin, DROPIN.as_bytes());
    if helper_changed || dropin_changed {
        let _ = std::process::Command::new("systemctl").args(["daemon-reload"]).status();
        tracing::info!("mnt-cam unmount helper installed");
    }
}

fn is_root() -> bool {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|text| {
            text.lines()
                .find_map(|line| line.strip_prefix("Uid:"))
                .and_then(|rest| rest.split_whitespace().next())
                .and_then(|id| id.parse::<u32>().ok())
        })
        == Some(0)
}

fn write_if_different(path: &std::path::Path, bytes: &[u8]) -> bool {
    if std::fs::read(path).ok().as_deref() == Some(bytes) {
        return false;
    }
    std::fs::write(path, bytes).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_helper_unmounts_the_mountpoint_and_refuses_images() {
        assert!(unmount_allowed("/mnt/cam"));
        assert!(!unmount_allowed("/backingfiles/cam_disk.bin"));
        assert!(!unmount_allowed("/backingfiles/snapshots/snap-000001/snap.bin"));
        assert!(!unmount_allowed(""));
        assert!(HELPER.contains("/bin/umount -i "));
        assert!(HELPER.contains("findmnt"));
        assert!(DROPIN.contains("LazyUnmount=yes"));
        assert!(DROPIN.contains("DefaultDependencies=no"));
    }
}
