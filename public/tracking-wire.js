// J1, little endian, one observation per datagram or WebSocket message.
// The Rust decoder is in src/packets/wire.rs. Keep times and the ball in
// doubles. pose.js already rounds image landmarks to 1/10000, depth and
// body measurements to 1/1000, and colours to bytes.
export function encodeTracking({type,width,height,capturedAt,epoch,result,stats,players}, capture, readback=false) {
  const pose = type === 'pose'
  const count = pose ? players.length : 0
  if ((!pose && type !== 'frame') || count > 6 || epoch > 0xffffffff) return null
  // Measure this packet on the phone's clock, independently of the stats
  // interval and host clock sync. Omit an invalid age after a long pause.
  const sendAgeMs = !pose && stats && capture ? performance.now() - capture.time : NaN
  const timed = sendAgeMs >= 0 && sendAgeMs <= 10000
  const copy = readback && !pose && Number.isFinite(stats?.readbackMs) &&
    stats.readbackMs >= 0 && stats.readbackMs <= stats.frameMs
  const data = new DataView(new ArrayBuffer(20 + (pose ? count*288 : 72 + (timed ? 8 : 0) + (copy ? 8 : 0))))
  let at = 0
  const byte = n => data.setUint8(at++,n)
  const u16 = n => { data.setUint16(at,n,true); at+=2 }
  const f64 = n => { data.setFloat64(at,n,true); at+=8 }
  const rgb = c => { byte(c[0]); byte(c[1]); byte(c[2]) }
  const flags = (result ? 1 : 0) | (result?.hit ? 2 : 0) | (result?.hitTime != null ? 4 : 0) |
    (stats ? 8 : 0) | (stats?.wasm ? 16 : 0) |
    (timed ? 32 : 0) | (timed && capture.captureTimeAvailable ? 64 : 0) | (copy ? 128 : 0)
  byte(74); byte(49) // J1
  byte(pose ? 2 : 1)
  byte(pose ? count : flags)
  u16(width); u16(height); f64(capturedAt)
  data.setUint32(at,epoch,true); at+=4
  if (!pose) {
    if (result) {
      f64(result.x); f64(result.y); f64(result.r); f64(result.confidence)
      if (result.hitTime != null) f64(result.hitTime)
    }
    if (stats) {
      f64(stats.frameMs); f64(stats.poseMs); f64(stats.fps); f64(stats.poseFps)
      if (timed) f64(sendAgeMs)
      if (copy) f64(stats.readbackMs)
    }
  } else for (const {id,shirt,appearance:a,landmarks} of players) {
    if (id !== (id|0) || landmarks.length !== 33) return null
    data.setInt32(at,id,true); at+=4
    byte(shirt ? 1 : 0)
    if (shirt) rgb(shirt)
    if (!a) byte(0)
    else {
      byte(128 | (a.shirt ? 1 : 0) | (a.pants ? 2 : 0) | (a.shoes ? 4 : 0) |
        (a.longSleeves != null ? 8 : 0) | (a.longPants != null ? 16 : 0) |
        (a.build != null ? 32 : 0) | (a.height != null ? 64 : 0))
      if (a.shirt) rgb(a.shirt)
      if (a.pants) rgb(a.pants)
      if (a.shoes) rgb(a.shoes)
      if (a.longSleeves != null) byte(a.longSleeves)
      if (a.longPants != null) byte(a.longPants)
      if (a.build != null) u16(Math.round(a.build*1000))
      if (a.height != null) u16(Math.round(a.height*1000))
    }
    for (const {x,y,visibility,z} of landmarks) {
      u16(Math.round(x*10000)); u16(Math.round(y*10000)); u16(Math.round(visibility*10000))
      data.setInt16(at,z == null ? -32768 : Math.round(z*1000),true); at+=2
    }
  }
  return new Uint8Array(data.buffer,0,at)
}

export class TrackingLink {
  binary = false
  timing = false
  readback = false
  #link
  #waitingHit
  #reliableUntil = 0

  get datagrams() { return !!this.#link?.confirmed }

  close(link = this.#link) {
    if (!link || link !== this.#link) return
    clearTimeout(link.timer)
    this.#link = null
    try { link.transport.close() } catch {}
  }

  handle(message) {
    if (message.type === 'peer') {
      this.close()
      this.binary = message.binary === 1
      this.timing = this.binary && message.timing === 1
      this.readback = this.binary && message.readback === 1
      this.#reliableUntil = 0
      this.#waitingHit = undefined
      if (message.connected && this.binary && message.transport && typeof WebTransport === 'function') {
        this.#open(message.transport)
      }
    } else if (message.type === 'datagramAck' && this.#link?.writer) {
      // The laptop saw the initial probe, or more recently a live sample.
      // Detect silent UDP loss, even if the QUIC session still looks open.
      const link = this.#link
      link.confirmed = true
      clearTimeout(link.timer)
      link.timer = setTimeout(() => this.close(link),1200)
    } else if (message.type === 'hitSeen' && message.capturedAt === this.#waitingHit) {
      this.#reliableUntil = 0
    }
  }

  async #open({hash,ticket}) {
    let link
    try {
      const transport = new WebTransport(location.origin + '/tracking/' + ticket, {
        requireUnreliable:true,
        congestionControl:'low-latency',
        serverCertificateHashes:[{algorithm:'sha-256',value:Uint8Array.from(hash)}]
      })
      link = this.#link = {transport,pending:0}
      const end = () => this.close(link)
      transport.closed.then(end,end)
      link.timer = setTimeout(end,3000)
      await transport.ready
      if (link !== this.#link) return
      link.writer = transport.datagrams.writable.getWriter()
      link.writer.closed.catch(end)
      await link.writer.write(Uint8Array.of(0))
    } catch {
      if (link) this.close(link)
    }
  }

  send(socket,packet,capture) {
    const data = this.binary && encodeTracking(packet,this.timing && capture,this.readback)
    const link = this.#link
    const hit = packet.result?.hit
    // Keep hits on the reliable stream together with subsequent frames
    // until Rust confirms receipt, or the hit's freshness window ends.
    const reliable = packet.type === 'frame' && (hit || performance.now() < this.#reliableUntil)
    if (data && !reliable && link?.confirmed && link.pending < 2 &&
        data.byteLength <= link.transport.datagrams.maxDatagramSize) {
      link.pending++
      link.writer.write(data).then(() => link.pending--, () => this.close(link))
      return true
    }
    // Never queue more than roughly one six-player pose behind old samples.
    // Give reliable kicks and the clock room to get through.
    const limit = hit ? 48*1024 : this.binary ? 2048 : 8192
    if (socket.bufferedAmount > limit) return false
    if (hit && link) {
      this.#waitingHit = packet.capturedAt
      this.#reliableUntil = performance.now() + 500
    }
    if (!data && packet.stats?.readbackMs != null) {
      packet = {...packet,stats:{...packet.stats,readbackMs:undefined}}
    }
    socket.send(data || JSON.stringify(packet))
    return true
  }
}
