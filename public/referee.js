import { Floor } from './floor.js'
import { tossTime } from './vision.js'
import { bodies, nearestContact, differentPlayer, playerInReach, liftedLeg } from './contact.js'
import { nearest, hiddenImpact, reversal, rebound } from './motion.js'

const MERGE_MS = 165
const DECISION_MS = 290
const MAX_WAIT_MS = 475

function nearestBox(list,x,scale) {
  let nearest = null, distance = Infinity
  for (const p of list) {
    const dx = Math.abs(p.x-x)
    if (dx < distance && dx < Math.max(p.scale,scale)*1.12) {
      nearest = p
      distance = dx
    }
  }
  return nearest
}

class View {
  constructor() {
    this.floor = new Floor()
    this.poses = []
    this.frameTime = this.seen = -Infinity
    this.people = []
    this.nextPerson = 0
    this.aspect = 1
  }

  resize(width, height, epoch) {
    if (this.width === width && this.height === height && this.epoch === epoch) return false
    this.width = width
    this.height = height
    this.epoch = epoch
    this.aspect = width/height
    this.poses = []
    this.people = []
    this.floor.clear()
    this.landing = null
    this.frameTime = this.seen = -Infinity
    this.reset()
    return true
  }

  reset() {
    this.floor.reset()
    this.path = []
    this.lastBridge = this.lastTurn = this.handCheck = this.lastTop = -Infinity
  }

  pose(players, time) {
    if (this.poses.length && this.poses.at(-1).time >= time) return
    this.poses = this.poses.filter(p => p.time > time-1700)
    const people = bodies(players, this.aspect, time)
    this.poses.push({ people, time })
    this.floor.updateGround(people,time,this.aspect)
  }

  // A full skeleton often disappears when furniture covers a player's
  // legs. Keep a separate, short-lived track for visible upper bodies.
  // Box IDs are local to this camera and never assert a specific body part.
  scene(boxes,time) {
    this.people = this.people.filter(p => time-p.time < 1700)
    const used = new Set()
    for (const b of boxes) {
      if (b.h < .075 || b.w < .027 || b.score < .3) continue
      const x = (b.x+b.w/2)*this.aspect
      const span = Math.max(.045,Math.min(.33,Math.max(b.w*this.aspect*.68,b.h*.3)))
      const old = nearestBox(this.people.filter(t => !used.has(t)),x,span)
      const track = old ?? { id:--this.nextPerson, hits:0 }
      if (!old) this.people.push(track)
      used.add(track)
      Object.assign(track,{ x,scale:span,top:b.y,time,hits:track.hits+1 })
    }
  }

  visiblePlayer(ball) {
    const x = ball.x*this.aspect, radius = ball.r*this.aspect
    const people = this.people.filter(p => Math.abs(p.time-ball.time) < 1250 &&
      p.hits >= 2 && ball.y > p.top-.08 && ball.y < p.top+Math.max(p.scale*4.4,radius*27) &&
      Math.abs(p.x-x) < Math.max(p.scale*1.65,radius*10.5))
    people.sort((a,b) => Math.abs(a.x-x)-Math.abs(b.x-x))
    const [first,second] = people
    if (!first || (second && Math.abs(second.x-x)-Math.abs(first.x-x) < radius*1.5)) return null
    const pose = this.at(ball.time).find(p => Math.abs(p.hips.x-first.x) < p.scale*.8)
    return { id:pose?.id ?? first.id, hips:pose?.hips ?? {x:first.x,y:first.top+first.scale*1.6},
      shirt:pose?.shirt, time:ball.time, scale:pose?.scale ?? first.scale,
      distance:1.35, part:'player', strength:.42 }
  }

  at(time) {
    return this.poseAt(time)?.people ?? []
  }

  poseAt(time) {
    const pose = nearest(this.poses,time,230)
    if (!pose) return null
    // Keep an individual through a one-frame occlusion, even if the
    // detector still saw other players in that frame.
    const nearby = this.poses.filter(p => p !== pose && Math.abs(p.time-time) < 185)
    if (!nearby.length) return pose
    const people = pose.people.slice()
    for (const other of nearby.sort((a,b) => Math.abs(a.time-time)-Math.abs(b.time-time))) {
      for (const player of other.people) {
        if (!people.some(p => p.id === player.id)) people.push(player)
      }
    }
    return { time:pose.time, people }
  }

  contact(time, impact = false, point = null) {
    const p = point ?? nearest(this.path, time, 85)
    if (!p) return null
    let pose = this.poseAt(p.time)
    if (!pose && !impact) return null
    let match = pose && nearestContact(pose.people, p, this.aspect)
    if (impact && (!match || match.distance > .75 || match.part === 'hand')) {
      for (const candidate of this.poses) {
        const dt = Math.abs(candidate.time-p.time)
        if (dt > 185) continue
        const alternative = nearestContact(candidate.people,p,this.aspect)
        if (!alternative || alternative.part === 'hand') continue
        const leg = ['foot','leg'].includes(alternative.part)
        if (!match || alternative.distance + dt/360 < match.distance ||
            (leg && match.part === 'hand' && alternative.distance <= 1.12)) {
          match = alternative
          pose = candidate
        }
      }
    }
    // The true impact often lies between two video frames, particularly
    // with a fast knee or foot. Bound the missing travel to half a frame.
    const index = this.path.indexOf(p)
    const before = this.path[index-1], after = this.path[index+1]
    if (index >= 1 && pose && (!match || match.distance > .75) && before && after && !p.break && !after.break &&
        before.y < p.y && after.y < p.y) {
      const gap = Math.min(.04,.5*Math.min(p.y-before.y,p.y-after.y))
      const closer = nearestContact(pose.people,{...p, y:p.y+gap},this.aspect)
      if (closer && (!match || closer.distance+.1 < match.distance)) match = closer
    }
    if (!match || match.distance > 1.38) {
      if (!impact) return null
      const reach = playerInReach(this.poses,p,this.aspect)
      return reach ?? this.visiblePlayer(p)
    }
    if (impact && match.part === 'hand' && liftedLeg(this.poses,p,this.aspect)) match.part = 'leg'
    match.strength *= 1 - Math.abs((match.poseTime ?? pose.time)-p.time)/420
    match.strength *= 1 - Math.abs(p.time-time)/200
    return match
  }

  movingAt(time) {
    const p = nearest(this.path,time,85)
    return p && this.path.some(q => Math.abs(q.time-time) < 150 &&
      Math.hypot((q.x-p.x)*this.aspect,q.y-p.y) > p.r*this.aspect)
  }

  held(time) {
    const p = nearest(this.path,time,85)
    if (!p) return false
    const before = nearest(this.path,time-140,90)
    const after = nearest(this.path,time+225,110)
    if (!after) return !!before && before.y < p.y
    if (before && before.y > p.y+.04 && after.y > p.y+.01) return false
    if (before && before.y > p.y+.04 && this.path.some(q =>
        q.time > time && q.time <= after.time && q.y < p.y-.014)) return false
    const separation = Math.hypot((after.x-p.x)*this.aspect,after.y-p.y)
    // A ball that passes a wrist in projection continues on its way.
    // A catch either stops it or carries it along with that wrist.
    if (separation < Math.max(.048,p.r*this.aspect*2)) return true
    const contact = this.contact(after.time)
    return contact?.part === 'hand' && contact.distance < .94 && !contact.ambiguous
  }

  // A soft ball can bounce for more than a second. Avoid starting another
  // round on a smaller hop from the same landing unless it settled first.
  residualBounce(start,now) {
    const landing = this.landing
    if (!landing || now-landing.time > 1900 || start-landing.time > 1150) return false
    const launch = nearest(this.path,start,90)
    if (!launch || Math.abs(launch.x-landing.x) > launch.r*7) return false
    const r = launch.r*this.aspect
    const settled = this.path.filter(p => p.time <= start && start-p.time < 350)
    if (settled.length >= 3 && start-settled[0].time > 150 &&
        settled.every(p => Math.abs(p.y-launch.y) < r*.7)) return false
    const rise = launch.y-Math.min(...this.path.filter(p => p.time >= start).map(p => p.y))
    return Math.abs(launch.y-landing.y) < 3.5*r && rise < Math.min(landing.fall*.6,7*r)
  }

  recovery() {
    const bridge = hiddenImpact(this.path,this.aspect)
    if (bridge && bridge.time-this.lastBridge > MERGE_MS &&
        (!bridge.lateral || this.contact(bridge.time,true,bridge.point))) {
      this.lastBridge = bridge.time
      return bridge
    }
    return reversal(this.path,this.aspect)
  }

  highReturn() {
    const c=this.path.at(-1), b=this.path.at(-2), exit=this.path.at(-3), prior=this.path.at(-4)
    if (!prior || c.time-this.lastTop < 550) return null
    // Only extrapolate a rapid exit through the actual image edge.
    const r = (b.r+exit.r)*this.aspect/2
    if (b.time-exit.time > 480 || b.time-exit.time < 125 ||
        Math.max(b.y,exit.y) > 4*r || Math.min(b.y,exit.y) > 2.5*r ||
        Math.abs(exit.x-b.x)*this.aspect > 15*r) return null
    if (c.y-b.y < 2*r || prior.y-exit.y < 2*r || exit.time-prior.time > 165 ||
        c.time-b.time > 165) return null
    this.lastTop = c.time
    return { kind:'ceiling', time:(exit.time+b.time)/2, launch:prior.time }
  }

  rebound(time, point = null) {
    const p = point ?? nearest(this.path,time,65)
    return p && rebound(this.path,p,this.aspect,this.floor.height(p))
  }

  stillFlying(time) {
    const later = this.path.filter(p => p.time > time+25 && p.time < time+340)
    if (later.length < 2) return false
    const last = later.at(-1), r = last.r*this.aspect
    return later[0].y-last.y > 2.45*r && later.at(-1).time-later[0].time > 45
  }

  // Distinguish an abrupt change of direction from the smooth top of a
  // free-flight arc. A side deflection also needs a nearby body at impact.
  turn() {
    const samples = this.path
    const c = samples.at(-1)
    if (samples.length < 5 || c.time - this.lastTurn < 165) return null
    const b = nearest(samples, c.time-75, 43)
    if (!b) return null
    const a = nearest(samples, b.time-75, 43)
    if (!a || samples.some(s => s.time > a.time && s.time <= c.time && s.break)) return null
    const dx = (b.x-a.x)*this.aspect, dy = b.y-a.y
    const ex = (c.x-b.x)*this.aspect, ey = c.y-b.y
    const before = Math.hypot(dx,dy), after = Math.hypot(ex,ey)
    const r = b.r*this.aspect
    const minimum = 1.35*r
    // A soft header can reverse horizontal motion with only one frame of
    // upward travel. A nearby player still has to confirm this deflection.
    const lateral = dx*ex < 0 && Math.abs(ex-dx) > minimum*1.45
    if (before < minimum || after < minimum*(lateral ? .5 : .78)) return null
    const sharpTop = dy < -minimum && ey > minimum*.75 &&
      Math.min(-dy/(b.time-a.time),ey/(c.time-b.time)) > r*.021
    if (sharpTop) {
      const people = this.at(b.time)
      const overhead = people.length && people.every(p => b.y < p.shoulders.y-p.scale*.9)
      if (overhead || b.y < 5*r) {
        this.lastTurn = c.time
        return { kind:'ceiling', time:b.time }
      }
    }
    // A downward hand swat can resemble an apex. Check for the hand at
    // decision time, with the same latency allowance as a regular hit.
    if (sharpTop && Math.abs(ex-dx) < minimum) {
      this.lastTurn = c.time
      return { kind:'swat', time:b.time }
    }
    // Vertical reversals come from the arc detector. A smooth apex can
    // also reverse the vertical component without any contact.
    if ((dy > 0 && ey < 0) || (dy < 0 && ey > 0 && !lateral)) return null
    if ((dx*ex + dy*ey)/(before*after) > .34) return null
    this.lastTurn = c.time
    return { kind:'turn', time:b.time }
  }

  // A catch need not produce a rebound. Examine the ball again a moment
  // later, when the pose result for the time of contact should be available.
  catchTime(now) {
    if (!this.path.length || now-this.handCheck < 40) return null
    this.handCheck = now
    const p = nearest(this.path, now-145, 75)
    if (!p || now-p.time < 100 || p.hit) return null
    const earlier = nearest(this.path, p.time-110, 64)
    if (!earlier || p.break || Math.hypot((p.x-earlier.x)*this.aspect,p.y-earlier.y) < .043) return null
    const hand = this.contact(p.time)
    if (hand?.part !== 'hand' || hand.distance > 1 || hand.ambiguous) return null
    const last = this.path.at(-1)
    if (now-last.time >= 100 && last.time-p.time <= 65) return p.time
    if (last.time-p.time < 85) return null
    const next = this.contact(last.time)
    if (next?.part === 'hand' && next.id === hand.id && next.distance < 1.05) return p.time
    return null
  }
}

export class Referee {
  constructor(onEvent) {
    this.views = new Map()
    this.onEvent = onEvent
    this.team = true
    this.reset('ready', 0)
  }

  add(id) {
    const view = new View()
    view.reset()
    this.views.set(id, view)
    return view
  }

  remove(id) {
    const view = this.views.get(id)
    this.invalidate(view)
    this.views.delete(id)
  }

  invalidate(view) {
    for (const group of this.pending) group.signals = group.signals.filter(s => s.view !== view)
    this.pending = this.pending.filter(g => g.signals.length)
    this.lastPlayer.delete(view)
  }

  reset(phase, earliest) {
    this.phase = phase
    this.earliest = earliest
    this.pending = []
    this.lastPlayer = new Map()
    this.lastDecision = this.lastCeiling = -Infinity
    for (const view of this.views.values()) {
      if (phase !== 'waiting') view.landing = null
      view.reset()
    }
  }

  observe(id, result, time) {
    const view = this.views.get(id)
    if (!view || time <= view.frameTime) return
    view.frameTime = time
    if (time < this.earliest) return
    const drop = view.floor.observe(result, time, view.aspect)
    if (result) {
      view.path = view.path.filter(p => time-p.time < 1650)
      view.path.push({ ...result, time, break:time-view.seen > 175 })
      view.seen = time
    }
    const high = result && view.highReturn()
    let hit = null
    if (result?.hit) {
      const bottom = view.path.filter(p => time-p.time <= 275).reduce((a,b) => a.y > b.y ? a : b)
      const eventTime = result.hitTime != null && result.hitTime <= time && result.hitTime >= time-350 ?
        result.hitTime : bottom.time
      hit = { kind:'hit', time:eventTime }
    } else if (result) hit = view.recovery()

    if (this.phase === 'waiting' && result) {
      const toss = high?.launch ?? tossTime(view.floor.samples,this.earliest,view.aspect)
      // A low foot lift can turn into a kick between successive frames.
      // Keep that first contact even if the opening toss was partly hidden.
      const start = toss ?? (hit && this.openingArc(view,hit))
      if (start == null || view.residualBounce(start,time)) return
      // A stale preview or a stationary lookalike elsewhere cannot veto
      // an observed kick on the tracked launch arc.
      for (const other of this.views.values()) {
        if (hit && view.contact(hit.time,true,hit.point)?.distance < 1.1) break
        if (other === view) continue
        const fixed = other.floor.placement(time)
        const height = fixed && other.floor.height(fixed)
        if (fixed && height != null && Math.abs(fixed.y-height) < fixed.r*other.aspect*1.5) return
      }
      this.phase = 'live'
      // The first descent may be hidden completely. A later rolling or
      // resting ball in this same view still belongs to this launch.
      view.floor.airborne = true
      this.earliest = Math.max(start,hit?.time ?? time-(high ? 500 : 195))
      this.onEvent({ kind:'toss', time:start })
    }
    if (this.phase !== 'live') return
    if (drop) this.queue(view, { ...drop, kind:'floor' })
    if (hit) this.queue(view,hit)
    const turn = result && (high || view.turn())
    if (turn) this.queue(view, turn)
    const hand = view.catchTime(time)
    if (hand !== null) this.queue(view, { kind:'catch', time:hand })
  }

  openingArc(view,hit) {
    const p = hit.point ?? nearest(view.path,hit.time,70)
    if (!p) return null
    const before = view.path.filter(q => q.time < p.time && q.time > p.time-550)
    if (before.length < 2) return null
    const top = before.reduce((a,b) => a.y < b.y ? a : b)
    const r = p.r*view.aspect, rise = p.y-view.path.at(-1).y
    if (p.y-top.y < (hit.short ? .56 : 1.33)*r || rise < 1.55*r || p.time-top.time > 510) return null
    const launch = view.path.find(q => q.time < top.time && top.time-q.time < 620 && q.y-top.y > 2.4*r)
    if (launch) return launch.time
    if (p.y-top.y > 4*r && rise > 3*r && (hit.turn || view.contact(p.time,true,p))) return top.time
    return null
  }

  queue(view, signal) {
    if (signal.time < this.earliest) return
    const ending = signal.kind === 'floor' || signal.kind === 'catch'
    if (signal.time - this.lastDecision < MERGE_MS && !ending) return
    if (signal.time < this.lastDecision-170) return
    let group = nearest(this.pending, signal.time, MERGE_MS)
    if (!group) {
      group = { time:signal.time, signals:[] }
      this.pending.push(group)
      this.pending.sort((a,b) => a.time-b.time)
    }
    if (!group.signals.some(s => s.view === view && s.kind === signal.kind)) {
      group.signals.push({ ...signal, view })
    }
  }

  flush(now) {
    while (this.phase === 'live' && this.pending.length) {
      const group = this.pending[0]
      // A wrist or a side deflection may precede the measured bottom.
      // Delay from the latest impact so its departure is observable.
      const impact = group.signals.find(s => s.kind === 'hit')
      const at = impact?.time ?? group.time
      const age = now-Math.max(at,group.time)
      if (age < DECISION_MS) break
      // Give a phone time to deliver the departure, but never block on a
      // disconnected camera. All times are frame capture times.
      if (age < MAX_WAIT_MS && [...this.views.values()].some(view => {
        if (now-view.frameTime >= 285 || view.seen < at-380) return false
        if (view.movingAt(at) && view.frameTime < at+195) return true
        // A second view can briefly lose the ball around contact. Leave
        // time for two re-entry samples to resolve that occlusion.
        const recent = view.path.filter(p => p.time > at-360 && p.time < at)
        if (recent.length < 2 || recent.at(-1).y-recent[0].y < recent[0].r*view.aspect) return false
        const occluded = (impact && view.frameTime-view.seen > 175) || !nearest(view.path,at,95) ||
          view.path.some(p => p.break && p.time >= at-85 && p.time <= at+330)
        return occluded && view.frameTime < at+365
      })) break
      this.pending.shift()
      this.decide({ time:at, signals:group.signals })
    }
  }

  decide({ time, signals }) {
    const has = kind => signals.some(s => s.kind === kind)
    const hits = signals.filter(s => s.kind === 'hit')
    const contacts = new Map()
    for (const view of this.views.values()) {
      const own = hits.find(s => s.view === view) ?? signals.find(s => s.view === view && s.kind !== 'floor')
      if (!own && !view.movingAt(time)) continue
      const contact = view.contact(own?.time ?? time,has('hit') || has('turn'),own?.point)
      if (contact && contact.distance <= 1.38) {
        if (!own) {
          contact.support = true
          // A person next to the flight path in projection is poor evidence
          // of a touch. Only use direct limb observations to help a peer.
          if (contact.distance > 1.1) continue
          contact.strength *= .45
        }
        contacts.set(view,contact)
      }
    }
    const ranked = [...contacts.values()].sort((a,b) => b.strength-a.strength)
    const best = ranked[0]
    const hand = [...contacts].find(([view,c]) => {
      if (c.part !== 'hand' || c.ambiguous) return false
      if (has('catch') && time-this.lastDecision >= 260 && c.distance < 1.05 && view.held(time)) return true
      const swat = has('swat') || has('turn') || has('ceiling')
      if (!swat && !has('hit')) return false
      const hips = view.at(time).find(p => p.id === c.id)?.hips
      const p = nearest(view.path,time,85)
      const low = hips && p && p.y > hips.y-.08
      return c.distance < (low ? .46 : .91)
    })?.[1]
    const handTouch = hand && hand.strength >= best.strength*.64
    const rebounds = hits.map(s => s.view.rebound(s.time,s.point)).filter(Boolean)
    const floor = signals.find(s => s.resting) ?? signals.find(s => s.kind === 'floor')
    const lifted = hits.some(s => {
      const p = s.point ?? nearest(s.view.path,s.time,80)
      return p && liftedLeg(s.view.poses,p,s.view.aspect)
    })
    const save = hits.some(s => s.turn) || rebounds.some(r => r.saved || r.turned) ||
      (lifted && rebounds.some(r => r.rise > r.r*1.8 && !r.grounded))
    const continued = floor && [...this.views.values()].some(v =>
      (v !== floor.view || floor.lost) && v.stillFlying(floor.time))
    const low = !best || ['foot','leg','player'].includes(best.part)
    const grounded = (floor && !continued && (floor.resting || !save)) ||
      (!save && low && rebounds.some(r => r.weak || (r.grounded && r.fall > 2*r.r)))
    if (handTouch || grounded) {
      this.phase = 'waiting'
      const end = handTouch ? time : floor?.time ?? time
      for (const v of this.views.values()) {
        const p = nearest(v.path,end,120)
        const fall = p && p.y-Math.min(...v.path.filter(q => q.time <= p.time && q.time > end-550).map(q => q.y))
        v.landing = !handTouch && p && fall > 3*p.r*v.aspect ? { ...p,fall } : null
      }
      this.onEvent({ kind:handTouch ? 'hand' : 'floor', time:end })
      return
    }
    if (time-this.lastDecision < MERGE_MS) return
    if (has('ceiling') && time-this.lastCeiling > 550 && !has('hit') &&
        (!best || !['head','face'].includes(best.part))) {
      this.lastCeiling = time
      this.onEvent({ kind:'ceiling', time })
      return
    }
    // Do not count tiny echoes from a late auxiliary feed during an
    // uninterrupted flight observed from another angle.
    if (hits.length === 1 && rebounds.length && rebounds[0].fall < rebounds[0].r*2 &&
        (!best || best.distance > 1.1 || best.support) &&
        [...this.views.values()].some(v => v !== hits[0].view && v.stillFlying(time-70))) return
    const deflected = has('turn') && best && best.distance < 1.1
    if (!hits.length && !deflected) return
    const clear = new Map([...contacts].filter(([,c]) => !c.ambiguous))
    // Where a chair blocks a player completely, retain the position of a
    // verified impact. Never compare positions across different cameras.
    for (const s of hits) {
      const p = s.point ?? nearest(s.view.path,s.time,80)
      if (!p) continue
      const c = contacts.get(s.view)
      if (c) c.ball = p
      else if (!ranked.some(c => c.ambiguous) && (s.turn || rebounds.some(r => r.rise > 2*r.r && r.fall > r.r))) {
        clear.set(s.view,{ id:null, ball:p, time:s.time, strength:.3 })
      }
    }
    const change = this.team ? this.changed(clear) : true
    const kind = change === null ? 'unknown' : change ? 'count' : 'repeat'
    // An unresolved observation must not suppress a late, identifiable
    // contact from another view. It has not changed either score or owner.
    if (change !== null) this.lastDecision = time
    if (change) this.lastPlayer = clear
    else if (change === false) {
      for (const [view,c] of clear) {
        if (c.id != null && (!c.support || !this.lastPlayer.has(view))) this.lastPlayer.set(view,c)
      }
    }
    const effect = ['face','groin'].includes(best?.part) && !best.ambiguous && best.distance < 1.06 ? best.part : null
    this.onEvent({ kind, time, effect, part:best?.part === 'hand' ? 'player' : best?.part })
  }

  changed(clear) {
    if (!this.lastPlayer.size) return clear.size ? true : null
    const known = map => new Map([...map].filter(([,c]) => c.id != null))
    const previous = known(this.lastPlayer), current = known(clear)
    if (previous.size && current.size) {
      const change = differentPlayer(previous,current)
      if (change !== null) return change
    }
    for (const [view,c] of clear) {
      const prior = this.lastPlayer.get(view)
      if (!prior?.ball || !c.ball || c.time-prior.time > 2300) continue
      const body = c.id == null ? prior : c
      const other = body === c ? prior : c
      const player = view.at(other.time).find(p => p.id === body.id) ?? body
      const radius = Math.max(prior.ball.r,c.ball.r)
      const separation = Math.abs(prior.ball.x-c.ball.x)/radius
      if (player.hips) {
        const reach = Math.abs(other.ball.x*view.aspect-player.hips.x)/player.scale
        if (reach > 1.55 && separation > 6) return true
      } else if (separation > 14) return true
    }
    return null
  }
}
