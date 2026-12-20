/** While the viewer is loading video, status polls wait so the picture keeps the connection. */
let loading = false

export function setVideoLoading(next: boolean) {
  loading = next
}

export function videoIsLoading() {
  return loading
}
