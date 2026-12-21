function requestUrl(input: RequestInfo | URL): string {
  if (typeof input === "string") return input
  if (input instanceof URL) return input.href
  return input.url
}

function sameOriginApi(url: string): URL | null {
  try {
    const parsed = new URL(url, window.location.href)
    if (parsed.origin !== window.location.origin) return null
    if (!parsed.pathname.startsWith("/api/")) return null
    return parsed
  } catch {
    return null
  }
}

/** Any same-origin API 401, except the sign-in calls, sends the app to login. */
export function installUnauthorizedFetch() {
  const nativeFetch = globalThis.fetch.bind(globalThis)
  const wrapped: typeof fetch = async (input, init) => {
    const response = await nativeFetch(input, init)
    const parsed = sameOriginApi(requestUrl(input))
    if (response.status === 401 && parsed && parsed.pathname !== "/api/auth/login" && parsed.pathname !== "/api/auth/check") {
      window.dispatchEvent(new window.Event("sentryusb-unauthorized"))
    }
    return response
  }
  globalThis.fetch = wrapped
  window.fetch = wrapped
}
