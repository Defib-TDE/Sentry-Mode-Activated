import { useSearchParams } from "react-router-dom"
import { ViewerHttp2Card } from "@/components/viewer/ViewerHttp2Notice"
import { ViewerHttp2Row } from "@/pages/settings/areas/SystemArea"
import { SettingsGroup } from "@/components/settings/rows/SettingsRows"
import { seedDraft } from "@/lib/settings/configDraft"

seedDraft({})

const detail = "The secure viewer needs a certificate this browser has not trusted yet. Playback stays here. Download the certificate and trust it once, then open the secure viewer. The home-screen app uses that connection only after the certificate is trusted."

/** Local-only gallery for the secure viewer. Not included in a production build. */
export default function PhaseDPreview() {
  const [params] = useSearchParams()
  const screen = params.get("screen") ?? "settings"
  return (
    <div id="phase-d-preview" className="mx-auto w-full max-w-3xl p-4">
      {screen === "settings" && (
        <SettingsGroup title="Viewer">
          <ViewerHttp2Row />
        </SettingsGroup>
      )}
      {screen === "notice" && (
        <ViewerHttp2Card detail={detail} download open="https://sentrymode.local:8444/viewer" />
      )}
    </div>
  )
}
