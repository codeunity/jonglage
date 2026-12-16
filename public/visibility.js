// Occlusion checks are advisory. A single uncertain object classification
// must never pause the game, change the score or mask out the ball.
const interval = 520
const sides = ['left','middle','right']
const position = b => Math.min(2,Math.max(0,Math.floor((b.x+b.w/2)*3)))
const furniture = new Set(['chair','couch','dining table','bed','handbag'])

export class ViewCheck {
  constructor() { this.reset() }

  reset() {
    this.history = []
    this.last = -Infinity
    this.warning = ''
  }

  check(boxes, poses, time, blank = false) {
    const people = boxes.filter(b => b.name === 'person' && b.score >= .32)
    const obstacles = boxes.filter(b => furniture.has(b.name) && b.score >= .18 &&
      b.y+b.h > .89 && b.y < .68 && b.h > .34 && b.w > .19 && b.w*b.h > .105)
    const obstacle = obstacles.sort((a,b) => b.score*b.w*b.h-a.score*a.w*a.h)[0]
    const hidden = poses.some(p => {
      const k = p.points ?? p.landmarks
      const seen = i => k[i] && (k[i].visibility ?? 1) >= .48
      return (seen(11) || seen(12)) && (seen(23) || seen(24)) &&
        ![25,26,27,28,29,30,31,32].some(seen)
    })
    const blocked = people.some(p => p.y+p.h > .97 && p.h > .87 && p.w > .31)
    this.history = this.history.filter(s => time-s.time < 3200)
    this.history.push({ time,obstacle,hidden,blocked,blank })
    // Wait for repeated evidence in the same part of the frame. Retain
    // warnings through brief detector misses while a player passes by.
    const matching = obstacle && this.history.filter(s => s.obstacle &&
      Math.abs(s.obstacle.x+s.obstacle.w/2-obstacle.x-obstacle.w/2) < .16)
    if (this.history.length >= 3 && this.history.slice(-3).every(s => s.blank)) {
      this.warning = 'No clear image. Check the lens and lighting.'
      this.last = time
    } else if (matching?.length >= 2 && time-matching[0].time >= 360 &&
        matching.some(s => s.obstacle.score >= .22)) {
      const chair = matching.some(s => s.obstacle.name === 'chair')
      const area = sides[position(obstacle)]
      const where = area === 'middle' ? 'in the center' : 'on the '+area
      this.warning = (chair ? 'Chair ' : 'Obstacle ') + where + '. Clear the view of players’ feet.'
      this.last = time
    } else if (time-this.last > 3200) {
      this.warning = ''
      if (this.history.length >= 3 && this.history.slice(-3).every(s => s.hidden || s.blocked)) {
        this.warning = 'Legs out of view. Move the camera back or clear the view.'
        this.last = time
      }
    }
    return this.warning
  }
}

// Only one image in flight. If a camera finishes another scan before the
// worker is free, replace the pending frame with its latest observation.
let worker, busy, ready = false, failed = false
const views = new Set(), waiting = new Map()
function dispatch() {
  if (!ready || busy || !waiting.size) return
  const [view,job] = waiting.entries().next().value
  waiting.delete(view)
  busy = { view,job }
  worker.postMessage(job.frame,[job.frame.data.buffer])
}
function shutdown() {
  worker?.terminate()
  worker = busy = null
  ready = false
  waiting.clear()
}
function start() {
  if (worker || failed) return
  function fallback() {
    failed = true
    shutdown()
  }
  try {
    worker = new Worker(new URL('./visibility-worker.js',import.meta.url))
    worker.onerror = worker.onmessageerror = fallback
    worker.onmessage = ({ data }) => {
      if (data.error) return fallback()
      if (data.ready) ready = true
      else if (busy) {
        const { view,job } = busy
        busy = null
        if (view.generation === job.generation) view.report(data.boxes,job)
      }
      dispatch()
    }
  } catch { fallback() }
}

export class Visibility {
  constructor(onWarning,onScene) {
    this.onWarning = onWarning
    this.onScene = onScene
    this.check = new ViewCheck()
    this.generation = 0
    this.next = -Infinity
    this.ctx = document.createElement('canvas').getContext('2d',{willReadFrequently:true})
    views.add(this)
  }

  reset() {
    this.next = -Infinity
    this.generation++
    waiting.delete(this)
    this.check.reset()
    this.onWarning('')
  }

  stop() {
    this.reset()
    views.delete(this)
    if (!views.size) {
      shutdown()
      failed = false
    }
  }

  report(boxes,{ time,poses,blank }) {
    this.onWarning(this.check.check(boxes,poses,time,blank))
    this.onScene?.(boxes.filter(b => b.name === 'person' && b.score >= .3),time)
  }

  update(source,time,poses = []) {
    if (time < this.next) return
    const width = source.videoWidth ?? source.width, height = source.videoHeight ?? source.height
    if (!width || !height || source.readyState < 2) return
    this.next = time+interval
    start()
    const job = { time,poses,generation:this.generation }
    if (failed || !ready) return this.report([],job)
    const scale = Math.min(1,480/Math.max(width,height))
    const { canvas } = this.ctx
    const w = Math.round(width*scale), h = Math.round(height*scale)
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w
      canvas.height = h
    }
    try {
      this.ctx.drawImage(source,0,0,w,h)
      job.frame = this.ctx.getImageData(0,0,w,h)
      // A covered lens can still produce confident object labels.
      // Check a small grid of luminance samples before running inference.
      const pixels = job.frame.data
      let min = Infinity, max = 0
      for (let i=0; i<pixels.length; i+=4*137) {
        const light = pixels[i]+pixels[i+1]*2+pixels[i+2]
        min = Math.min(min,light)
        max = Math.max(max,light)
      }
      if (max-min < 64) {
        waiting.delete(this)
        job.blank = true
        return this.report([],job)
      }
      waiting.set(this,job)
      dispatch()
    } catch { this.report([],job) }
  }
}
