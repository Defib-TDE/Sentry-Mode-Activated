import { ArchiveDestination } from "@/components/settings/areas/footage/ArchiveDestination"
import { ArchiveNowButton } from "@/components/settings/areas/footage/ArchiveNowButton"
import { CarDrives } from "@/components/settings/areas/footage/CarDrives"
import { InputRow, SwitchRow } from "@/components/settings/areas/footage/controls"
import { StorageSummary } from "@/components/settings/areas/footage/StorageSummary"
import { useArchiveTest } from "@/components/settings/areas/footage/useArchiveTest"
import { AdvancedGroup, AreaActions, SettingsBlock, SettingsGroup } from "@/components/settings/rows/SettingsRows"
import { StorageRepairCard } from "@/components/settings/sections/StorageRepairCard"
import { ARCHIVE_CLIPS } from "@/lib/archiveClips"
import { useSetting } from "@/lib/settings/configDraft"
import { useSettingsShell } from "../shellContext"

const looselyOn = (value: string) => ["true", "yes", "1", "on"].includes(value.trim().toLowerCase())

function BufferChoice({ on }: { on: boolean }) {
  const driving = useSetting("ARCHIVE_RECENTCLIPS_DRIVING_ONLY")
  const drivingOn = driving.value === "true"
  return (
    <div className="px-4 pb-3">
      <p className="mb-2 text-xs text-slate-400">{ARCHIVE_CLIPS.driving.description}</p>
      <div className="flex gap-2" role="group" aria-label="Dashcam buffer footage">
        <button type="button" disabled={!on || !driving.ready} aria-pressed={on && !drivingOn} className="min-h-11 flex-1 rounded-full text-sm font-medium text-slate-100 disabled:opacity-40" style={{ background: on && !drivingOn ? "var(--color-accent)" : "rgba(255,255,255,0.08)" }} onClick={() => driving.set("false")}>{ARCHIVE_CLIPS.driving.all}</button>
        <button type="button" disabled={!on || !driving.ready} aria-pressed={on && drivingOn} className="min-h-11 flex-1 rounded-full text-sm font-medium text-slate-100 disabled:opacity-40" style={{ background: on && drivingOn ? "var(--color-accent)" : "rgba(255,255,255,0.08)" }} onClick={() => driving.set("true")}>{ARCHIVE_CLIPS.driving.label}</button>
      </div>
      {!on && <p className="mt-2 text-xs text-slate-500">Turn on the dashcam buffer to choose this.</p>}
    </div>
  )
}

export default function FootageArea() {
  const { status, runSetup } = useSettingsShell()
  const archive = useArchiveTest()
  const recent = useSetting("ARCHIVE_RECENTCLIPS")
  const map = useSetting("DRIVE_MAP_ENABLED")
  const system = useSetting("ARCHIVE_SYSTEM").value || "none"

  return (
    <>
      <AreaActions><ArchiveNowButton /></AreaActions>

      <SettingsGroup title="What gets saved">
        {/* Unset means off: the archive loop copies the buffer only when the file says true. */}
        <SwitchRow settingKey="ARCHIVE_RECENTCLIPS" label={ARCHIVE_CLIPS.recent.label} hint={ARCHIVE_CLIPS.recent.description} fallback="false" />
        <BufferChoice on={(recent.value || "false") === "true"} />
        <SwitchRow settingKey="ARCHIVE_SAVEDCLIPS" label={ARCHIVE_CLIPS.saved.label} hint={ARCHIVE_CLIPS.saved.description} fallback="true" />
        <SwitchRow settingKey="ARCHIVE_SENTRYCLIPS" label={ARCHIVE_CLIPS.sentry.label} hint={ARCHIVE_CLIPS.sentry.description} fallback="true" />
        <SwitchRow settingKey="ARCHIVE_TRACKMODECLIPS" label={ARCHIVE_CLIPS.track.label} hint={ARCHIVE_CLIPS.track.description} fallback="true" />
      </SettingsGroup>

      <SettingsGroup title="Where it goes">
        <ArchiveDestination archive={archive} />
      </SettingsGroup>

      <SettingsGroup title="Drives the car sees">
        <CarDrives />
      </SettingsGroup>

      <SettingsGroup title="Storage">
        <StorageSummary status={status} />
        <SettingsBlock id="repair-storage">
          <div className="settings-flat -mt-px border-t border-white/[0.06]"><StorageRepairCard onRunSetup={runSetup} /></div>
        </SettingsBlock>
      </SettingsGroup>

      <AdvancedGroup>
        <InputRow settingKey="SNAPSHOT_INTERVAL" label="Snapshot interval" placeholder="480" small suffix="s"
          hint="About 2 min shorter than the car's Recent Clips retention" />
        <InputRow settingKey="ARCHIVE_DELAY" label="Archive delay" placeholder="20" small suffix="s" />
        <SwitchRow settingKey="DRIVE_MAP_ENABLED" label="Map drives after archive" fallback="true" />
        {(map.value || "true") === "true" && (
          <SwitchRow settingKey="DRIVE_MAP_WHILE_AWAY" label="Map drives while away" fallback="true" hint="Turn off if the Pi overheats" />
        )}
        {system === "cifs" && (
          <>
            <InputRow settingKey="SHARE_DOMAIN" label="Domain" />
            <InputRow settingKey="CIFS_VERSION" label="SMB version" placeholder="3.0" small />
            <SwitchRow settingKey="CIFS_NOSERVERINO" label="Unraid SMB compatibility" isOn={looselyOn}
              hint="For Unraid shares reporting “Stale file handle”" onToggle={archive.clearResult} />
          </>
        )}
      </AdvancedGroup>
    </>
  )
}
