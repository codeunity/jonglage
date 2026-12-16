// All positions refer to the unmirrored, upright frame used for ball tracking.
const normalized = n => Number.isFinite(n) ? Math.round(Math.max(0, Math.min(1, n)) * 10000) / 10000 : 0

function landmark({ x, y, visibility }) {
  const inside = x >= 0 && x <= 1 && y >= 0 && y <= 1
  return { x: normalized(x), y: normalized(y), visibility: inside ? normalized(visibility) : 0 }
}

function shirtColor(ctx, x, y, scale) {
  // Use only the middle of the shirt. The median ignores a stripe or a small
  // object in front of it. Never send these image patches to another device.
  const size = Math.min(17, 2 * Math.floor(scale * .09) + 1)
  x = Math.round(x - size / 2)
  y = Math.round(y - size / 2)
  if (x < 0 || y < 0 || x + size > ctx.canvas.width || y + size > ctx.canvas.height) return null
  const pixels = ctx.getImageData(x, y, size, size).data
  const channel = new Uint8Array(size * size)
  return [0, 1, 2].map(c => {
    for (let i = 0; i < channel.length; i++) channel[i] = pixels[4*i + c]
    return channel.sort()[Math.floor(channel.length / 2)]
  })
}

function detections(poses, ctx) {
  const { width, height } = ctx.canvas
  const people = []
  for (const pose of poses) {
    const landmarks = pose.map(landmark)
    const [a, b, c, d] = [11, 12, 23, 24].map(i => pose[i])
    if (Math.max(a.visibility, b.visibility) < .3 || Math.max(c.visibility, d.visibility) < .3) continue
    // Measure torso size in pixels so portrait and landscape use the same gates.
    const sx = (a.x + b.x) * width / 2, sy = (a.y + b.y) * height / 2
    const hx = (c.x + d.x) * width / 2, hy = (c.y + d.y) * height / 2
    const x = (sx + hx) / 2, y = (sy + hy) / 2
    const scale = Math.hypot(sx - hx, sy - hy)
    if (!Number.isFinite(scale) || scale < 9 || x < 0 || x > width || y < 0 || y > height) continue
    if (people.some(p => Math.hypot(p.x - x, p.y - y) < .28 * Math.min(scale, p.scale))) continue
    const shirt = shirtColor(ctx, sx * .6 + hx * .4, sy * .6 + hy * .4, scale)
    people.push({ x, y, scale, landmarks, shirt })
  }
  return people
}

function matchCost(track, person, time) {
  const elapsed = Math.max(0, time - track.time)
  const predict = Math.min(elapsed, 180)
  const dx = person.x - track.x - predict * track.vx
  const dy = person.y - track.y - predict * track.vy
  const distance = 2 * Math.hypot(dx, dy) / (track.scale + person.scale)
  const sizeChange = Math.abs(Math.log(person.scale / track.scale))
  if (distance > Math.min(2.2, .78 + elapsed / 350) || sizeChange > .8) return Infinity
  const color = track.shirt && person.shirt
    ? Math.hypot(...track.shirt.map((value, i) => value - person.shirt[i])) : 0
  return distance + sizeChange * .7 + Math.min(color / 200, .85) + elapsed / 1800
}

export class PoseTracker {
  constructor({ onStatus = () => {}, onResult = () => {} } = {}) {
    this.onStatus = onStatus
    this.onResult = onResult
    this.state = 'stopped'
    this.generation = 0
    this.nextId = 1
    this.ctx = document.createElement('canvas').getContext('2d', { willReadFrequently: true })
    this.reset()
  }

  reset() {
    this.generation++
    this.tracks = []
    this.nextFrame = -Infinity
  }

  stop() {
    this.reset()
    this.worker?.terminate()
    this.worker = null
    this.loading = null
    this.model?.close()
    this.model = null
    this.busy = false
    this.ctx.canvas.width = 0
    this.status('stopped')
  }

  status(state, detail = '') {
    this.state = state
    this.onStatus(state, detail)
  }

  start() {
    this.status('loading')
    if (typeof Worker === 'undefined' || typeof OffscreenCanvas === 'undefined') return this.fallback()
    let worker
    try {
      worker = new Worker(new URL('./pose-worker.js', import.meta.url))
    } catch {
      return this.fallback()
    }
    this.worker = worker
    worker.onerror = worker.onmessageerror = () => {
      if (worker === this.worker) this.fallback()
    }
    worker.onmessage = ({ data }) => {
      if (worker !== this.worker) return
      if (data.error) return this.fallback()
      if (data.ready) return this.status('ready')
      this.busy = false
      if (data.generation === this.generation) this.result(data.landmarks, data.time)
    }
  }

  // Older browsers can run the same model on the main thread at a lower rate.
  async fallback() {
    this.worker?.terminate()
    this.worker = null
    this.busy = false
    if (this.state !== 'loading') this.status('loading')
    const loading = import('./pose-model.js').then(module => module.loadModel())
    this.loading = loading
    try {
      const model = await loading
      if (loading !== this.loading) return model.close()
      this.model = model
      this.status('ready')
    } catch (error) {
      if (loading === this.loading) this.status('error', error.message || String(error))
    } finally {
      if (loading === this.loading) this.loading = null
    }
  }

  update(source, time = performance.now()) {
    if (!source) return
    if (this.state === 'stopped') return this.start()
    if (this.state !== 'ready' || this.busy || time < this.nextFrame) return
    const width = source.videoWidth ?? source.width, height = source.videoHeight ?? source.height
    if (!width || !height || source.readyState < 2) return
    const scale = Math.min(1, 640 / Math.max(width, height))
    const w = Math.round(width * scale), h = Math.round(height * scale)
    const { canvas } = this.ctx
    if (canvas.width !== w || canvas.height !== h) {
      this.reset()
      canvas.width = w
      canvas.height = h
    }
    this.nextFrame = time + (this.worker ? 76 : 160)
    let poses
    try {
      this.ctx.drawImage(source, 0, 0, w, h)
      const frame = this.ctx.getImageData(0, 0, w, h)
      if (this.worker) {
        // Never queue frames. Keep the corresponding canvas for shirt sampling.
        this.busy = true
        this.worker.postMessage({ frame, time, generation: this.generation }, [frame.data.buffer])
        return
      }
      poses = this.model.detect(frame).landmarks
    } catch (error) {
      // A stream can lose its current frame during a camera switch.
      if (!this.busy && error.name === 'InvalidStateError') return
      if (this.worker) return this.fallback()
      return this.status('error', error.message || String(error))
    }
    this.result(poses, time)
  }

  result(poses, time) {
    const people = detections(poses, this.ctx)
    this.tracks = this.tracks.filter(t => time >= t.time && time - t.time < 1250)
    // Detection order changes even with little movement. Assign one-to-one
    // using predicted position, size and shirt color, keeping IDs through gaps.
    const pairs = []
    for (const person of people) for (const track of this.tracks) {
      const cost = matchCost(track, person, time)
      if (Number.isFinite(cost)) pairs.push({ person, track, cost })
    }
    const assigned = new Set()
    for (const { person, track } of pairs.sort((a, b) => a.cost - b.cost)) {
      if (person.track || assigned.has(track)) continue
      person.track = track
      assigned.add(track)
    }
    const players = people.map(({ x, y, scale, landmarks, shirt, track }) => {
      if (!track) {
        track = { id: this.nextId++, x, y, vx: 0, vy: 0, time }
        this.tracks.push(track)
      }
      const dt = Math.max(50, time - track.time)
      const vx = (x - track.x) * .55 / dt + .45 * track.vx
      const vy = (y - track.y) * .55 / dt + .45 * track.vy
      // The blue ball can temporarily cover the entire patch.
      if (shirt && track.shirt) {
        shirt = shirt.map((value, i) => Math.round(.2 * value + .8 * track.shirt[i]))
      }
      Object.assign(track, { x, y, scale, vx, vy, time, shirt })
      return { id: track.id, landmarks, shirt }
    })
    this.onResult({ time, players })
  }
}
