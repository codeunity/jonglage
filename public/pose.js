import { Outfit, patchColor } from './outfit.js'

// All positions refer to the unmirrored, upright frame used for ball tracking.
const normalized = n => Number.isFinite(n) ? Math.round(Math.max(0, Math.min(1, n)) * 10000) / 10000 : 0

function landmark({ x, y, visibility }) {
  const inside = x >= 0 && x <= 1 && y >= 0 && y <= 1
  return { x: normalized(x), y: normalized(y), visibility: inside ? normalized(visibility) : 0 }
}

// A strip at a side edge can fit a horizontal torso with both legs
// extrapolated straight out of the picture. A bent torso alone is normal.
function sidewaysFragment(points, width, height, sx, sy, hx, hy, scale) {
  if (Math.abs(hy-sy) > .35*scale) return false
  const right = hx > sx
  if ((right ? width-hx : hx) > .1*width) return false
  for (const i of [25,26]) {
    const knee = points[i]
    if (knee.visibility >= .4 || Math.abs(knee.y*height-hy) > .5*scale ||
        (right ? knee.x*width <= hx : knee.x*width >= hx)) return false
  }
  return points.slice(27,33).every(p => p.visibility < .3 && (right ? p.x >= .995 : p.x <= .005))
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
    // At a crop edge the detector sometimes fits an upside-down person
    // to half a body. Allow deep bends and high kicks on an upright camera.
    if (sy - hy > .5 * scale) continue
    if (sidewaysFragment(landmarks,width,height,sx,sy,hx,hy,scale)) continue
    if (people.some(p => Math.hypot(p.x - x, p.y - y) < .28 * Math.min(scale, p.scale))) continue
    const shirt = [11,12,23,24].every(i => landmarks[i].visibility >= .55)
      ? patchColor(ctx, sx * .6 + hx * .4, sy * .6 + hy * .4, scale * .09) : null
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

// Choose the cheapest set of viable pairs that keeps the most IDs. Greedy
// matching can take a crossing player's only viable ID for someone else.
// The mask is over current detections (at most six), never historical IDs.
function assignTracks(people,tracks,time) {
  if (!people.length || !tracks.length) return
  const states = new Array(1 << people.length)
  let best = states[0] = {count:0,cost:0}
  for (const track of tracks) {
    const costs = people.map(person => matchCost(track,person,time))
    // Descend so a state created with this track cannot use it again.
    for (let mask=states.length-1;mask>=0;mask--) {
      const prev = states[mask]
      if (!prev) continue
      for (let i=0;i<people.length;i++) {
        const next = mask | (1 << i)
        if (next === mask || !Number.isFinite(costs[i])) continue
        const cost = prev.cost + costs[i]
        if (states[next] && states[next].cost <= cost) continue
        const count = prev.count+1
        const state = states[next] = {prev,track,i,cost,count}
        if (count > best.count || (count === best.count && cost < best.cost)) best = state
      }
    }
  }
  for (;best.prev;best=best.prev) people[best.i].track = best.track
}

// The detector downsamples to a square. Split wide frames across CPU workers
// so distant players survive that reduction. Reproject before matching IDs.
export function poseTiles(w,h,parallel) {
  if (!parallel || w < h*1.4) return [{left:0,width:w}]
  const width = Math.round(w*.625)
  return [{left:0,width},{left:w-width,width}]
}

// A portrait camera can spend nearly half its detector input on ceiling
// and floor. Keep the recent heads and shoes in view and periodically scan
// the whole frame for newcomers. The ball always uses the full image.
export function portraitBand(w,h,tracks,time) {
  const size=Math.round(Math.max(w*1.1,h*.625))
  let top=Math.round((h-size)*.54),bottom=top+size
  for (const p of tracks) {
    if (time-p.time>500) continue
    top=Math.min(top,Math.floor(p.top-h*.04))
    bottom=Math.max(bottom,Math.ceil(p.bottom+h*.04))
  }
  top=Math.max(0,top)
  return {top,height:Math.min(bottom,h)-top}
}

function restoreBand(landmarks,part,height) {
  for (const pose of landmarks) for (const p of pose) {
    if (p.y<0 || p.y>1) p.visibility=0
    p.y=(part.top+p.y*part.height)/height
  }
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

const poseCanvas = () => document.createElement('canvas').getContext('2d', { willReadFrequently: true })
const POSE_DEADLINE = 450

function torsoCenters(poses) {
  const centers = []
  for (const pose of poses) {
    const points = [11,12,23,24].map(i=>pose[i])
    if (points.filter(p=>p?.visibility>=.45).length < 3) continue
    centers.push(points.reduce(([x,y],p)=>[x+p.x/4,y+p.y/4],[0,0]))
  }
  return centers
}

// Run a short, one-shot comparison on identical frames. A worker can expose
// WebGL but run slower in software, fail during setup, or miss a player.
// Only the primary CPU worker publishes results during this trial.
class GpuTrial {
  constructor(cpuMs) {
    this.cpuMs = cpuMs
    this.compared = this.faster = this.people = 0
    this.worker = new Worker(new URL('./pose-worker.js',import.meta.url),{name:'jonglage-pose-gpu'})
    this.timer = setTimeout(()=>this.close(),12000)
    this.worker.onmessageerror = this.worker.onerror = ()=>this.close()
    this.worker.onmessage = ({data})=>{
      if (data.error || data.ready && data.delegate!=='GPU') return this.close()
      if (data.ready) this.ready = true
      else this.sample('gpu',data)
    }
  }

  close() {
    clearTimeout(this.timer)
    this.worker?.terminate()
    this.worker = null
  }

  offer(packet) {
    if (!this.worker || !this.ready || this.job || this.winner) return
    this.job = {time:packet.time,generation:packet.generation,started:performance.now()}
    // Structured clone first. The original buffer still goes to the CPU.
    try { this.worker.postMessage(packet) } catch { this.close() }
  }

  sample(side,{time,generation,landmarks}) {
    const job = this.job
    if (!this.worker || job?.time!==time || job.generation!==generation) return
    job[side] = {ms:performance.now()-job.started,centers:torsoCenters(landmarks)}
    const {cpu,gpu} = job
    if (!cpu || !gpu) return
    this.job = null
    // The full-size startup capture may still be compiling shaders.
    if (!this.warmed) {
      this.warmed = true
      return
    }
    if (cpu.centers.length!==gpu.centers.length) return this.close()
    for (const [x,y] of cpu.centers) {
      const index = gpu.centers.findIndex(([a,b])=>Math.hypot(a-x,b-y)<.065)
      if (index<0) return this.close()
      gpu.centers.splice(index,1)
    }
    if (cpu.centers.length) this.people++
    if (gpu.ms < .8*Math.min(this.cpuMs,cpu.ms)) this.faster++
    if (++this.compared===5) {
      if (this.faster>=4 && this.people>=2) this.winner = true
      else this.close()
    }
  }

  // Promote only an idle, already warmed worker at a frame boundary.
  promote(lane) {
    if (!this.winner || !this.worker) return false
    clearTimeout(this.timer)
    const cpu = lane.workers[0]
    this.worker.onmessage = cpu.onmessage
    this.worker.onerror = this.worker.onmessageerror = cpu.onerror
    cpu.terminate()
    lane.workers[0] = this.worker
    this.worker = null
    return true
  }
}

export class PoseTracker {
  constructor({ onStatus = () => {}, onResult = () => {}, parallel = false, phone = false } = {}) {
    this.parallel = parallel
    this.phone = phone && !parallel
    this.delegate = 'CPU'
    this.lanes = []
    this.onStatus = onStatus
    this.onResult = onResult
    this.state = 'stopped'
    this.reducedLoad = false
    this.retried = false
    this.generation = 0
    this.nextId = 1
    this.ctx = poseCanvas()
    this.reset()
  }

  reset() {
    this.trial?.close()
    this.trial = null
    this.generation++
    this.tracks = []
    this.lateResults = 0
    this.nextFrame = this.lastCapture = this.lastWide = this.lastBand = -Infinity
    this.ms = this.fps = 0
  }

  stop() {
    this.reset()
    this.reducedLoad = this.retried = false
    this.probed = this.limited = false
    this.slowSeconds = this.fastSeconds = 0
    this.closeWorkers()
    this.loading = null
    this.model?.close()
    this.model = null
    this.ctx.canvas.width = 0
    this.status('stopped')
  }

  status(state, detail = '') {
    this.state = state
    this.onStatus(state, detail)
  }

  get busy() {
    return this.lanes.some(lane => lane.job)
  }

  closeWorkers() {
    this.trial?.close()
    this.trial = null
    this.delegate = 'CPU'
    for (const lane of this.lanes) lane.workers.forEach(worker => worker.terminate())
    this.lanes = []
  }

  start() {
    this.loadingAt = performance.now()
    this.status('loading')
    if (typeof Worker === 'undefined' || typeof OffscreenCanvas === 'undefined') return this.fallback()
    const count = this.parallel && navigator.hardwareConcurrency >= 6 ? 2 : 1
    this.canOverlap = count > 1 && navigator.hardwareConcurrency >= 12 && navigator.deviceMemory >= 8
    this.addLane(count,this.ctx)
  }

  // Called at the phone's one-second telemetry cadence. Restrict additional
  // reads if the ball loop is struggling and recover after stable intervals.
  observeCamera({fps,frameMs}) {
    if (!this.phone) return
    if (fps<24 || frameMs>=19) {
      this.fastSeconds = 0
      this.slowSeconds = (this.slowSeconds || 0)+1
      if (this.slowSeconds>=2) this.limited = true
    } else {
      this.slowSeconds = 0
      this.fastSeconds = (this.fastSeconds || 0)+1
      if (this.fastSeconds>=3) this.limited = false
    }
    if (this.delegate==='GPU') {
      // Protect the higher-priority detector when both compete for a GPU.
      const worse = fps<this.cpuFps*.8 || this.ms>this.cpuMs*1.1 || this.lateResults>=3
      this.regressions = worse ? this.regressions+1 : 0
      if (this.regressions>=3) this.restoreCpu()
      return
    }
    // Three late scans trigger a one-time input resize. If no CPU result
    // ever arrives in budget, probe after that resize so it cannot cancel
    // the trial halfway through worker startup.
    const saturated = this.reducedLoad && this.lateResults>=2 && Math.max(this.width,this.height)<=416
    if (this.probed || !this.lanes[0]?.ready || fps<12 ||
        !(this.ms>=55 && this.tracks.length || saturated) ||
        navigator.deviceMemory<3 || typeof WebGL2RenderingContext==='undefined') return
    this.probed = true
    this.cpuMs = this.ms || POSE_DEADLINE
    this.cpuFps = fps
    try { this.trial = new GpuTrial(this.cpuMs) } catch { /* CPU stays live. */ }
  }

  restoreCpu() {
    this.closeWorkers()
    this.ms = this.fps = 0
    this.nextFrame = -Infinity
    this.start()
  }

  // One complete capture per lane. Tiled workers must sample the same shirt
  // pixels as their own landmarks, even if a newer frame finishes first.
  addLane(count,ctx) {
    const lane = { workers:[], ctx, ready:false }
    this.lanes.push(lane)
    const fail = () => {
      if (!this.lanes.includes(lane)) return
      if (this.delegate==='GPU') return this.restoreCpu()
      if (lane === this.lanes[0]) return this.fallback()
      // An optional worker failing to allocate must not take down tracking.
      lane.workers.forEach(worker => worker.terminate())
      this.lanes.pop()
    }
    let ready = 0
    try {
      for (let i=0; i<count; i++) {
        const worker = new Worker(new URL('./pose-worker.js', import.meta.url))
        lane.workers.push(worker)
        worker.onerror = worker.onmessageerror = fail
        worker.onmessage = ({ data }) => {
          if (!this.lanes.includes(lane)) return
          if (data.error) return fail()
          if (data.ready) {
            lane.ready = ++ready === count
            if (lane.ready && lane === this.lanes[0]) this.status('ready')
            return
          }
          const {parts,started,age} = lane.job
          this.trial?.sample('cpu',data)
          if (parts[i].height) restoreBand(data.landmarks,parts[i],ctx.canvas.height)
          Object.assign(parts[i],data)
          if (parts.some(tile => !tile.landmarks)) return
          lane.job = null
          if (data.generation !== this.generation || data.time <= this.lastCapture) return
          const {landmarks,worldLandmarks} = parts.length === 1 ? data : mergeTiles(parts,ctx.canvas.width)
          this.result(landmarks,data.time,worldLandmarks,ctx,started,age)
        }
      }
    } catch { fail() }
  }

  // Older browsers can run the same model on the main thread at a lower rate.
  async fallback(loading = import('./pose-model.js').then(module => module.loadModel())) {
    this.closeWorkers()
    this.loadingAt = performance.now()
    if (this.state !== 'loading') this.status('loading')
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

  // Return true after taking pixels so the phone can separate other reads.
  update(source, time = performance.now(), age = 0) {
    if (!source) return
    if (this.state === 'stopped') return this.start()
    // Both worker startup and a fallback model fetch can silently stall.
    // Check only while frames arrive, on the phone's monotonic clock.
    const primary = this.lanes[0]
    if (!this.parallel &&
        (primary?.job && performance.now()-primary.job.started > 4000 ||
         this.state === 'loading' && performance.now()-this.loadingAt > 20000)) {
      this.loading = null
      this.closeWorkers()
      this.reset()
      if (this.retried) return this.status('error','Player detector did not respond')
      this.retried = true
      return this.start()
    }
    if (this.state !== 'ready' || age >= POSE_DEADLINE) return
    const width = source.videoWidth ?? source.displayWidth ?? source.width
    const height = source.videoHeight ?? source.displayHeight ?? source.height
    if (!width || !height || source.readyState < 2) return
    const scale = Math.min(1, (this.reducedLoad ? 416 : 640) / Math.max(width, height))
    const w = Math.round(width * scale), h = Math.round(height * scale)
    if (this.width !== w || this.height !== h) {
      this.reset()
      this.width = w
      this.height = h
    }
    if (time < this.nextFrame) return
    const lane = this.lanes.find(l => l.ready && !l.job)
    if (this.lanes.length && !lane) {
      // Only a busy high-core laptop needs the extra pair. Phones and
      // smaller machines stay at one capture in flight and never queue.
      if (this.canOverlap && this.ms > 50 && w >= h*1.4) {
        this.canOverlap = false
        this.addLane(2,poseCanvas())
      }
      return
    }
    const ctx = lane?.ctx ?? this.ctx
    if (this.trial?.promote(lane)) {
      this.trial = null
      this.delegate = 'GPU'
      this.regressions = this.ms = this.fps = 0
      this.status('ready','GPU')
    }
    const { canvas } = ctx
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w
      canvas.height = h
    }
    // Pace from capture timestamps. Carry sub-frame rounding forward so a
    // 30 Hz source can actually deliver 15 Hz poses. Back off under load.
    const period = !lane ? Math.max(160,this.ms*2) : this.parallel ?
      Math.max(50,this.ms*.68) : this.limited ? Math.max(100,this.ms*1.24) :
      Math.max(65,this.ms*(this.phone ? 1.04 : 1.17))
    this.nextFrame = Math.max(time + period*.55, this.nextFrame + period)
    const started = performance.now()
    let poses
    try {
      ctx.drawImage(source, 0, 0, w, h)
      if (lane) {
        const parts = poseTiles(w,h,lane.workers.length > 1)
        // A distant player may never clear the full portrait scan's
        // threshold. Alternate a central crop with a full search until
        // acquired, even if the full scan missed its timing deadline.
        const recent = this.tracks.some(p=>time-p.time<400)
        const band = recent ? time-this.lastWide<850 : !this.parallel && this.lastWide>this.lastBand
        if (h>w*1.4 && band) {
          Object.assign(parts[0],portraitBand(w,h,this.tracks,time))
          this.lastBand=time
        } else this.lastWide=time
        lane.job = {started,parts,age}
        parts.forEach(({left,width,top=0,height=h},i) => {
          const frame = ctx.getImageData(left,top,width,height)
          const packet = { frame, time, generation: this.generation }
          this.trial?.offer(packet)
          lane.workers[i].postMessage(packet,[frame.data.buffer])
        })
        return true
      }
      poses = this.model.detect(ctx.getImageData(0,0,w,h))
    } catch (error) {
      // A stream can lose its current frame during a camera switch.
      if (!lane?.job && error.name === 'InvalidStateError') return
      if (this.delegate==='GPU') return this.restoreCpu()
      if (lane) return this.fallback()
      return this.status('error', error.message || String(error))
    }
    this.result(poses.landmarks,time,poses.worldLandmarks,ctx,started,age)
    return true
  }

  result(poses,time,world,ctx,started,age) {
    const duration = performance.now()-started
    // Keep stale landmarks out of scoring. One suspended tab or late
    // capture is harmless. Repeated misses on a phone warrant less work
    // until the camera is restarted, even if no scan has ever succeeded.
    if (age + duration > POSE_DEADLINE) {
      if (!this.parallel && ++this.lateResults >= 3) this.reducedLoad = true
      return
    }
    this.retried = false
    this.lateResults = 0
    this.ms = this.ms ? .85*this.ms+.15*duration : duration
    if (Number.isFinite(this.lastCapture)) {
      const gap = time-this.lastCapture
      this.fps = 1000 / (this.fps ? .8*1000/this.fps+.2*gap : gap)
    }
    this.lastCapture = time
    const people = detections(poses,ctx,world)
    this.tracks = this.tracks.filter(t => time >= t.time && time - t.time < 1250)
    assignTracks(people,this.tracks,time)
    const players = people.map(({ x, y, scale, landmarks, shirt, track }) => {
      if (!track) {
        track = { id: this.nextId++, x, y, vx: 0, vy: 0, time, outfit: new Outfit() }
        this.tracks.push(track)
      }
      const dt = Math.max(50, time - track.time)
      const vx = (x - track.x) * .55 / dt + .45 * track.vx
      const vy = (y - track.y) * .55 / dt + .45 * track.vy
      // Display colours are independent of the shirt used for association.
      const appearance = track.outfit.update(ctx,landmarks,scale,shirt,time)
      // The blue ball can temporarily cover the entire patch.
      if (shirt && track.shirt) {
        shirt = shirt.map((value, i) => Math.round(.2 * value + .8 * track.shirt[i]))
      }
      shirt ??= track.shirt ?? null
      Object.assign(track, { x, y, scale, vx, vy, time, shirt })
      if (ctx.canvas.height>ctx.canvas.width*1.4) {
        const ys=landmarks.filter(p=>p.visibility>.35).map(p=>p.y*ctx.canvas.height)
        track.top=Math.min(y-1.17*scale,...ys)
        track.bottom=Math.max(y+2.18*scale,...ys)
      }
      return { id: track.id, landmarks, shirt, appearance }
    })
    this.onResult({ time, players })
  }
}
