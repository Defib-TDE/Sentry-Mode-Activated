import { rowInputClass } from "@/components/settings/rows/rowInputClass"
import { useEffect, useState } from "react"
import { DataWeSendInfo, DeviceCountingInfo } from "@/components/settings/areas/security/privacyInfo"
import { SignInAudit } from "@/components/settings/areas/security/SignInAudit"
import { RowButton, RowError, RowSwitch, SettingRow, SettingsGroup } from "@/components/settings/rows/SettingsRows"
import { SecretInput } from "@/components/setup/SecretInput"
import { InfoButton } from "@/components/ui/InfoButton"
import { Modal } from "@/components/ui/Modal"
import { usePref, useSetting } from "@/lib/settings/configDraft"
import { securityError } from "@/lib/setup/validation"

const LINK = "inline-flex items-center rounded-lg border border-white/10 bg-white/5 px-3 py-1.5 text-xs font-medium text-slate-300 transition-colors hover:bg-white/10"

export default function SecurityArea() {
  return (
    <>
      <WebLoginGroup />
      <SignInAudit />
      <RememberedDevices />
      <PrivacyGroup />
    </>
  )
}

function WebLoginGroup() {
  const username = useSetting("WEB_USERNAME")
  const password = useSetting("WEB_PASSWORD")
  const error = securityError({ WEB_USERNAME: username.value, WEB_PASSWORD: password.value })
  const userMissing = !!error && !username.value.trim()
  const passwordMissing = !!error && !password.value.trim()
  return (
    <SettingsGroup title="Web login">
      <SettingRow settingKey="WEB_USERNAME" label="Username" hint="Leave empty to disable web auth">
        <input type="text" aria-label="Username" value={username.value} placeholder="pi" autoComplete="off" disabled={!username.ready}
          onChange={(event) => username.set(event.target.value)} className={rowInputClass({ bad: userMissing })} />
      </SettingRow>
      <SettingRow settingKey="WEB_PASSWORD" label="Password" below={error && <RowError>{error}</RowError>}>
        <SecretInput label="Password" value={password.value} placeholder="password" readOnly={!password.ready}
          onChange={(next) => password.set(next)} className={rowInputClass({ bad: passwordMissing, className: "pr-8" })} />
      </SettingRow>
    </SettingsGroup>
  )
}

interface RememberedDevice {
  id: string
  label: string
  created: number
  last_seen: number
}

function RememberedDevices() {
  const [devices, setDevices] = useState<RememberedDevice[]>([])
  const [currentId, setCurrentId] = useState<string | null>(null)
  const [note, setNote] = useState("")

  async function load() {
    try {
      const response = await fetch("/api/auth/devices")
      if (!response.ok) return
      const body = await response.json() as { devices?: RememberedDevice[]; current_id?: string | null }
      setDevices(body.devices ?? [])
      setCurrentId(body.current_id ?? null)
    } catch {
      /* The list appears after the next visit if this read fails. */
    }
  }

  useEffect(() => {
    let stop = false
    fetch("/api/auth/devices")
      .then(async (response) => {
        if (!response.ok || stop) return
        const body = await response.json() as { devices?: RememberedDevice[]; current_id?: string | null }
        if (stop) return
        setDevices(body.devices ?? [])
        setCurrentId(body.current_id ?? null)
      })
      .catch(() => {})
    return () => { stop = true }
  }, [])

  async function revoke(id: string) {
    setNote("")
    const response = await fetch(`/api/auth/devices/${id}`, { method: "DELETE" })
    if (!response.ok) {
      setNote("Could not revoke that device.")
      return
    }
    if (id === currentId) {
      window.location.assign("/")
      return
    }
    await load()
  }

  async function signOutEverywhere() {
    setNote("")
    const response = await fetch("/api/auth/logout-all", { method: "POST" })
    if (!response.ok) {
      setNote("Could not sign out the other devices.")
      return
    }
    window.location.assign("/")
  }

  return (
    <SettingsGroup title="Remembered devices">
      <SettingRow id="remembered-devices" label="This browser and others" hint="Remember this device on the sign-in page keeps a browser signed in for about 90 days. It is stored only in that browser, and only over HTTPS. A lockout from too many wrong passwords clears when Sentry USB restarts from SSH. That restart does not change the password.">
        <div className="flex w-full flex-col gap-2">
          {devices.length === 0 && <p className="text-xs text-slate-500">No devices are remembered yet.</p>}
          {devices.map((device) => (
            <div key={device.id} className="flex items-center justify-between gap-3 text-sm text-slate-200">
              <span className="min-w-0 truncate">
                {device.label || "This browser"}
                {device.id === currentId ? " · this device" : ""}
                <span className="block text-xs text-slate-500">Last used {new Date(device.last_seen * 1000).toLocaleString()}</span>
              </span>
              <button type="button" className={LINK} onClick={() => void revoke(device.id)}>Revoke</button>
            </div>
          ))}
          <div>
            <button type="button" className={LINK} onClick={() => void signOutEverywhere()}>Sign out everywhere</button>
          </div>
          {note && <p className="text-xs text-red-400">{note}</p>}
        </div>
      </SettingRow>
    </SettingsGroup>
  )
}

function PrivacyGroup() {
  const counting = usePref("analytics_opt_in")
  const [listOpen, setListOpen] = useState(false)
  return (
    <SettingsGroup title="Privacy">
      <SettingRow id="analytics_opt_in" label="Device counting">
        <InfoButton title="Device counting"><DeviceCountingInfo /></InfoButton>
        <RowSwitch label="Device counting" checked={counting.value === true} disabled={!counting.ready}
          onChange={(on) => void counting.set(on)} />
      </SettingRow>
      <SettingRow id="data-we-send" label="Data we send">
        <RowButton aria-haspopup="dialog" onClick={() => setListOpen(true)}>See the list</RowButton>
        {listOpen && (
          <Modal title="Data we send, and when" onClose={() => setListOpen(false)}>
            <div className="space-y-3 text-sm leading-relaxed text-slate-300"><DataWeSendInfo /></div>
          </Modal>
        )}
      </SettingRow>
      <SettingRow id="legal">
        <div className="flex flex-wrap justify-end gap-2">
          <a href="https://sentry-six.com/terms" target="_blank" rel="noopener noreferrer" className={LINK}>Terms of Service</a>
          <a href="https://sentry-six.com/privacy" target="_blank" rel="noopener noreferrer" className={LINK}>Privacy Policy</a>
        </div>
      </SettingRow>
    </SettingsGroup>
  )
}
