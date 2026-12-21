const SHELL = "sentryusb-shell-2026.50.37f"
const APP = ["/", "/offline.html", "/manifest.webmanifest"]
importScripts("/sw-fallback.js")

self.addEventListener("install", (event) => {
  event.waitUntil(caches.open(SHELL).then((cache) => cache.addAll(APP)).then(() => self.skipWaiting()))
})

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches.keys()
      .then((keys) => Promise.all(keys.filter((key) => key !== SHELL).map((key) => caches.delete(key))))
      .then(() => self.clients.claim()),
  )
})

self.addEventListener("fetch", (event) => {
  const request = event.request
  if (request.method !== "GET") return
  const url = new URL(request.url)
  if (url.origin !== self.location.origin) return
  // API answers, including the sign-in check, must not be cached.
  if (url.pathname.startsWith("/api/")) return
  if (request.mode === "navigate") {
    event.respondWith(navigationResponse(request, {
      fetch: (input, init) => fetch(input, init),
      wait: (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
      online: () => self.navigator.onLine !== false,
      offlinePage: () => caches.match("/offline.html"),
    }))
    return
  }
  event.respondWith(
    caches.match(request).then((cached) => cached || fetch(request).then((response) => {
      if (response.ok) {
        const copy = response.clone()
        caches.open(SHELL).then((cache) => cache.put(request, copy)).catch(() => {})
      }
      return response
    }).catch(() => cached || Promise.reject(new Error("offline"))))
  )
})
