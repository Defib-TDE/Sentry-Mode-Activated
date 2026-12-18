import type { PiStatus } from "@/lib/api"
import { HealthView } from "./Health"

const status = {
  cpu_temp: "51200",
  num_snapshots: "14",
  snapshot_oldest: "",
  snapshot_newest: "",
  total_space: String(1.9e12),
  free_space: String(260e9),
  uptime: "2d 4h",
  drives_active: "yes",
  udc_state: "configured",
  cam_last_write_secs: 18,
  wifi_ssid: "home",
  wifi_strength: "54/70",
  wifi_ip: "",
  ether_ip: "",
  ether_speed: "",
  fan_speed: "2100 rpm",
  supply_voltage: 4.91,
  wifi_signal_dbm: -58,
  storage_health: { state: "healthy", message: "", cleanup_state: "idle", reserve_bytes: 8e9, free_bytes: 260e9, total_bytes: 1.9e12 },
} as PiStatus

export default function PreviewHealth() {
  return (
    <HealthView
      status={status}
      drives={{ archiving: false, archive_work_running: false, importing: false }}
      storage={{ state: "healthy", device: "/dev/sda1", fstype: "xfs", mounted: true, dmesg_errors: [] }}
      error={null}
      power={{
        ok: true,
        throttled: {
          raw: "0x50000",
          under_voltage_now: false,
          under_voltage_occurred: true,
          throttled_now: false,
          throttled_occurred: true,
          freq_capped_now: false,
          freq_capped_occurred: false,
          soft_temp_now: false,
          soft_temp_occurred: false,
        },
        ext5v_v: 4.91,
        undervoltage_alarm: false,
        usb_max_current_enable: 0,
        ssd: [{ vendor: "152d", product: "0580", speed_mbps: 480, driver: "usb-storage", usb2: true }],
        shutdown: { known: true, clean: false, summary: "previous shutdown: NO late-stage marker (power loss)" },
        watchdog: { reconnects_24h: 1, log_tail: ["2026-12-17 18:02:11 EST reconnect: car quiet 310s while Sentry armed", "2026-12-17 18:05:02 EST car touched the drive again"] },
        stalls: [{ name: "gadget_stall_20261217T180011.log", age_s: 5400, bytes: 12000 }],
        udc: { state: "configured", speed: "high-speed", bound: true },
      }}
    />
  )
}
