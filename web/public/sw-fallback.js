// Shared by the service worker and the unit test.
async function navigationResponse(request, deps) {
  const fetcher = deps.fetch
  const wait = deps.wait
  const online = deps.online
  const offlinePage = deps.offlinePage
  try {
    return await fetcher(request)
  } catch {
    await wait(700)
    try {
      return await fetcher(request, { cache: "no-store" })
    } catch {
      let probeFailed = false
      if (online()) {
        try {
          await fetcher("/api/health", { cache: "no-store" })
        } catch {
          probeFailed = true
        }
      }
      if (!online() || probeFailed) return offlinePage()
      throw new Error("navigation failed")
    }
  }
}

if (typeof module !== "undefined") module.exports = { navigationResponse }
