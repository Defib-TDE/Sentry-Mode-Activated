import { EnergyView, type EnergyReport } from "./Energy"

const now = Math.floor(Date.now() / 1000)
const day = (offset: number) => {
  const d = new Date()
  d.setDate(d.getDate() - offset)
  return d.toISOString().slice(0, 10)
}

const SAMPLE: EnergyReport = {
  ok: true,
  enabled: true,
  generated_at: now,
  samples: 82805,
  calibration: { kwh_per_rated_mi: 0.2362, source: "calibrated from 3 charge sessions", pack_kwh_est: 74.8 },
  now: { battery_pct: 72, range_mi: 228, energy_kwh_est: 53.9, odometer_mi: 4120 },
  today: { drive_kwh: 6.4, parked_kwh: 0.8, charge_kwh: 0, miles: 22.1, wh_mi: 290 },
  drain: [
    { state: "Sentry / recording", key: "rec", hours: 18.4, kwh: 3.1, avg_w: 168 },
    { state: "Awake, not recording", key: "awake", hours: 6.2, kwh: 0.4, avg_w: 65 },
    { state: "Asleep (Pi unpowered)", key: "off", hours: 40, kwh: 0.2, avg_w: 5 },
  ],
  daily: [0, 1, 2, 3, 4, 5, 6].map((offset, i) => ({
    day: day(6 - offset),
    drive_kwh: [4.2, 7.1, 3.4, 8.8, 5.1, 6.6, 6.4][i],
    miles: [16, 24, 12, 31, 18, 22, 22][i],
    rec_kwh: 0.4 + i * 0.05,
    idle_kwh: 0.15,
    charge_kwh: i === 3 ? 18.2 : 0,
  })),
  drives: [
    { start: now - 3600, end: now - 1800, minutes: 28, miles: 11.4, kwh: 3.2, wh_mi: 281, pct_start: 80, pct_end: 74, ext_f: 41, hvac_pct: 60, from: "Home", to: "Store" },
    { start: now - 9000, end: now - 7200, minutes: 22, miles: 8.1, kwh: 2.6, wh_mi: 321, pct_start: 74, pct_end: 69, ext_f: 39, hvac_pct: 80, from: "Store", to: "Home" },
    { start: now - 86400, end: now - 84000, minutes: 41, miles: 18.6, kwh: 5.1, wh_mi: 274, pct_start: 90, pct_end: 78, ext_f: 52, hvac_pct: 10, from: "Home", to: "Work" },
  ],
  charges: [
    { start: now - 3 * 86400, end: now - 3 * 86400 + 5400, minutes: 90, kwh: 18.2, max_kw: 11, pct_start: 32, pct_end: 80, drange: 77 },
  ],
  parked: [
    { start: now - 20 * 3600, end: now - 6 * 3600, hours: 14, kwh: 1.6, avg_w: 114, rec_h: 9.5 },
  ],
  series: {
    battery: Array.from({ length: 48 }, (_, i) => [now - (48 - i) * 1800, 80 - i * 0.3, 250 - i * 0.8]),
  },
  temp_eff: [
    { from_f: 30, to_f: 40, wh_mi: 310, miles: 42, drives: 4 },
    { from_f: 40, to_f: 50, wh_mi: 280, miles: 88, drives: 7 },
    { from_f: 50, to_f: 60, wh_mi: 264, miles: 36, drives: 3 },
  ],
}

export default function PreviewEnergy() {
  return <EnergyView data={SAMPLE} error={null} />
}
