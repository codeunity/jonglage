import { continuous } from './motion.js'

const timeout = 3000
const travel = (a,b,aspect) => Math.hypot(a.x-b.x,(a.y-b.y)/aspect)/Math.max(a.r,b.r)

// Use measured positions in one camera at a time. Three distinct points
// keep a frozen blue patch or an isolated jump and return from buying time.
function motion(view, since) {
  const { aspect, frameTime } = view
  let first, middle, previous, last = -Infinity, entering = false
  for (const p of view.path) {
    if (p.time < since || p.time > frameTime || frameTime-p.time > 1000) continue
    if (!(p.confidence >= .45 && p.r > 0) || p.estimated || p.projected || p.ballEstimated) {
      previous = null
      continue
    }
    if (!previous || p.break || p.time <= previous.time || !continuous(previous,p,aspect) || p.time-first.time > 420) {
      first = p
      middle = null
    } else if (travel(p,first,aspect) > .5) {
      if (!middle) middle = p
      else if (p.time-first.time >= 40 && travel(p,middle,aspect) > .5 &&
          travel(p,first,aspect) > 1 && p.confidence >= .55) {
        last = p.time
        first = middle
        middle = p
      }
      // Only a new track gets grace. A single glitch in a long series
      // of identical coordinates must not move the deadline.
      if (first.break && p.time-first.time <= 175 && frameTime-p.time <= 170 &&
          p.confidence >= .55 && travel(p,previous,aspect) > .7) entering = true
    }
    previous = p
  }
  return { last, entering }
}

export class BallLoss {
  constructor() { this.reset(0) }

  // Automatic tosses have a confirmed launch. A manual start or Undo
  // needs fresh motion before it can ever time out.
  reset(time, acquired = false) {
    this.start = this.seen = this.frame = time
    this.acquired = acquired
    this.gap = 0
    this.paused = false
  }

  get remaining() {
    return this.acquired && !this.paused ? Math.max(0,timeout-this.gap) : null
  }

  update(views, now) {
    let frame = -Infinity, seen = this.seen, entering = false
    for (const view of views.values()) {
      const t = view.frameTime
      if (!(t >= this.start && t >= now-650 && t <= now+180)) continue
      frame = Math.max(frame,Math.min(t,now))
      const sample = motion(view,this.start)
      seen = Math.max(seen,sample.last)
      entering ||= sample.entering && now-t <= 180
    }
    // Measure elapsed time on the newest capture clock. No incoming
    // frames means a connection problem, not evidence that the ball left.
    if (frame === -Infinity) {
      this.paused = true
      return false
    }
    if (seen > this.seen) {
      this.acquired = true
      this.seen = seen
      this.gap = Math.max(0,frame-seen)
    } else if (this.acquired && !this.paused) this.gap += Math.max(0,frame-this.frame)
    this.frame = Math.max(this.frame,frame)
    this.paused = false
    // Allow one more observation for a plausible return at the deadline.
    if (this.gap < timeout || (entering && this.gap < timeout+200)) return false
    this.reset(frame)
    return true
  }
}
