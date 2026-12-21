// Keep the full 480 px ball search. On slower phones converting a 720p
// camera image to canvas pixels alone can exhaust a 30 fps frame budget.
// Prefer a smaller source with the same framing on the existing track.
function smallerSource(track) {
  const {width, height, frameRate} = track.getSettings()
  const edge = Math.max(width,height)
  if (!(edge >= 1024 && Math.min(width,height) > 0)) return
  const aspect = width / height
  const size = n => ({min:Math.round(n*800/edge), ideal:Math.round(n*864/edge), max:n})
  const current = track.getConstraints()
  return {
    ...current,
    width:size(width), height:size(height),
    // Allow rounding to whole pixels without asking for a new crop.
    aspectRatio:{min:aspect*.997, ideal:aspect, max:aspect*1.003},
    frameRate:{ideal:Math.max(30,frameRate || 0)}
  }
}

// One instance per camera stream. A resize also resets pose and motion
// history, so never oscillate between capture sizes when the load changes.
export class PhoneVideo {
  reuseDetector = false
  fixedSource = false
  #tried = false
  #frames = 0
  #slow = 0
  #copies = 0

  observe(track,tracker) {
    if (this.reuseDetector || !track || track.readyState !== 'live') return
    if (tracker.lastFrameMs >= 22) {
      this.#slow++
      if (tracker.readbackMs >= 14) this.#copies++
    }
    if (++this.#frames < 24) return
    const overloaded = this.#slow >= 16
    const resize = this.#copies >= 16 && !this.#tried && !this.fixedSource
    this.#frames = this.#slow = this.#copies = 0
    if (!overloaded) return
    if (resize && track.applyConstraints) {
      // Avoid interrupting a kick with a camera reconfiguration.
      if (tracker.last && !tracker.last.stationary) return
      this.#tried = true
      try {
        const request = smallerSource(track)
        if (request) {
          track.applyConstraints(request).catch(() => { this.reuseDetector = true })
          return
        }
      } catch {
        // Some camera drivers only support the original capture mode.
      }
    }
    // Already small, compute-bound, or still slow after the single resize.
    // Reuse the ball image instead of reading the camera again for poses.
    this.reuseDetector = true
  }
}

// Use the very same video track and crop as the ball tracker. A still-photo
// API can silently switch sensor, field of view, or image stabilization.
export function uprightCanvas(canvas,video,turns,edge) {
  const width = turns%2 ? video.videoHeight : video.videoWidth
  const height = turns%2 ? video.videoWidth : video.videoHeight
  const scale = Math.min(1,edge/Math.max(width,height))
  canvas.width = Math.round(width*scale)
  canvas.height = Math.round(height*scale)
  const ctx = canvas.getContext('2d')
  ctx.translate(canvas.width/2,canvas.height/2)
  ctx.scale(canvas.width/width,canvas.height/height)
  ctx.rotate(turns*Math.PI/2)
  return ctx
}

function captureMode(track,video,turns) {
  const s = track.getSettings?.() ?? {}
  // Origin-scoped device IDs can change when browser permissions change.
  // Send only a digest, and err towards requiring re-calibration in that case.
  return JSON.stringify([s.deviceId || track.label, s.facingMode, s.resizeMode,
    s.width, s.height, s.zoom, s.focusMode, s.focusMode==='manual' ? s.focusDistance : null,
    video.videoWidth,video.videoHeight,turns,globalThis.screen?.orientation?.angle])
}

async function lensKey(mode) {
  const bytes = await crypto.subtle.digest('SHA-256',new TextEncoder().encode(mode))
  return Array.from(new Uint8Array(bytes,0,12),n=>n.toString(16).padStart(2,'0')).join('')
}

async function stillJPEG(canvas) {
  const prefix = 'data:image/jpeg;base64,'
  for (const quality of [.92,.74]) {
    const blob = await new Promise(resolve=>canvas.toBlob(resolve,'image/jpeg',quality))
    if (!blob?.size || blob.type!=='image/jpeg') break
    // Leave room for base64 expansion and the envelope in a 2 MiB message.
    if (blob.size > 1535*1024) continue
    const reader = new FileReader()
    return new Promise((resolve,reject)=>{
      reader.onerror = reader.onabort = reject
      reader.onload = () => reader.result.startsWith(prefix)
        ? resolve(reader.result.slice(prefix.length)) : reject()
      reader.readAsDataURL(blob)
    })
  }
  throw Error('Could not encode calibration image')
}

// One instance per authenticated peer. Never access a new stream or replay
// a pending image on a replacement connection. Poll the mode only on geometry
// changes and low-rate diagnostics, never in the per-exposure hot path.
export class CalibrationFeed {
  #mode
  #profile
  #busy = false
  #seen = new Set()
  #last = -Infinity

  constructor({video,track,live,send,announce}) {
    Object.assign(this,{video,track,live,send,announce})
  }

  refresh(turns) {
    const {video,track} = this
    if (!this.live() || !video.videoWidth || !video.videoHeight) return
    let mode
    try { mode = captureMode(track,video,turns) } catch { return }
    if (this.#mode === mode) return this.#profile
    this.#mode = mode
    const width = turns%2 ? video.videoHeight : video.videoWidth
    const height = turns%2 ? video.videoWidth : video.videoHeight
    this.#profile = lensKey(mode).then(lens=>{
      if (this.#mode !== mode) return
      if (!this.live()) {
        this.#mode = undefined
        return
      }
      this.send({type:'profile',width,height,lens})
      return lens
    }).catch(()=>{ if (this.#mode === mode) this.#mode = undefined })
    return this.#profile
  }

  async capture(request,turns) {
    if (!Number.isSafeInteger(request) || request<0 || this.#seen.has(request)) return
    this.#seen.add(request)
    if (this.#seen.size>64) this.#seen.delete(this.#seen.values().next().value)
    const {video,track} = this
    const reply = fields=>this.send({type:'calibration',request,...fields})
    const now = performance.now()
    if (this.#busy || now-this.#last<350) return reply({error:'Wait for the previous capture'})
    if (!this.live() || document.hidden || video.readyState<2 || video.paused ||
        track.readyState!=='live' || track.muted) return reply({error:'Keep the camera visible and live'})
    const profile = this.refresh(turns)
    if (!profile) return reply({error:'Camera settings unavailable'})
    this.#busy = true
    this.#last = now
    let timer
    const canvas = document.createElement('canvas')
    try {
      this.announce('Capturing calibration photo…')
      const ctx = uprightCanvas(canvas,video,turns,1920)
      ctx.drawImage(video,-video.videoWidth/2,-video.videoHeight/2)
      const [lens,jpeg] = await Promise.race([
        Promise.all([profile,stillJPEG(canvas)]),
        new Promise((_,fail)=>{timer=setTimeout(fail,2500)})
      ])
      if (!lens || !this.live() || document.hidden || track.readyState!=='live' ||
          profile!==this.#profile || captureMode(track,video,turns)!==this.#mode) {
        return reply({error:'Camera changed during capture'})
      }
      reply({width:canvas.width,height:canvas.height,lens,jpeg})
      this.announce('Calibration photo sent')
    } catch {
      reply({error:'Could not encode calibration photo'})
    } finally {
      clearTimeout(timer)
      canvas.width = 0
      this.#busy = false
    }
  }
}
