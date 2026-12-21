/** Read JSON only from a successful response. A 401 asks the app to show sign-in. */
export async function fetchJson<T>(input: RequestInfo | URL, init?: RequestInit): Promise<T> {
  const response = await fetch(input, init)
  if (response.status === 401) {
    window.dispatchEvent(new window.Event("sentryusb-unauthorized"))
    throw new Error("Authentication required")
  }
  if (!response.ok) throw new Error(`Request failed: ${response.status}`)
  return response.json() as Promise<T>
}

export function clipGroups(data: unknown): { name: string; clips: unknown[]; hasMore?: boolean }[] {
  if (!Array.isArray(data)) return []
  return data.flatMap((group) => {
    if (!group || typeof group !== "object") return []
    const record = group as { name?: unknown; clips?: unknown; hasMore?: boolean }
    if (typeof record.name !== "string") return []
    return [{ name: record.name, clips: Array.isArray(record.clips) ? record.clips : [], hasMore: record.hasMore }]
  })
}
