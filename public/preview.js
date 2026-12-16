// Preview and tracking travel on independent sockets. Store the capture
// time and ring from this exact frame in a JPEG APP15 segment. Decoders
// skip the segment, so the pixels stay clean for recording and replay.
const prefix = [0xff, 0xd8, 0xff, 0xef, 0, 24, 75, 85, 80, 49] // SOI, APP15, length, "KUP1"
const headerSize = 28

export function previewFrame(jpeg, epoch, capturedAt, ball) {
  const header = new DataView(new ArrayBuffer(headerSize))
  new Uint8Array(header.buffer).set(prefix)
  header.setUint32(10, epoch)
  header.setFloat64(14, capturedAt)
  if (ball) {
    header.setUint16(22, Math.round(ball.x * 65535))
    header.setUint16(24, Math.round(ball.y * 65535))
    header.setUint16(26, Math.round(ball.r * 65535))
  }
  // Materialize the bytes before sending. A queued Blob read can otherwise
  // block every subsequent frame on mobile browsers.
  const frame = new Uint8Array(headerSize+jpeg.byteLength-2)
  frame.set(new Uint8Array(header.buffer))
  frame.set(jpeg.subarray(2),headerSize)
  return frame
}

export async function previewInfo(jpeg) {
  if (jpeg.size < headerSize) return null
  const header = new DataView(await jpeg.slice(0, headerSize).arrayBuffer())
  if (!prefix.every((byte, i) => byte === header.getUint8(i))) return null
  const r = header.getUint16(26) / 65535
  return {
    epoch: header.getUint32(10),
    capturedAt: header.getFloat64(14),
    ball: r ? { x: header.getUint16(22) / 65535, y: header.getUint16(24) / 65535, r } : null
  }
}

// The tracking connection owns the lifetime of this optional image channel.
export class Preview {
  constructor(receive) {
    this.receive = receive
  }

  open(tracking, id) {
    this.close()
    if (tracking.readyState !== WebSocket.OPEN) return
    const url = new URL(tracking.url)
    url.searchParams.set('preview', '1')
    url.searchParams.set('id', id)
    const socket = new WebSocket(url)
    this.socket = socket
    this.tracking = tracking
    this.id = id
    this.activity = performance.now()
    socket.onopen = () => {
      if (this.socket === socket) this.activity = performance.now()
    }
    socket.onmessage = event => {
      if (this.socket !== socket || tracking.readyState !== WebSocket.OPEN) return
      this.activity = performance.now()
      this.receive?.(event.data)
    }
    socket.onclose = event => {
      if (this.socket !== socket || event.code === 4401) return
      this.retry = setTimeout(() => this.open(tracking, id), 750)
    }
  }

  // Only check the image stream while fresh tracking proves its owner is alive.
  check(now) {
    const channel = this.socket
    if (!channel || this.tracking.readyState !== WebSocket.OPEN) return
    const limit = channel.readyState === WebSocket.CONNECTING ? 6000 : 3200
    if (channel.readyState <= WebSocket.OPEN && now-this.activity > limit) {
      this.open(this.tracking,this.id)
    }
  }

  close() {
    clearTimeout(this.retry)
    this.socket?.close()
    this.socket = null
  }
}