import { DeviceModals } from "@/components/settings/areas/system/DeviceModals"
import { BackupRestore } from "@/components/settings/areas/system/BackupRestore"
import { ClockBattery } from "@/components/settings/areas/system/ClockBattery"
import { ConfigEditorButton } from "@/components/settings/areas/system/ConfigEditorButton"
import { LinkButton } from "@/components/settings/areas/system/parts"
import { RowInput } from "@/components/settings/rows/RowControls"
import { PiFacts } from "@/components/settings/areas/system/PiFacts"
import { TemperatureInput } from "@/components/settings/areas/system/TemperatureInput"
import { useDeviceTools, type DeviceTools } from "@/components/settings/areas/system/useDeviceTools"
import {
  AdvancedGroup, AreaActions, Callout, RowButton, RowError, RowSwitch, SettingRow, SettingsGroup,
} from "@/components/settings/rows/SettingsRows"
import { useSetting, useTypedSetting } from "@/lib/settings/configDraft"
import { useUnits } from "@/lib/units"
import { useSettingsShell } from "../shellContext"

export function ViewerHttp2Row() {
  const setting = useSetting("VIEWER_HTTP2")
  const off = ["false", "no", "0", "off"].includes(setting.value.toLowerCase())
  return (
    <SettingRow settingKey="VIEWER_HTTP2" label="Secure multi-camera viewer"
      hint="On unless you turn it off. When no HTTP/2 proxy is installed, the six cameras share one connection on port 8444. Ports 80, 443, 8080, and 8443 are left to the services that already use them. If 8444 is busy, playback stays on the current connection.">
      <RowSwitch label="Secure multi-camera viewer" checked={!off} disabled={!setting.ready}
        onChange={(next) => setting.set(next ? "true" : "false")} />
    </SettingRow>
  )
}

function FlagRow({ settingKey, label, hint }: { settingKey: string; label: string; hint?: string }) {
  const setting = useSetting(settingKey)
  const on = ["true", "yes", "1", "on"].includes((setting.value || "").toLowerCase())
  return (
    <SettingRow settingKey={settingKey} label={label} hint={hint}>
      <RowSwitch label={label} checked={on} disabled={!setting.ready} onChange={(next) => setting.set(next ? "true" : "false")} />
    </SettingRow>
  )
}

/** NTP's private /tmp hides resolv.conf on the read-only root. Unset means automatic. */
function TimesyncdRow() {
  const setting = useSetting("TIMESYNCD_PRIVATETMP")
  const off = ["false", "no", "0", "off"].includes((setting.value || "").toLowerCase())
  return (
    <SettingRow settingKey="TIMESYNCD_PRIVATETMP" label="NTP on the read-only root"
      hint="On by itself when /etc/resolv.conf points into /tmp. Turn off to leave timesyncd unchanged.">
      <RowSwitch label="NTP on the read-only root" checked={!off} disabled={!setting.ready}
        onChange={(next) => setting.set(next ? "true" : "false")} />
    </SettingRow>
  )
}

function PiExtras() {
  return (
    <SettingsGroup title="Car data & Pi extras">
      <Callout tone="amber">
        These stay off until you turn them on, except the NTP fix which follows the read-only root layout.
        The Energy and Health pages use this Pi's login. Health is always in the sidebar.
      </Callout>
      <FlagRow settingKey="ENERGY_PAGE_ENABLED" label="Energy page"
        hint="kWh per drive, Wh/mi, and Sentry drain, from rated range. Adds an Energy item to the sidebar." />
      <FlagRow settingKey="USB_WATCHDOG_ENABLED" label="USB watchdog"
        hint="Re-present the drive when the car should be recording and has not touched it for 5 minutes." />
      <FlagRow settingKey="CLEAN_SHUTDOWN_ENABLED" label="Clean shutdown"
        hint="Release the gadget, unmount, and detach loops at shutdown, then say next boot whether that finished." />
      <FlagRow settingKey="SAVETIME_ENABLED" label="Save the clock"
        hint="Remember the time on disk for a Pi with no RTC battery. The clock only ever moves forward." />
      <FlagRow settingKey="ARCHIVE_LOW_PRIORITY" label="Low priority archiving"
        hint="Nice 19 and idle IO, so copying footage yields to the car's writes. Applies on the next archive start." />
      <TimesyncdRow />
      <FlagRow settingKey="USB_MAX_CURRENT_ENABLE" label="Pi 5 full USB current"
        hint="usb_max_current_enable=1. Takes effect after a reboot. Helps when a hub or SSD browns out the Pi." />
      <TextSetting settingKey="USB_STORAGE_QUIRK" label="USB storage quirk" placeholder="152d:0580:u"
        hint="Optional. Added to usb-storage.quirks on the next reboot. 152d:0580:u is the JMicron bridge that should use usb-storage instead of UAS. Blank removes only a quirk this setting added." />
    </SettingsGroup>
  )
}

function RestartButton({ tools }: { tools: DeviceTools }) {
  return (
    <RowButton kind="danger" disabled={tools.restarting} onClick={() => { void tools.restart() }}>{tools.restartLabel}</RowButton>
  )
}

/** A staged text setting with a plain box. */
function TextSetting({ settingKey, label, placeholder, small, suffix, hint }: {
  settingKey: string
  label: string
  placeholder?: string
  small?: boolean
  suffix?: string
  hint?: string
}) {
  const setting = useTypedSetting(settingKey)
  return (
    <SettingRow settingKey={settingKey} label={label} hint={hint}>
      <RowInput aria-label={label} small={small} suffix={suffix} placeholder={placeholder} value={setting.value}
        disabled={!setting.ready} {...setting.inputProps} />
    </SettingRow>
  )
}

export default function SystemArea() {
  const { status, refreshStatus, version, hostname, runSetup, setupBusy } = useSettingsShell()
  const tools = useDeviceTools(status, refreshStatus)
  const { systemTempF } = useUnits()
  const postArchive = useSetting("TEMPERATURE_POSTARCHIVE")
  const systemUnit = useSetting("SYSTEM_TEMPERATURE_UNIT")
  const tempUnit = useSetting("TEMPERATURE_UNIT")
  // The wizard's rule: the thresholds are typed in the Pi-temperature unit.
  const fahrenheit = (systemUnit.value || tempUnit.value) === "F"
  const isPi5 = !!status?.sbc_model?.includes("Raspberry Pi 5")
  const postArchiveOn = (postArchive.value || "true") === "true"

  return (
    <>
      <AreaActions>
        <RowButton onClick={tools.openHealth}>Health check</RowButton>
        <RestartButton tools={tools} />
      </AreaActions>

      <SettingsGroup title="This Pi">
        <SettingRow id="this-pi">
          <PiFacts status={status} hostname={hostname} version={version} systemTempF={systemTempF} />
        </SettingRow>
        <SettingRow id="pi-tools" below={tools.error && <RowError>{tools.error}</RowError>}>
          <div className="flex flex-wrap gap-2">
            {/* Health check and Restart Pi are at the top of the page. */}
            <RowButton onClick={tools.openSpeed}>Speed test</RowButton>
            <RowButton disabled={tools.toggling} onClick={() => { void tools.toggleUsb() }}>{tools.usbLabel}</RowButton>
          </div>
        </SettingRow>
      </SettingsGroup>

      <SettingsGroup title="Viewer">
        <ViewerHttp2Row />
      </SettingsGroup>

      <PiExtras />

      {isPi5 && <ClockBattery />}

      <BackupRestore version={version} hostname={hostname} onRunSetup={runSetup} setupBusy={setupBusy} />

      <SettingsGroup title="About">
        <SettingRow id="about">
          <div className="flex flex-wrap gap-2">
            <LinkButton href="https://github.com/Sentry-Six/Sentry-USB-Rusty">GitHub repository ↗</LinkButton>
            <LinkButton href="https://discord.gg/9QZEzVwdnt">Discord community ↗</LinkButton>
            {/* Served from web/public; tools/third-party-notices.py writes it. */}
            <LinkButton href="/THIRD-PARTY-NOTICES.txt">Open-source licenses ↗</LinkButton>
          </div>
        </SettingRow>
      </SettingsGroup>

      <AdvancedGroup>
        <SettingRow settingKey="TEMPERATURE_WARNING" label="Temperature warning">
          <TemperatureInput settingKey="TEMPERATURE_WARNING" label="Temperature warning" fahrenheit={fahrenheit} />
        </SettingRow>
        <SettingRow settingKey="TEMPERATURE_CAUTION" label="Temperature caution">
          <TemperatureInput settingKey="TEMPERATURE_CAUTION" label="Temperature caution" fahrenheit={fahrenheit} />
        </SettingRow>
        <TextSetting settingKey="TEMPERATURE_INTERVAL" label="Temperature log interval" placeholder="60" small suffix="min" />
        <SettingRow settingKey="TEMPERATURE_POSTARCHIVE" label="Log temperature after each archive">
          <RowSwitch label="Log temperature after each archive" checked={postArchiveOn} disabled={!postArchive.ready}
            onChange={(on) => postArchive.set(on ? (postArchive.saved === "" ? "" : "true") : "false")} />
        </SettingRow>
        <TextSetting settingKey="CPU_GOVERNOR" label="CPU governor" placeholder="conservative" />
        <TextSetting settingKey="DIRTY_BACKGROUND_BYTES" label="Dirty background bytes" placeholder="65536" small />
        <SettingRow id="root-size" label="Root size">
          <span className="text-xs font-medium text-slate-300">Locked after first setup</span>
        </SettingRow>
        <SettingRow id="config-editor" label="Configuration file">
          <ConfigEditorButton />
        </SettingRow>
      </AdvancedGroup>

      <DeviceModals tools={tools} />
    </>
  )
}
