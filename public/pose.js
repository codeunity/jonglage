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

function detections(poses, ctx, world) {
  const { width, height } = ctx.canvas
  const people = []
  for (const [index,pose] of poses.entries()) {
    const landmarks = pose.map(landmark)
    // Signed metres relative to the hips, not distance from the lens.
    const body = world?.[index]
    if (body) landmarks.forEach((point,i) => {
      const z = body[i]?.z
      if (Number.isFinite(z) && Math.abs(z) <= 3) point.z = Math.round(z*1000)/1000
    })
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
    if (people.length === 6) break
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

// The detector downsamples to a square. Split wide frames across CPU workers
// so distant players survive that reduction. Reproject before matching IDs.
export function poseTiles(w,h,parallel) {
  if (!parallel || w < h*1.4) return [{left:0,width:w}]
  const width = Math.round(w*.625)
  return [{left:0,width},{left:w-width,width}]
}

export function mergeTiles(tiles,w) {
  const people = []
  for (const {left,width,landmarks,worldLandmarks} of tiles) {
    for (const [i,points] of landmarks.entries()) {
      const centre = (points[11].x+points[12].x+points[23].x+points[24].x)/4
      if ((left && centre < .07) || (left+width < w && centre > .93)) continue
      // A projected joint outside the crop was never observed, even if it
      // lands within the full image after converting coordinates.
      const pose = points.map(p => ({...p,x:(left+p.x*width)/w,
        visibility:p.x<0 || p.x>1 ? 0 : p.visibility}))
      people.push({pose,world:worldLandmarks?.[i],edge:Math.abs(centre-.5)})
    }
  }
  people.sort((a,b) => a.edge-b.edge)
  return {landmarks:people.map(p=>p.pose),worldLandmarks:people.map(p=>p.world)}
}

export class PoseTracker {
  constructor({ onStatus = () => {}, onResult = () => {}, parallel = false } = {}) {
    this.parallel = parallel
    this.workers = []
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
    this.ms = this.fps = this.lastPose = 0
  }

  stop() {
    this.reset()
    this.closeWorkers()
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

  closeWorkers() {
    this.workers.forEach(worker => worker.terminate())
    this.workers = []
    this.parts = null
    this.busy = false
  }

  start() {
    this.status('loading')
    if (typeof Worker === 'undefined' || typeof OffscreenCanvas === 'undefined') return this.fallback()
    const count = this.parallel && navigator.hardwareConcurrency >= 6 ? 2 : 1
    let ready = 0
    try {
      for (let i=0; i<count; i++) {
        const worker = new Worker(new URL('./pose-worker.js', import.meta.url))
        this.workers.push(worker)
        worker.onerror = worker.onmessageerror = () => {
          if (worker === this.workers[i]) this.fallback()
        }
        worker.onmessage = ({ data }) => {
          if (worker !== this.workers[i]) return
          if (data.error) return this.fallback()
          if (data.ready) {
            if (++ready === count) this.status('ready')
            return
          }
          Object.assign(this.parts[i],data)
          if (this.parts.some(tile => !tile.landmarks)) return
          this.busy = false
          if (data.generation !== this.generation) return
          const {landmarks,worldLandmarks} = this.parts.length === 1 ?
            data : mergeTiles(this.parts,this.ctx.canvas.width)
          this.parts = null
          this.result(landmarks, data.time, worldLandmarks)
        }
      }
    } catch { this.fallback() }
  }

  // Older browsers can run the same model on the main thread at a lower rate.
  async fallback() {
    this.closeWorkers()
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
    this.nextFrame = time + (this.workers.length ? 76 : 160)
    this.started = performance.now()
    let poses
    try {
      this.ctx.drawImage(source, 0, 0, w, h)
      if (this.workers.length) {
        // A slow worker can only hold one frame. Never queue stale video.
        this.busy = true
        this.parts = poseTiles(w,h,this.workers.length > 1)
        this.parts.forEach(({left,width},i) => {
          const frame = this.ctx.getImageData(left,0,width,h)
          this.workers[i].postMessage({ frame, time, generation: this.generation }, [frame.data.buffer])
        })
        return
      }
      poses = this.model.detect(this.ctx.getImageData(0,0,w,h))
    } catch (error) {
      // A stream can lose its current frame during a camera switch.
      if (!this.busy && error.name === 'InvalidStateError') return
      if (this.workers.length) return this.fallback()
      return this.status('error', error.message || String(error))
    }
    this.result(poses.landmarks, time, poses.worldLandmarks)
  }

  result(poses, time, world) {
    const now = performance.now()
    const duration = now-this.started
    this.ms = this.ms ? .85*this.ms+.15*duration : duration
    if (this.lastPose && now > this.lastPose) {
      const rate = 1000/(now-this.lastPose)
      this.fps = this.fps ? .8*this.fps+.2*rate : rate
    }
    this.lastPose = now
    const people = detections(poses, this.ctx, world)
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
