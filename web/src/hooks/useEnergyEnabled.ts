import { useEffect, useState } from "react"

/** Whether Settings has turned the Energy page on. Polls a tiny meta response. */
export function useEnergyEnabled(): boolean {
  const [on, setOn] = useState(false)
  useEffect(() => {
    let stop = false
    const load = () => {
      fetch("/api/energy?meta=1", { cache: "no-store" })
        .then((res) => (res.ok ? res.json() : null))
        .then((body) => { if (!stop && body) setOn(body.enabled === true) })
        .catch(() => {})
    }
    load()
    const id = window.setInterval(load, 20_000)
    window.addEventListener("focus", load)
    return () => {
      stop = true
      window.clearInterval(id)
      window.removeEventListener("focus", load)
    }
  }, [])
  return on
}
