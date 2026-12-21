// A shortcut can open a second tab while the first still owns the camera.
// Keep the tap synchronous so the browser can use its camera permission.
export function cameraTabs(release, browser = globalThis.window) {
  let channel
  try {
    channel = new browser.BroadcastChannel('jonglage.camera')
    channel.onmessage = ({data}) => {
      if (data === null && browser.document.hidden) release()
    }
  } catch {
    // Some webviews and private browsing modes block cross-tab messaging.
    return () => {}
  }
  return () => {
    try { channel.postMessage(null) } catch { /* Optional, never block Start. */ }
  }
}
