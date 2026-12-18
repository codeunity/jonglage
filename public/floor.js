import { GRAVITY, continuous } from './motion.js'

// The same pixel can be a nearby knee or a distant patch of floor.
// Estimate support only near this ball, at a comparable apparent scale.
// No position in the frame ends play on its own.
const median = values => values.sort((a,b) => a-b)[Math.floor(values.length/2)]
const ratio = (a,b) => Math.min(a,b)/Math.max(a,b)

export class Floor {
  constructor() { this.clear() }

  clear() {
    this.bases = []
    this.landings = []
    this.reset()
  }

  reset() {
    this.samples = []
    this.lastRest = this.lastLoss = this.lastDescent = -Infinity
    this.blind = null
    this.reentry = null
    this.airborne = false
  }

  updateGround(people, time, aspect) {
    this.aspect = aspect
    this.bases = this.bases.filter(p => time-p.time < 1400)
    for (const { id,points,hips,scale } of people) {
      // Use the sole of the supporting leg, even when the other foot is high.
      const feet = points.slice(27).filter(p => p && p.y > hips.y+scale*1.03)
      if (!feet.length) continue
      const bottom = feet.reduce((a,b) => a.y > b.y ? a : b)
      this.bases.push({ id, time, x:bottom.x/aspect, y:bottom.y, scale })
    }
  }

  // A slow rolling ball supplies much better depth references than a
  // blurred ball. Keep several locations, including multiple depths at x.
  remember(ball) {
    this.landings = this.landings.filter(p => Math.abs(p.x-ball.x)*this.aspect > ball.r*this.aspect*3 ||
      ratio(p.r,ball.r) < .85 || Math.abs(p.y-ball.y) > ball.r*this.aspect*2).slice(-31)
    this.landings.push({ x:ball.x, y:ball.y, r:ball.r, time:ball.time })
  }

  height(ball = this.samples.at(-1)) {
    if (!ball) return null
    const radius = ball.r*this.aspect
    let best = Infinity, level = null
    for (const p of this.landings) {
      const dx = Math.abs(p.x-ball.x)/ball.r
      const size = ratio(p.r,ball.r)
      if (dx > 12 || size < .74 || ball.time-p.time > 90000) continue
      const cost = dx/12 + (1-size)*4
      if (cost < best) { best = cost; level = p.y }
    }
    const nearby = this.bases.filter(p => Math.abs(p.time-ball.time) <= 740 &&
      Math.abs(p.x-ball.x)*this.aspect < p.scale*1.85 && p.scale > radius*3.1 && p.scale < radius*14)
    for (const id of new Set(nearby.map(p => p.id))) {
      const group = nearby.filter(p => p.id === id)
      const scale = median(group.map(p => p.scale))
      const dx = Math.abs(ball.x-median(group.map(p => p.x)))*this.aspect
      const cost = .2 + dx/(2*scale) + Math.abs(Math.log(scale/(radius*7))) + (group.length < 2 ? .18 : 0)
      if (cost < best) {
        best = cost
        level = median(group.map(p => p.y))-radius
      }
    }
    return level
  }

  placement(now) {
    const recent = this.samples.filter(s => now-s.time < 620)
    if (recent.length < 5 || now-recent.at(-1).time > 180 ||
        recent.at(-1).time-recent[0].time < 330) return null
    const p = recent.at(-1)
    return recent.every(s => Math.hypot((s.x-p.x)*this.aspect,s.y-p.y) < p.r*this.aspect*.68) ? p : null
  }

  observe(ball, now, aspect = 1) {
    this.aspect = aspect
    const last = this.samples.at(-1)
    if (!ball || ball.confidence < .42) {
      // An occlusion alone is common. Only consider an exit following a
      // measured descent all the way to support or the bottom image edge.
      if (!last || !this.airborne || now-last.time < 155 || now-last.time > 850 ||
          this.lastLoss === last.time) return null
      const prior = this.samples.filter(p => p.time < last.time && last.time-p.time < 420)
      const r = last.r*aspect
      // Slow cameras can deliver the endpoint twice. Measure the final
      // approach over real motion, without extrapolating across a long gap.
      const prev = prior.findLast(p => last.time-p.time <= 215 && last.y-p.y > .45*r)
      const edge = last.y > 1-r*2.7
      const level = this.height(last)
      if (now-last.time > 430) {
        // A foreground desk can hide the last part of a steep descent.
        // Only infer a loss after a sustained absence, with two successive
        // downward steps at consistent scale and a short path to the edge.
        const a = prior.at(-2), b = prior.at(-1)
        // A ball falling straight past the lens grows rapidly. The final
        // usable centre can still be well above the bottom edge. Require
        // two successive increases in size, an accelerating descent and
        // enough speed to leave the frame within one more camera interval.
        if (now-last.time >= 600 && a && last.time-a.time <= 260 && r > .09 &&
            last.y > .58 && last.y-a.y > 3.5*r && b.y-a.y > r*.75 &&
            last.y-b.y > 2*r && b.r > 1.15*a.r && last.r > 1.15*b.r &&
            [a,b,last].every(p => p.confidence >= .6) &&
            last.y+r+130*(last.y-b.y)/(last.time-b.time) >= 1) {
          this.lastLoss = last.time
          return { time:last.time, lost:true, obscured:true }
        }
        if (now-last.time < 600 || !a || last.y < .75 || last.time-a.time > 240 ||
            b.y-a.y < r || last.y-b.y < r || last.y-a.y < 5*r ||
            [a,b,last].some(p => p.confidence < .65 || ratio(p.r,last.r) < .75)) return null
        const speed = (last.y-a.y)/(last.time-a.time)
        if (last.y+speed*190 < (level ?? 1)-r) return null
        this.lastLoss = last.time
        return { time:last.time, lost:true, obscured:true }
      }
      if (this.blind && last.time-this.blind.time < 170 && this.samples.length >= 2 &&
          last.confidence > .55 && level !== null && Math.abs(last.y-level) < 1.3*r) {
        this.lastLoss = last.time
        return { time:last.time, lost:true, hidden:true }
      }
      if (prior.length < 2 || !prev) return null
      const descent = edge ? this.samples.filter(s => last.time-s.time < 620) : prior
      if (last.y-Math.min(...descent.map(s => s.y)) < 3*r) return null
      if (!edge && (level === null || last.y < level-Math.min(r*2,last.y-prev.y))) {
        // A fast approach in a low phone view can end with one clipped,
        // smaller sample. Two observations reaching their *own* support
        // estimates, followed by loss, are stronger than that last size.
        const prevLevel = this.height(prev), radius = prev.r*aspect
        if (level != null && prevLevel != null && last.y >= level-2.5*r &&
            Math.abs(prevLevel-prev.y) < 1.5*radius && last.time-prev.time >= 60 &&
            last.confidence > .55 && prev.confidence >= .65 && ratio(last.r,prev.r) > .5 &&
            prior.some(p => prev.time-p.time <= 180 && prev.y-p.y > 4*radius &&
              ratio(prev.r,p.r) >= .7 && p.confidence >= .6)) {
          this.lastLoss = last.time
          return { time:last.time, lost:true }
        }
        // A fast descending ball can cross support between two sparse
        // samples. Check that extrapolated travel *and* the slowing of the
        // observed path agree, then require a loss, not an upward kick.
        if (level === null || last.y < level-5.5*r || last.time-prev.time < 125) return null
        const before = prior.findLast(p => p.time <= prev.time-65 && prev.time-p.time <= 170)
        if (!before) return null
        const dt = last.time-prev.time
        const expected = prev.y+(prev.y-before.y)*dt/(prev.time-before.time) +
          .5*r*GRAVITY*dt*(last.time-before.time)
        if (expected < level || expected-last.y < 3*r) return null
      }
      this.lastLoss = last.time
      return { time:last.time, lost:true }
    }
    const p = { ...ball, time:now }
    this.samples = this.samples.filter(s => now-s.time <= 1450)
    if (last && now-last.time > 175 && now-last.time <= 275 && !continuous(last,p,aspect)) {
      // A low stationary patch acquired after a gap must not inherit
      // the previous target's descent or train the floor from that jump.
      this.samples = []
      this.blind = this.reentry = null
    }
    if (last && now-last.time > 275) {
      // A descent may pass behind a player before the ball is briefly
      // visible again by the planted feet. Require a second low sighting
      // and subsequent loss before declaring a hidden landing.
      const r = p.r*aspect
      this.reentry = this.airborne && last.time-this.lastDescent<=120 && now-last.time<2200 &&
        p.y-last.y>5*r && ratio(p.r,last.r)>.55 && Math.abs(last.x-p.x)<16*Math.max(last.r,p.r)
        ? p : null
      this.blind = now-last.time < 650 && last.time-this.lastDescent <= 100 &&
        p.y-last.y > 5*r && Math.abs(last.x-p.x) < 14*p.r &&
        Math.abs(p.y-(this.height(p) ?? -1)) < 1.3*r ? p : null
      this.samples = []
    }
    this.samples.push(p)
    const r = p.r*aspect
    const fall = p.y-Math.min(...this.samples.map(s => s.y))
    if (fall > 3*r) this.airborne = true

    // A player's legs can hide the actual impact. Look for measured
    // roll-out or a shallow, dying hop when the ball comes back. An
    // isolated low sighting or a kick that immediately rises cannot qualify.
    const first=this.reentry
    if (first && now-first.time<=500 && this.samples.length>=3 && now-this.lastRest>=500) {
      const base=this.samples.slice(0,-1).find(q=>{
        const dt=now-q.time
        if (dt<145 || dt>320 || q.confidence<.55 || p.confidence<.55 ||
            ratio(q.r,p.r)<.55 || Math.abs(q.y-p.y)>r*.8) return false
        const support=this.height(q)
        const near=support==null ? q.y>=1-2.5*q.r*aspect : Math.abs(q.y-support)<1.5*q.r*aspect
        const rolled=Math.abs(q.x-p.x)>1.35*Math.max(p.r,q.r) && q.y-first.y>2.2*r
        const hop=this.samples.length>=5 && this.samples.some(s=>s.time<q.time &&
          Math.min(first.y,q.y)-s.y>1.5*r)
        return near && (rolled || hop) && this.samples.every(s=>s.time<q.time || Math.abs(s.y-p.y)<r)
      })
      if (base) {
        this.lastRest=now
        this.reentry=null
        return {time:base.time,resting:true,hidden:true}
      }
    }

    // A rolling ball can travel sideways and change depth. Look at its
    // vertical speed over time, including after a long gap behind furniture.
    const recent = this.samples.filter(s => now-s.time <= 420)
    if (recent.length >= 3 && p.y-Math.min(...recent.map(s => s.y)) > 3*r) this.lastDescent = now
    if (recent.length < 4 || now-recent[0].time < 220 || now-this.lastRest < 500) return null
    const level = this.height(p)
    const settled = recent.filter(s => now-s.time <= 180)
    if (level !== null && Math.abs(level-p.y) < r*.72 && fall > 3*r &&
        settled.length >= 4 && now-settled[0].time >= 140 &&
        settled.every(s => Math.abs(s.y-p.y) < r*.54)) {
      this.lastRest = now
      return { time:settled[0].time, resting:true }
    }
    const tail = recent.filter(s => now-s.time <= 330)
    if (tail.length < 3 || now-tail[0].time < 205 ||
        tail.some(s => Math.abs(s.y-p.y) > .84*r || ratio(s.r,p.r) < .68)) return null
    const rolling = Math.abs(p.x-tail[0].x) > p.r*1.8
    // A catch or the top of a very shallow pass can also appear motionless
    // for several frames. Never train the floor on those pixels. Without
    // nearby feet, look for a roll or a clear descent ending abruptly.
    const approach = this.samples.filter(s => s.time < tail[0].time && tail[0].time-s.time <= 180)
    const stopped = approach.length >= 2 && tail[0].y-Math.min(...approach.map(s => s.y)) > 3.5*r
    if (level === null) {
      if (p.y < .57 || (!rolling && !(stopped && fall > 4*r))) return null
    } else if (p.y < level-2*r) return null
    this.remember({ ...p, r:median(tail.map(s => s.r)), y:median(tail.map(s => s.y)) })
    // A previous landing can teach us the height of a blue shoe. Its
    // reappearance alone is neither a fresh descent nor a rolling ball.
    if (!this.airborne || (!rolling && fall <= 3*r)) return null
    this.lastRest = now
    return { time:tail[0].time, resting:true }
  }
}
