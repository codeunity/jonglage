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
  return new Blob([header, jpeg.slice(2)], { type: 'image/jpeg' })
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
    socket.onmessage = event => {
      if (this.socket === socket && tracking.readyState === WebSocket.OPEN) this.receive?.(event.data)
    }
    socket.onclose = event => {
      if (this.socket !== socket || event.code === 4409 || event.code === 4401) return
      this.retry = setTimeout(() => this.open(tracking, id), 1500)
    }
  }

  close() {
    clearTimeout(this.retry)
    this.socket?.close()
    this.socket = null
  }
}
