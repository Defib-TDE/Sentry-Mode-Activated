import { SwitchRow } from "@/components/settings/areas/footage/controls"
import { SettingRow } from "@/components/settings/rows/SettingsRows"
import { rowInputClass } from "@/components/settings/rows/rowInputClass"
import { useSetting } from "@/lib/settings/configDraft"

function TimeRow({ settingKey, label }: { settingKey: string; label: string }) {
  const setting = useSetting(settingKey)
  return (
    <SettingRow settingKey={settingKey} label={label} hint="Local time, 24-hour.">
      <input aria-label={label} type="time" value={setting.value} disabled={!setting.ready}
        onChange={(event) => setting.set(event.target.value)}
        className={rowInputClass({ width: "full" })} />
    </SettingRow>
  )
}

/** Each automation is off until it is turned on. None of them lock or unlock the car. */
export function AutomationRows() {
  return (
    <>
      <SwitchRow settingKey="AUTO_SENTRY_SCHEDULE" label="Auto Sentry by schedule" hint="Off until you turn it on. A manual Sentry change is left alone for 30 minutes." fallback="false" />
      <TimeRow settingKey="AUTO_SENTRY_ON_AT" label="Turn Sentry on at" />
      <TimeRow settingKey="AUTO_SENTRY_OFF_AT" label="Turn Sentry off at" />
      <SwitchRow settingKey="AUTO_SENTRY_GEOFENCE" label="Auto Sentry when away from home" hint="Uses the home location already saved. Travel Mode keeps Sentry from being turned off. No lock or unlock." fallback="false" />
      <SwitchRow settingKey="BLE_KEEP_AWAKE_SMART" label="Smarter keep-awake" hint="Skips the nudge when Sentry or charging already holds the car, and waits longer between nudges." fallback="false" />
      <SwitchRow settingKey="SENTRY_EVENT_CONTEXT" label="Lock and door on Sentry events" hint="Adds whether the car was locked and whether a door was open. Does not lock the car." fallback="false" />
      <SwitchRow settingKey="BLE_TRIP_LOG_GAP_FILL" label="Fill short gaps in the trip and charging log" hint="Off until you turn it on. Fills a hole of up to nine minutes when the car was charging or the odometer moved. Does not invent a place name." fallback="false" />
      <SwitchRow settingKey="SCHEDULED_CABIN_WARM" label="Warm the cabin on a schedule" hint="Off until you turn it on. At home, while parked, turns climate on at the time below and off afterward. Does not start, lock, or unlock the car." fallback="false" />
      <TimeRow settingKey="CABIN_WARM_AT" label="Warm the cabin at" />
    </>
  )
}
