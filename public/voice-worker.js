import { createResetDetector, ResetStream } from './reset-word.js'

// The only fetch is a static model shipped with the app. No microphone
// data leaves this worker. Terminating it frees the entire WASM heap.
async function load() {
  const response = await fetch(new URL('./voice/reset.task',import.meta.url))
  if (!response.ok) throw new Error('Voice model unavailable')
  const stream = new ResetStream(await createResetDetector(new Uint8Array(await response.arrayBuffer())))
  self.onmessage = ({data}) => self.postMessage(stream.feed(data))
  self.postMessage('ready')
}

load().catch(() => self.postMessage('failed'))
