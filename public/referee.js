import { Floor } from './floor.js'
import { tossTime } from './vision.js'
import { bodies, nearestContact, differentPlayer, playerInReach, liftedLeg,
  raisedContact, measuredContact, swingingFoot, activeKick, outsideReach } from './contact.js'
import { GRAVITY, nearest, continuous, hiddenImpact, returningImpact, reversal, rebound, overheadImpact, risingEntry, descendingExit } from './motion.js'

const MERGE_MS = 205
const DECISION_MS = 290
const MAX_WAIT_MS = 475
const unit = value => Math.max(0, Math.min(1,value))

// Independent evidence strengths, not calibrated class probabilities. A
// rejected candidate still gets a reading, useful for camera placement.
function detection(kind,time,views,evidence,scores = {}) {
  return { kind,time,views,evidence,scores:{touch:0,hand:0,groin:0,face:0,floor:0,ceiling:0,...scores} }
}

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
  constructor(ref) {
    this.ref = ref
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
    this.incoming = -Infinity
    this.lastImpact = null
    this.openingHit = null
    this.lastBridge = this.lastTurn = this.handCheck = this.lastTop = -Infinity
  }

  pose(players, time) {
    if (this.poses.length && this.poses.at(-1).time >= time) return
    this.ref.trace?.input(this,'pose',time,players)
    this.poses = this.poses.filter(p => p.time > time-1700)
    const people = bodies(players, this.aspect, time)
    this.poses.push({ people, time })
    this.floor.updateGround(people,time,this.aspect)
  }

  // A full skeleton often disappears when furniture covers a player's
  // legs. Keep a separate, short-lived track for visible upper bodies.
  // Box IDs are local to this camera and never assert a specific body part.
  scene(boxes,time) {
    this.ref.trace?.input(this,'scene',time,boxes)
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
      distance:1.35, part:'player', strength:.42, overview:true }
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
    // At a kick, the nearest torso/wrist in projection is often a bystander.
    // Keep the identity of the leg that actually moved into the ball.
    if (impact) {
      const kick = raisedContact(this.poses,p,this.aspect)
      const projected = match && ['hand','body','arm'].includes(match.part) &&
        (kick?.distance <= 1.05 || match.scale < 4.5*p.r*this.aspect ||
          match.part === 'hand')
      if (kick && !kick.ambiguous && (kick.distance <= 1.9 || kick.swing) &&
          (!match || match.ambiguous || projected || kick.distance < match.distance ||
            (kick.swing && kick.id !== match.id && ['leg','foot'].includes(match.part)))) {
        kick.raised = true
        kick.distance = Math.min(1.34,kick.distance)
        return kick
      }
    }
    if (!match || match.distance > 1.38) {
      if (!impact) return null
      const reach = playerInReach(this.poses,p,this.aspect)
      return reach ?? this.visiblePlayer(p)
    }
    match.strength *= 1 - Math.abs((match.poseTime ?? pose.time)-p.time)/420
    match.strength *= 1 - Math.abs(p.time-time)/200
    return match
  }

  movingAt(time) {
    const p = nearest(this.path,time,85)
    return p && this.path.some(q => Math.abs(q.time-time) < 150 &&
      Math.hypot((q.x-p.x)*this.aspect,q.y-p.y) > p.r*this.aspect)
  }

  // Two frozen patches can produce a large apparent reversal in a phone
  // preview. Without a player or another view, insist on actual travel
  // through several distinct positions on a single, continuous track.
  flightSteps(time) {
    let previous, steps = 0
    for (const p of this.path) {
      if (Math.abs(p.time-time) > 360) continue
      if (previous && !continuous(previous,p,this.aspect)) {
        if (p.time > time) break
        steps = 0
      } else if (previous && Math.hypot((p.x-previous.x)*this.aspect,p.y-previous.y) >
          this.aspect*Math.max(previous.r,p.r)*.8) steps++
      previous = p
    }
    return steps
  }

  // A tracker switching A → B → A → B makes three large steps and two
  // convincing reversals. Collapse repeated frames at the same target
  // and look for both returns, so a single genuine reversal stays valid.
  alternatingTargets(time) {
    const distance = (a,b) => Math.hypot((a.x-b.x)*this.aspect,a.y-b.y)
    let a,b,c
    for (const d of this.path) {
      if (Math.abs(d.time-time) > MERGE_MS) continue
      if (c && distance(c,d) < this.aspect*Math.max(c.r,d.r)) continue
      if (a && d.time-a.time <= 260 && b.time <= time && c.time >= time) {
        const step = Math.min(distance(a,b),distance(b,c),distance(c,d))
        if (step > 3*this.aspect*Math.max(a.r,b.r,c.r,d.r) &&
            Math.max(distance(a,c),distance(b,d)) < step/2) return true
      }
      a = b
      b = c
      c = d
    }
    return false
  }

  // A single blurred or clipped radius is unreliable. Check the apparent
  // depth on the short flight either side of a measured contact.
  flightRadius(ball) {
    const sizes = this.path.filter(p => Math.abs(p.time-ball.time) <= 165 &&
      p.confidence >= .6 && Math.abs(p.x-ball.x) < 7*ball.r).map(p => p.r)
    if (sizes.length < 3) return null
    sizes.sort((a,b) => a-b)
    return sizes[sizes.length >> 1]
  }

  // Keep the 2D location from the other angles too. In a pass one camera
  // often sees the approaching ball but misses the moment of reversal.
  flightPoint(time) {
    const p = nearest(this.path,time,155)
    if (!p || p.confidence < .55) return null
    const distant = Math.abs(p.time-time) > 115
    const nearby = this.path.filter(q => Math.abs(q.time-p.time) <= (distant ? 300 : 250))
    if (distant) {
      // The last measured position before an occlusion can be near the
      // apex. Require a coherent approach over several high-quality frames.
      if (p.confidence < .75 || nearby.length < 3 || !nearby.every((q,i) =>
          q.confidence >= .6 && (!i || continuous(nearby[i-1],q,this.aspect)))) return null
      return nearby.some(q => Math.hypot((q.x-p.x)*this.aspect,q.y-p.y) > 1.5*p.r*this.aspect) ? p : null
    }
    if (!nearby.some((q,i) => i && continuous(nearby[i-1],q,this.aspect) &&
        Math.hypot((q.x-nearby[i-1].x)*this.aspect,q.y-nearby[i-1].y) > 1.5*p.r*this.aspect)) return null
    return p
  }

  held(time, hand) {
    if (hand.sustained) return true
    const p = nearest(this.path,time,85)
    if (!p) return false
    const before = nearest(this.path,time-140,90)
    const after = nearest(this.path,time+225,110)
    if (!after) {
      // Disappearing behind a player is not a catch. Only consider a
      // descending ball meeting a raised hand that stays there afterwards.
      if (!before || before.y >= p.y || p.y > hand.hips.y-.3*hand.scale ||
          hand.distance > .4 || p.confidence < .72) return false
      return this.poses.some(pose => {
        if (pose.time < p.time+95 || pose.time > p.time+275) return false
        const c = nearestContact(pose.people,p,this.aspect)
        return c?.part === 'hand' && c.id === hand.id && !c.ambiguous && c.distance < .45
      })
    }
    if (before && before.y > p.y+.04 && after.y > p.y+.01) return false
    if (before && before.y > p.y+.04 && this.path.some(q =>
        q.time > time && q.time <= after.time && q.y < p.y-.014)) return false
    const separation = Math.hypot((after.x-p.x)*this.aspect,after.y-p.y)
    // A ball that passes a wrist in projection continues on its way.
    // A catch either stops it or carries it along with that wrist.
    const contact = this.contact(after.time)
    if (contact?.part !== 'hand' || contact.id !== hand.id || contact.ambiguous ||
        contact.distance > .8 || contact.poseTime === hand.poseTime) return false
    if (separation < p.r*this.aspect*2) return true
    return this.path.some(q => {
      if (q.time <= p.time+60 || q.time >= after.time-55) return false
      const middle = this.contact(q.time)
      return middle?.part === 'hand' && middle.id === hand.id && !middle.ambiguous
    })
  }

  // A soft ball can bounce for more than a second. Avoid starting another
  // round on a smaller hop from the same landing.
  residualBounce(start,now) {
    const landing = this.landing
    if (!landing) return false
    const launch = nearest(this.path,start,90)
    if (!launch) return false
    const r = launch.r*this.aspect
    const arc = this.path.filter(p => p.time >= launch.time)
    const top = arc.reduce((a,b) => a.y < b.y ? a : b)
    const level = this.floor.height(top)
    const rise = launch.y-top.y
    // Keep the landing latched, even after a roll across the room or a
    // camera losing the ball. A new play must leave the supporting surface.
    if (level !== null && level-top.y < 3*top.r*this.aspect) return true
    if (rise < 4.5*r && (level === null || level-top.y < 5*r)) return true
    if (rise < 7*r && top.time-launch.time > 350 && Math.abs(launch.x-top.x) > 8*launch.r) return true
    // Resetting during a rebound can leave only its apex and descent in
    // the new path. A second low return does not prove a fresh launch.
    if (start-landing.time < 1000 && start === top.time && now-landing.time < 1400) {
      const bottom = arc.reduce((a,b) => a.y > b.y ? a : b)
      const support = this.floor.height(bottom)
      if (support !== null && bottom.y >= support-bottom.r*this.aspect &&
          !liftedLeg(this.poses,bottom,this.aspect)) return true
    }
    return now-landing.time < 1900 && start-landing.time < 1300 &&
      Math.abs(launch.y-landing.y) < 3.5*r && rise < Math.min(landing.fall*.65,8*r)
  }

  recovery() {
    const bridge = hiddenImpact(this.path,this.aspect)
    if (bridge && bridge.time-this.lastBridge > MERGE_MS) {
      const body = (bridge.lateral || bridge.needsPlayer) && this.contact(bridge.time,true,bridge.point)
      if ((!bridge.lateral || body) && (!bridge.needsPlayer ||
          body && !body.ambiguous && body.part !== 'hand' && (body.raised || body.distance <= 1.1))) {
        this.lastBridge = bridge.time
        return bridge
      }
    }
    return reversal(this.path,this.aspect,p => activeKick(this.poses,p,this.aspect)) ??
      returningImpact(this.path,this.aspect)
  }

  highReturn() {
    const c=this.path.at(-1), b=this.path.at(-2), exit=this.path.at(-3), prior=this.path.at(-4)
    if (!prior || c.time-this.lastTop < 550) return null
    const overhead = overheadImpact(this.path,this.aspect,t => this.at(t))
    if (overhead) {
      this.lastTop = c.time
      return overhead
    }
    // Only extrapolate a rapid exit through the actual image edge.
    const r = (b.r+exit.r)*this.aspect/2
    if (b.time-exit.time > 540 || b.time-exit.time < 90 ||
        Math.max(b.y,exit.y) > 5*r || Math.min(b.y,exit.y) > 3*r ||
        Math.min(b.r,exit.r) < .6*Math.max(b.r,exit.r) ||
        Math.abs(exit.x-b.x)*this.aspect > 15*r) return null
    if (c.y-b.y < r || prior.y-exit.y < r || exit.time-prior.time > 165 ||
        c.time-b.time > 165) return null
    const up = (prior.y-exit.y)/(exit.time-prior.time)
    const down = (c.y-b.y)/(c.time-b.time)
    const excess = (up+down)/r-GRAVITY*((c.time-prior.time)+(b.time-exit.time))/2
    if (excess < .016) return null
    this.lastTop = c.time
    return { kind:'ceiling', time:(exit.time+b.time)/2, launch:prior.time, excess, outside:true }
  }

  rebound(time, point = null) {
    const p = point ?? nearest(this.path,time,65)
    return p && rebound(this.path,p,this.aspect,this.floor.height(p))
  }

  // A floor call can arrive on the second bounce. Look back for a
  // complete, shrinking hop at the same height, even if it travelled
  // sideways. Only correct the time of an already confirmed drop.
  priorBounce(time) {
    const bottom = (p,i,path) => p.y > path[i-1]?.y && p.y >= path[i+1]?.y
    const b = nearest(this.path.filter(bottom),time,70)
    if (!b || b.y < .6) return null
    const r = b.r*this.aspect
    const a = this.path.findLast((p,i,path) => {
      const dt = b.time-p.time
      return dt >= 380 && dt <= 900 && Math.abs(p.y-b.y) < 1.6*r &&
        Math.abs(p.r-b.r) < .3*b.r && bottom(p,i,path)
    })
    if (!a) return null
    const first = this.rebound(a.time,a)
    if (!first || first.turned || first.fall < 6*r || first.rise > .7*first.fall) return null
    const arc = this.path.filter(p=>p.time>=a.time && p.time<=b.time)
    const fraction = p => (p.time-a.time)/(b.time-a.time)
    const peak = arc.reduce((p,q)=>p.y<q.y ? p : q)
    if (arc.length < 7 || Math.min(a.y,b.y)-peak.y < 3.5*r || Math.abs(fraction(peak)-.5) > .2) return null
    // Both horizontal travel and the height above the chord must fit a
    // single free-flight arc. Reject cuts, deflections and a second apex.
    const height = (a.y+b.y)/2-peak.y
    for (const [i,p] of arc.entries()) {
      const f = fraction(p)
      if (i && !continuous(arc[i-1],p,this.aspect) ||
          Math.abs(a.x+f*(b.x-a.x)-p.x) > 1.5*b.r ||
          Math.abs(a.y+f*(b.y-a.y)-4*f*(1-f)*height-p.y) > 1.5*r) return null
    }
    return a.time
  }

  stillFlying(time) {
    const later = this.path.filter(p => p.time > time+25 && p.time < time+340)
    if (later.length < 2) return false
    const last = later.at(-1), r = last.r*this.aspect
    return later[0].y-last.y > 2.45*r && last.time-later[0].time > 45 &&
      later.every((p,i) => !i || continuous(later[i-1],p,this.aspect))
  }

  // At the top of a high pass the ball can leave a low camera entirely.
  // A motionless target in a different view is poor evidence of a landing
  // while the measured ball is still travelling up through the top edge.
  exitedHigh(time) {
    const i = this.path.findLastIndex(p => p.time <= time+115)
    if (i < 2) return false
    const end = this.path[i], r = end.r*this.aspect
    if (time-end.time > 390 || end.y > 4*r || end.confidence < .65) return false
    const a = this.path[i-2], b = this.path[i-1]
    return continuous(a,b,this.aspect) && continuous(b,end,this.aspect) &&
      a.y-b.y > .6*r && b.y-end.y > .6*r && a.y-end.y > 4*r &&
      end.time-a.time <= 300
  }

  // A camera can lock onto a blue sock while another sees an uninterrupted
  // flight. Check downward and sideways travel too, not just upward saves.
  airborneAt(time) {
    const latest = this.path.findLast(p => p.time <= time+400)
    if (!latest || latest.time < time-110) return false
    let first, previous, middle, travelled = 0, movedAt = -Infinity
    for (const p of this.path) {
      if (p.time < time-320 || p.time > time+400) continue
      const r = p.r*this.aspect
      if (!previous || !continuous(previous,p,this.aspect)) {
        first = p
        middle = null
        travelled = 0
      } else {
        const step = Math.hypot((p.x-previous.x)*this.aspect,p.y-previous.y)
        travelled += step
        if (step > r) {
          middle ??= p
          movedAt = p.time
        }
      }
      previous = p
      if (!middle || movedAt<=middle.time || first.time > time+100 || p.time < time-110 || p.confidence < .55) continue
      // Require actual travel through the interval. Switching between
      // nearby reflections at an image edge is not a continuing flight.
      const displacement = Math.hypot((p.x-first.x)*this.aspect,p.y-first.y)
      if (p.time-first.time < 65 || displacement < 3*r || displacement < .55*travelled ||
          Math.hypot((p.x-middle.x)*this.aspect,p.y-middle.y) < r) continue
      // Before a gap only trust a clearly high trajectory. Near support
      // require continued motion after the reported landing.
      if (movedAt < time+105 && (p.y > .4 || p !== latest &&
          !this.path.some(q => q.time > p.time && q.time <= time+400 && q.break))) continue
      const level = this.floor.height(p)
      if (p.y < (level == null ? .56 : level-3*r)) return true
    }
    return false
  }

  // An overview box can move between two background targets during
  // a high pass. Check for an unbroken flight across the alleged hit
  // in another view, with measured travel on both sides of that time.
  highPass(time) {
    const arc = this.path.filter(p=>Math.abs(p.time-time)<=180)
    if (arc.length<5 || arc[0].time>time-100 || arc.at(-1).time<time+100) return false
    const mid = nearest(arc,time,50)
    if (!mid || mid.y>.4 || mid.confidence<.65) return false
    const a=arc[0], b=arc.at(-1)
    const dx = (mid.x-a.x)/mid.r, ex = (b.x-mid.x)/mid.r
    if (dx*ex<=0 || Math.min(Math.abs(dx),Math.abs(ex))<2) return false
    // Gravity bends an uninterrupted arc above the line joining its ends.
    const chord = p => a.y+(b.y-a.y)*(p.time-a.time)/(b.time-a.time)
    return mid.y < chord(mid)-.45*mid.r*this.aspect &&
      arc.every((p,i) => !i || (continuous(arc[i-1],p,this.aspect) &&
        (p.x-arc[i-1].x)*Math.sign(dx) >= -.35*mid.r && p.y <= chord(p)+.5*mid.r*this.aspect))
  }

  // Distinguish an abrupt change of direction from the smooth top of a
  // free-flight arc. A side deflection also needs a nearby body at impact.
  turn() {
    const samples = this.path
    const c = samples.at(-1)
    if (samples.length < 5 || c.time - this.lastTurn < 165) return null
    // A glancing header can send the ball sideways with less than one
    // radius of lift. Require a real descent, a short upward step and
    // continued sideways departure at the position of a measured head.
    const p = samples.at(-3), q = samples.at(-2)
    const radius = p.r*this.aspect
    // A close header can send the ball straight back out of frame. We
    // may only get one departure sample, while the actual head was hidden
    // behind the ball. Require an approach, a sharp upward change and
    // a contemporaneous head, then recheck on the delayed pose at decision.
    if (c.y < 2*c.r*this.aspect) {
      for (const bottom of [q,p]) {
        const r = bottom.r*this.aspect
        if (bottom.y > 3*r || bottom.y-c.y < .7*r || !continuous(bottom,c,this.aspect) ||
            bottom === p && (q.y > p.y || q.y < c.y)) continue
        const approach = bottom === q ? p : samples.at(-4)
        const dx = bottom.x-approach.x
        if (bottom.y-approach.y < .65*r || Math.abs(dx) < bottom.r ||
            (c.x-bottom.x)/dx > .6 || !continuous(approach,bottom,this.aspect) ||
            Math.min(approach.confidence,bottom.confidence,c.confidence) < .7) continue
        const head = this.contact(bottom.time)
        if (head && ['face','head'].includes(head.part) && !head.ambiguous &&
            head.distance <= 1 && Math.abs(head.poseTime-bottom.time) <= 130) {
          this.lastTurn = c.time
          return {kind:'turn',time:bottom.time,glancing:true}
        }
      }
    }
    if (c.time-p.time <= 310 && p.time-this.lastTurn >= MERGE_MS &&
        p.y-q.y > .52*radius && c.y < p.y+.65*radius &&
        Math.abs(c.x-p.x) > 3*p.r && (c.x-q.x)*(q.x-p.x) > 0 &&
        continuous(p,q,this.aspect) && continuous(q,c,this.aspect)) {
      const start = nearest(samples,p.time-175,70)
      if (start && continuous(start,p,this.aspect) && p.y-start.y > 1.65*radius &&
          (p.x-start.x)*(c.x-p.x) <= 0 && Math.min(start.confidence,p.confidence,q.confidence,c.confidence) >= .65) {
        const head = this.contact(p.time)
        if (head && ['face','head'].includes(head.part) && !head.ambiguous &&
            head.distance < 1 && Math.abs(head.poseTime-p.time) <= 90) {
          this.lastTurn = c.time
          return { kind:'turn', time:p.time, glancing:true }
        }
      }
    }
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
    // A soft pass can turn a nearly vertical descent sideways with
    // almost no lift. The delayed decision still requires a nearby body.
    const sideways = dy > minimum && Math.abs(dx) < .5*r && Math.abs(ey) < .35*r &&
      Math.abs(ex) > .9*r && continuous(a,b,this.aspect) && continuous(b,c,this.aspect)
    const lateral = sideways || dx*ex < 0 && Math.abs(ex-dx) > minimum*1.45
    if (before < minimum || after < minimum*(lateral ? .5 : .78)) return null
    const sharpTop = dy < -minimum && ey > minimum*.75 &&
      Math.min(-dy/(b.time-a.time),ey/(c.time-b.time)) > r*.021
    // A downward hand swat can resemble an apex. Check for the hand at
    // decision time, with the same latency allowance as a regular hit.
    if (sharpTop && Math.abs(ex-dx) < minimum) {
      this.lastTurn = c.time
      return { kind:'swat', time:b.time }
    }
    // Vertical reversals come from the arc detector. A smooth apex can
    // also reverse the vertical component without any contact.
    if (dy*ey < 0 && !lateral) return null
    if ((dx*ex + dy*ey)/(before*after) > .34) return null
    this.lastTurn = c.time
    return { kind:'turn', time:b.time }
  }

  // The approach can be hidden behind another player. Independent poses
  // showing a stationary ball at the same hand can still end a rally.
  // Return the measured contact so a delayed decision uses the evidence
  // as it was observed, even if the player has since released the ball.
  possession(time) {
    const p = nearest(this.path,time,65)
    if (!p || p.hit || p.confidence < .72 || p.time-this.ref.earliest < 270) return null
    const radius = p.r*this.aspect
    let hand, lastPose, count = 0
    for (let i = this.path.indexOf(p); i >= 0; i--) {
      const q = this.path[i]
      if (p.time-q.time > 480 || q.time < this.ref.earliest || q.hit ||
          Math.hypot((q.x-p.x)*this.aspect,q.y-p.y) > 1.15*radius ||
          Math.abs(q.r-p.r) > .35*p.r) break
      const c = this.contact(q.time)
      if (c?.part === 'hand' && Number.isInteger(c.id) && c.id >= 0 &&
          !c.ambiguous && c.distance < .75 && q.confidence >= .65 &&
          Math.abs(c.poseTime-q.time) <= 95 && q.y <= c.hips.y+.05*c.scale) {
        hand ??= c
        if (c.id !== hand.id) break
        if (lastPose == null || c.poseTime < lastPose) {
          lastPose = c.poseTime
          count++
        }
        if (count >= 3 && hand.poseTime-lastPose >= 270 && p.time-q.time >= 270) {
          const ground = this.floor.height(p)
          if (ground != null && p.y > ground-2*radius) return null
          return { ...hand, sustained:true }
        }
      }
      if (!hand || q.break) break
    }
    return null
  }

  // A catch need not produce a rebound. Examine the ball again a moment
  // later, when the pose result for the time of contact should be available.
  catchTime(now) {
    if (!this.path.length || now-this.handCheck < 40) return null
    this.handCheck = now
    const p = nearest(this.path, now-145, 75)
    if (!p || now-p.time < 100 || p.hit) return null
    if (this.possession(p.time)) return p.time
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
    const view = new View(this)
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
    for (const group of this.pending) {
      group.signals = group.signals.filter(s => s.view !== view && !s.flight?.some(f => f.view === view))
    }
    this.pending = this.pending.filter(g => g.signals.length)
    this.lastPlayer.delete(view)
    this.passFrom?.delete(view)
    this.unresolved?.contacts.delete(view)
  }

  reset(phase, earliest) {
    this.phase = phase
    this.earliest = earliest
    this.pending = []
    this.lastPlayer = new Map()
    this.passFrom = null
    this.unresolved = null
    this.hasFlight = false
    this.lastDecision = this.lastCeiling = this.lastUnknown = -Infinity
    if (phase !== 'waiting') this.detection = null
    for (const view of this.views.values()) {
      if (phase !== 'waiting') view.landing = null
      view.reset()
    }
  }

  observe(id, result, time) {
    const view = this.views.get(id)
    if (!view || time <= view.frameTime) return
    view.frameTime = time
    this.trace?.input(view,'ball',time,result)
    if (time < this.earliest) return
    const prev = view.path.at(-1)
    // Pixel-based search windows are intentionally wide enough for a close
    // ball. Do not splice a distant tiny target onto the same flight.
    if (result && prev && time-prev.time <= 210 &&
        Math.hypot((result.x-prev.x)*view.aspect,result.y-prev.y) >
          Math.max(prev.r,result.r)*view.aspect*(5+.18*(time-prev.time))) {
      view.path = []
      view.openingHit = null
      view.seen = -Infinity
      view.floor.reset()
    }
    const drop = view.floor.observe(result, time, view.aspect)
    if (result) {
      view.path = view.path.filter(p => time-p.time < 1650)
      view.path.push({ ...result, time, break:time-view.seen > 175 })
      view.seen = time
      // Remember the inbound pass through a short occlusion. By the time
      // three poses confirm possession the approach may have aged out.
      const current = view.path.at(-1)
      if (!this.hasFlight && prev && continuous(prev,current,view.aspect) &&
          Math.hypot((current.x-prev.x)*view.aspect,current.y-prev.y) >
            1.6*Math.max(prev.r,current.r)*view.aspect) this.hasFlight = true
      if (prev && current.y < .52 && current.confidence >= .65 &&
          continuous(prev,current,view.aspect) && prev.confidence >= .65 &&
          current.y-prev.y > 1.6*Math.max(prev.r,current.r)*view.aspect)
        view.incoming = time
    }
    const high = result && view.highReturn()
    let hit = null
    if (result?.hit && (result.hitTime == null ||
        (result.hitTime >= time-350 && result.hitTime >= view.path[0].time-1))) {
      const bottom = view.path.filter(p => time-p.time <= 275).reduce((a,b) => a.y > b.y ? a : b)
      const eventTime = result.hitTime != null && result.hitTime <= time && result.hitTime >= time-350 ?
        result.hitTime : bottom.time
      hit = { kind:'hit', time:eventTime }
      // Some trackers interpolate the hit time between two frames. If
      // the closest frame is still descending, keep the measured bottom
      // for identifying the player. Preserve the clock for camera fusion.
      const sample = nearest(view.path,eventTime,85)
      if (sample && bottom.time > sample.time && Math.abs(bottom.time-eventTime) <= 85 &&
          bottom.y-sample.y > .5*bottom.r*view.aspect && bottom.confidence >= .65 &&
          bottom.time < time && continuous(sample,bottom,view.aspect)) hit.point = bottom
    } else if (result) hit = view.recovery()

    if (this.phase === 'waiting' && result) {
      const toss = high?.launch ?? tossTime(view.floor.samples,this.earliest,view.aspect)
      // A low foot lift can turn into a kick between successive frames.
      // Keep that first contact even if the opening toss was partly hidden.
      const paired = toss == null && hit && this.pairedOpening(view,hit)
      const start = toss ?? (hit && (paired ? Math.min(hit.time,paired.openingHit.time) : this.openingArc(view,hit)))
      if (start == null || (high?.kind !== 'ceiling' && view.residualBounce(start,time))) return
      // A stale preview or a stationary lookalike elsewhere cannot veto
      // an observed kick on the tracked launch arc.
      for (const other of this.views.values()) {
        if (paired || hit && (view.contact(hit.time,true,hit.point)?.distance < 1.1 ||
          view.rebound(hit.time,hit.point)?.saved)) break
        if (other === view) continue
        const fixed = other.floor.placement(time)
        const height = fixed && other.floor.height(fixed)
        if (fixed && height != null && Math.abs(fixed.y-height) < fixed.r*other.aspect*1.5) return
      }
      this.phase = 'live'
      this.hasFlight = true
      for (const camera of this.views.values()) camera.landing = null
      // The first descent may be hidden completely. A later rolling or
      // resting ball in this same view still belongs to this launch.
      view.floor.airborne = true
      this.earliest = paired ? start : Math.max(start,hit?.time ?? time-(high?.kind === 'ceiling' ? 500 : 195))
      if (paired) this.queue(paired,paired.openingHit)
      this.detection = paired ? detection('toss',start,2,'Opening kick in two views') :
        detection('toss',start,1,'Launch arc')
      this.trace?.write('decision',this.detection)
      this.onEvent({ kind:'toss', time:start })
    }
    if (this.phase !== 'live') return
    if (drop) this.queue(view, { ...drop, kind:'floor' })
    if (hit) this.queue(view,hit)
    else if (result && this.views.size > 1 && time-this.lastDecision > 550) this.crossing(view)
    const turn = result && (high || view.turn())
    if (turn) this.queue(view, turn)
    const hand = this.hasFlight ? view.catchTime(time) : null
    if (hand !== null) this.queue(view, { kind:'catch', time:hand, possession:view.possession(hand) })
  }

  // One camera loses a descending pass, a different one picks it up in
  // flight. Only bridge that blind spot if a unique high swing is visible
  // in the short interval. Never invent a ball location in the leg view.
  crossing(outgoing) {
    const start = risingEntry(outgoing.path,outgoing.aspect)
    if (!start) return
    for (const incoming of this.views.values()) {
      if (incoming === outgoing) continue
      const end = descendingExit(incoming.path,incoming.aspect,start.time)
      if (!end) continue
      const floor = incoming.floor.height(end)
      if (floor != null && floor-end.y < 2*end.r*incoming.aspect) continue
      const time = (end.time+start.time)/2
      if (time-this.lastDecision < 425 || nearest(this.pending,time,MERGE_MS)) continue
      const swing = swingingFoot(this.views.values(),time)
      if (!swing) continue
      this.queue(swing.view,{kind:'hit',bridge:true,time,swing:swing.contact,
        flight:[{view:incoming,ball:end},{view:outgoing,ball:start}]})
      return
    }
  }

  // After a drop it is possible to kick the next pass before either
  // camera has a complete launch arc. Require two independently observed
  // reversals with an energetic departure clear of the supporting feet.
  pairedOpening(view,hit) {
    if (!view.landing || hit.bridge || hit.time < this.earliest || hit.time-view.landing.time < 350) return null
    const p = hit.point ?? nearest(view.path,hit.time,70)
    if (!p) return null
    const r = p.r*view.aspect, level = view.floor.height(p)
    if (level != null && level-p.y < 2.5*r) return null
    const arc = view.path.filter(q => Math.abs(q.time-p.time) <= 235)
    const fall = p.y-Math.min(...arc.filter(q=>q.time<p.time).map(q=>q.y))
    const rise = p.y-Math.min(...arc.filter(q=>q.time>p.time).map(q=>q.y))
    if (fall < .7*r || rise < Math.max(4*r,.8*fall) ||
        !arc.every((q,i) => !i || continuous(arc[i-1],q,view.aspect))) return null
    view.openingHit = hit
    for (const other of this.views.values()) {
      if (other !== view && other.openingHit && Math.abs(other.openingHit.time-hit.time)<120) return other
    }
    return null
  }

  openingArc(view,hit) {
    const p = hit.point ?? nearest(view.path,hit.time,70)
    if (!p) return null
    // Let a ball dropped from the hand bounce before the opening kick.
    // Starting on that bounce resets the tracker just as the foot arrives.
    const level = view.floor.height(p)
    if (level != null && Math.abs(p.y-level) < p.r*view.aspect &&
        !liftedLeg(view.poses,p,view.aspect)) return null
    const before = view.path.filter(q => q.time < p.time && q.time > p.time-550)
    if (before.length < 2) return null
    const top = before.reduce((a,b) => a.y < b.y ? a : b)
    const r = p.r*view.aspect, rise = p.y-view.path.at(-1).y
    if (p.y-top.y < (hit.short ? .56 : 1.33)*r || rise < 1.55*r || p.time-top.time > 510) return null
    const launch = view.path.find(q => q.time < top.time && top.time-q.time < 620 && q.y-top.y > 2.4*r &&
      !view.path.some(s => s.time > q.time && s.time <= top.time && s.break))
    // Two stationary blue patches can alternate when one is briefly
    // occluded. A single jump up and back cannot establish an opening arc.
    const steps = samples => samples.slice(1).filter((q,i) => q.y-samples[i].y > .35*r).length
    const fall = [...before.filter(q => q.time >= top.time),p]
    if (launch) {
      const rise = before.filter(q => q.time >= launch.time && q.time <= top.time).reverse()
      return steps(rise) >= 2 || steps(fall) >= 2 ? launch.time : null
    }
    if (steps(fall) < 2) return null
    if (p.y-top.y > 4*r && rise > 3*r && (hit.turn || view.contact(p.time,true,p)?.distance < 1.1)) return top.time
    return null
  }

  queue(view, signal) {
    if (signal.time < this.earliest) return
    // A flat bottom sampled several times can generate both a recovered
    // reversal and a later tracker-reported hit for the same kick.
    if (signal.kind === 'hit' && view.lastImpact && signal.time-view.lastImpact.time < MERGE_MS) return
    const ending = signal.kind === 'floor' || signal.kind === 'catch'
    if ((signal.began ?? signal.time) - this.lastDecision < MERGE_MS && !ending) return
    if (signal.time < this.lastDecision-170) return
    let group = nearest(this.pending, signal.time, MERGE_MS)
    if (!group) {
      group = { time:signal.time, signals:[] }
      this.pending.push(group)
      this.pending.sort((a,b) => a.time-b.time)
    } else if ((signal.kind === 'turn' || signal.kind === 'hit') &&
        group.signals.every(s => s.kind === 'apex')) {
      // The apex is diagnostic only. Anchor a subsequent clipped header
      // to the contact time so a delayed phone report can join it.
      group.time = signal.time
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
      this.trace?.write('decision',this.detection)
      this.onDetection?.(this.detection)
    }
  }

  decide({ time, signals }) {
    const has = kind => signals.some(s => s.kind === kind)
    const hits = signals.filter(s => s.kind === 'hit')
    const contacts = new Map()
    for (const view of this.views.values()) {
      const own = hits.find(s => s.view === view) ??
        signals.find(s => s.view === view && s.kind !== 'floor' && s.kind !== 'apex')
      if (!own && !view.movingAt(time)) continue
      let contact = own?.possession ?? own?.swing ?? view.contact(own?.time ?? time,has('hit') || has('turn'),own?.point)
      if (own?.kind === 'hit' && !own.bridge && !contact?.raised && !contact?.swing &&
          (!contact || contact.ambiguous || contact.part === 'player' ||
            ['leg','foot'].includes(contact.part) && contact.distance > .65)) {
        const ball = own.point ?? nearest(view.path,own.time,85)
        const kick = ball && activeKick(view.poses,ball,view.aspect,
          hits.length >= 2 && contact?.part === 'player')
        if (kick && (kick.id !== contact?.id || contact.part === 'player' || contact.ambiguous)) contact = kick
      }
      if (contact && contact.distance <= 1.38) {
        contact.measured = measuredContact(contact,own)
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
    const bounces = hits.map(s => s.swing ? null : s.view.rebound(s.time,s.point))
    const rebounds = bounces.filter(Boolean)
    const floor = signals.find(s => s.resting) ?? signals.find(s => s.kind === 'floor')
    const lifted = hits.some(s => {
      const p = s.point ?? nearest(s.view.path,s.time,80)
      return p && liftedLeg(s.view.poses,p,s.view.aspect)
    })
    // Weak rebounds can also be deliberate passes. Trust a visible kick
    // well clear of support, but not a leg projected onto the floor.
    const kicked = hits.some((s,i) => {
      const c = contacts.get(s.view)
      if (!c || !['foot','leg'].includes(c.part) || c.ambiguous || c.distance > .75) return false
      const p = s.point ?? nearest(s.view.path,s.time,80)
      const r = bounces[i]
      return p && r && r.level != null && r.level-p.y > 2.5*r.r && r.rise > 3*r.r
    })
    // A missed swing can sit several radii above a weak bounce. A lifted
    // knee in another view is not proof that the shoe reached the ball.
    const save = kicked || hits.some(s => s.turn) || rebounds.some(r => r.saved || r.turned) ||
      (lifted && hits.some((s,i) => {
        const r = bounces[i], c = contacts.get(s.view)
        return r && r.rise > r.r*1.8 && !r.grounded &&
          (!r.weak || (!r.near && c?.distance <= 1 && ['foot','leg'].includes(c.part)))
      }))
    // Two cameras following the same bounce both see upward travel.
    // The rebound that corroborates a landing cannot also veto it.
    const drained = new Set()
    for (const [i,r] of bounces.entries()) {
      if (r && r.fall > 3.5*r.r && r.rise < .78*r.fall &&
          (r.weak || r.near && (!r.saved || r.grounded))) drained.add(hits[i].view)
    }
    const continued = floor && [...this.views.values()].some(v =>
      !drained.has(v) &&
      (v !== floor.view || floor.lost) && (v.stillFlying(floor.time) || v.airborneAt(floor.time) ||
        (floor.resting && v.exitedHigh(floor.time)) ||
        (floor.resting && save && hits.some(s => s.view === v) &&
          floor.time-floor.view.floor.lastDescent > 850) ||
        (floor.obscured && v.airborneAt(floor.time+340))))
    const low = !best || best.support || ['foot','leg','player'].includes(best.part)
    const shrinking = !save && !lifted && !best && hits.length === 1 && bounces[0]?.bounceStart != null
    const weakDrop = !save && low && hits.some((s,i) => {
      const r = bounces[i]
      const vertical = r?.verticalDrop && !lifted && (!best || best.part === 'player')
      if (!r || !(shrinking || r.weak || vertical || (r.grounded && r.fall > 2*r.r))) return false
      return ![...this.views.values()].some(v => v !== s.view && v.airborneAt(s.time))
    })
    // A soft ball can glance sideways as it lands. Two independent low,
    // shrinking rebounds at the players' feet outweigh that sideways turn.
    const doubleDrop = !kicked && low && rebounds.some(r => r.weak) &&
      drained.size >= 2 && !rebounds.some(r => r.saved && !r.near)
    const grounded = doubleDrop || !continued && ((floor && (floor.resting || !save)) || weakDrop)
    // A crossing in a second view, a reconstructed point behind a player
    // and a stale pose can each suggest a hand. None proves a foul.
    const views = new Set(signals.flatMap(s => s.flight ? [s.view,...s.flight.map(f => f.view)] : [s.view])).size
    const report = this.detection = detection('ignored',time,views,'No confirmed impact')
    const scores = report.scores
    const overhead = signals.find(s => s.kind === 'ceiling') ?? signals.find(s => s.kind === 'apex')
    if (overhead?.kind === 'apex') {
      scores.ceiling = Math.min(.4,unit(.15+overhead.excess*8))
      report.evidence = 'High arc without a sharp return'
    } else if (overhead) {
      scores.ceiling = Math.min(.97,(overhead.outside ? .55 : .65) + overhead.excess*5)
    }
    if (floor) scores.floor = (floor.resting ? .96 : .76) * (continued ? .22 : 1)
    if (doubleDrop) scores.floor = .94
    for (const r of rebounds) {
      const loss = unit(1-r.rise/Math.max(r.r,r.fall))
      const support = r.grounded ? .65 : r.near ? .37 : r.weak || r.verticalDrop ? .35 : 0
      scores.floor = Math.max(scores.floor,unit(support+.55*loss)*(save ? .3 : 1))
    }
    if (hits.length || has('turn')) {
      const direct = hits.some(h => !h.bridge)
      const strength = best && !best.ambiguous ? unit(1-best.distance/1.5) : 0
      scores.touch = unit((direct ? .56 : .33)+.32*strength+.13*(views-1)+
        (save ? .11 : 0)) * (grounded ? .25 : 1)
    }
    let caught = false, directHand = false
    for (const [view,c] of contacts) {
      if (!['hand','face','groin'].includes(c.part)) continue
      const own = signals.filter(s => s.view === view)
      const p = nearest(view.path,c.time,65)
      const age = Math.abs(c.poseTime-c.time)
      const quality = unit(1-c.distance*.5-age/480)
      const direct = p && !c.support && !c.ambiguous && age <= 95 &&
        own.some(s => !s.bridge && s.kind !== 'floor') && c.strength >= best.strength*.75
      if (c.part === 'hand') {
        const hold = direct && own.some(s => s.kind === 'catch') && time-this.lastDecision >= 260 &&
          c.distance < .78 && view.held(c.time,c)
        const impact = direct && own.some(s => ['hit','turn','swat'].includes(s.kind) && !s.bridge)
        const raised = p && p.y < c.hips.y-.22*c.scale
        const contact = impact && raised && c.distance < .55 && p.confidence >= .62 &&
          c.scale < 13*p.r*view.aspect && c.scale > 3.8*p.r*view.aspect
        const confirmed = (hold || contact) && !lifted && !grounded &&
          !ranked.some(other => other !== c && !other.support && other.part !== 'hand' && other.distance <= 1)
        if (confirmed && hold) caught = true
        if (confirmed && (!c.sustained || contact)) directHand = true
        scores.hand = Math.max(scores.hand,confirmed ? .65+.35*quality : .42*quality)
        if (!confirmed) report.evidence = 'Unconfirmed wrist overlap'
      } else {
        const supported = direct && c === best && !own.some(s => s.glancing) && (c.part !== 'groin' || !lifted) &&
          !ranked.some(other => other !== c && !other.support && !other.ambiguous &&
            Math.abs(other.poseTime-other.time) <= 95 && other.part !== c.part && other.distance < 1)
        scores[c.part] = Math.max(scores[c.part],quality*(supported ? 1 : .35))
      }
    }
    const handTouch = scores.hand >= .65
    if (handTouch || grounded) {
      const pickedUp = caught && !directHand && [...this.views.values()].every(v => time-v.incoming > 2400)
      this.phase = 'waiting'
      let end = handTouch ? time : floor?.time ?? (shrinking ? bounces[0].bounceStart : time)
      let earlier = false
      if (!handTouch && !shrinking) {
        const cameras = [...this.views.values()]
        for (const view of cameras) {
          const prior = view.priorBounce(end)
          if (prior == null || prior < this.earliest || cameras.some(v => {
            const c = v.contact(prior,true)
            return c && !c.ambiguous && (c.swing || c.distance <= 1.1)
          })) continue
          end = prior
          earlier = true
          break
        }
      }
      for (const v of this.views.values()) {
        const p = nearest(v.path,end,120)
        const fall = p && p.y-Math.min(...v.path.filter(q => q.time <= p.time && q.time > end-550).map(q => q.y))
        v.landing = handTouch ? null : { time:end,y:p?.y,fall:fall ?? 0 }
      }
      report.kind = pickedUp ? 'retrieved' : handTouch ? 'hand' : 'floor'
      report.time = end
      report.evidence = handTouch ? (caught ? 'Ball held at the hand' : 'Raised hand at deflection') :
        earlier ? 'First landing before a shrinking hop' :
        floor?.resting ? 'Ball settled after descent' : floor?.obscured ? 'Low descent out of sight' :
        floor?.lost ? 'Descent to support, then lost' :
        shrinking ? 'Shrinking bounces in place' :
        doubleDrop ? 'Shrinking rebounds in multiple views' :
        rebounds.some(r => r.grounded) ? 'Rebound at floor height' : 'Weak low rebound'
      // If the ball only comes back rolling seconds after it disappeared,
      // close the previous round quietly. Do not announce a new impact.
      const silent = !!(!handTouch && floor?.resting && !hits.length &&
        [...this.views.values()].every(v => end-v.floor.lastDescent > 1200))
      if (silent) report.evidence = 'Already on the floor when sighted again'
      if (pickedUp) report.evidence = 'Ball held without a recent incoming pass'
      this.onEvent({ kind:report.kind, time:end, silent:silent || !!pickedUp })
      return
    }
    // A phone can report just beyond the first view's merge window but
    // still be a duplicate of the second view of that very same kick.
    // Keep fast consecutive touches when a single view saw both impacts.
    if (time-this.lastDecision < MERGE_MS) return
    if (hits.length && [...this.views.values()].some(v =>
        v.lastImpact?.decision === this.lastDecision && time-v.lastImpact.time < MERGE_MS) &&
        !hits.some(s => s.view.lastImpact?.decision === this.lastDecision &&
          s.time-s.view.lastImpact.time >= MERGE_MS)) {
      report.evidence = 'Overlaps an earlier camera report'
      return
    }
    if (hits.length === 1 && !lifted) {
      if (!save && (continued || rebounds.some(r => r.weak && !r.turned && low))) return
      if (rebounds.length && rebounds[0].fall < .5*rebounds[0].r && !rebounds[0].turned &&
          !hits[0].turn && !has('turn')) return
    }
    if (has('ceiling') && time-this.lastCeiling > 550 && !has('hit') &&
        (!best || !['head','face'].includes(best.part))) {
      this.lastCeiling = time
      report.kind = 'ceiling'
      report.evidence = overhead.outside ? 'Fast return above frame' : 'Abrupt overhead reversal'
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
    // Two changes between frozen patches can look like a reversal even
    // next to a stationary shoe. Keep real raised legs on sparse cameras.
    const weakContact = !best?.measured || best.support || best.overview || bounces[0]?.grounded
    if (hits.length === 1 && !hits[0].bridge && !lifted && !ranked.some(c=>c.measured) &&
        hits[0].view.alternatingTargets(time)) {
      report.evidence = 'Alternating tracker targets'
      return
    }
    if (hits.length === 1 && best?.overview && !lifted && !ranked.some(c=>c.measured) &&
        [...this.views.values()].some(v => v !== hits[0].view && v.highPass(time))) {
      report.evidence = 'Uninterrupted high pass in another view'
      return
    }
    if (this.team && hits.length === 1 && !hits[0].bridge &&
        (!best || (!lifted && weakContact && hits[0].view.path.length >= 4)) &&
        hits[0].view.flightSteps(time) < 3) {
      report.evidence = 'Too few distinct positions'
      return
    }
    const clear = new Map([...contacts].filter(([,c]) => !c.ambiguous))
    // Where a chair blocks a player completely, retain the position of a
    // verified impact. Never compare positions across different cameras.
    for (const [i,s] of hits.entries()) {
      if (s.swing) {
        for (const {view,ball} of s.flight) {
          const c=clear.get(view)
          if (!c || c.support) {
            clear.set(view,{id:null,ball,time,strength:0,support:true})
          } else if (c.crossing && Math.abs(ball.time-s.time)<=100 && ball.confidence>=.55 &&
              Math.abs(ball.x*view.aspect-c.hips.x)<1.6*c.scale) {
            // This camera saw both the lifted shoe and a nearby measured
            // endpoint. Keep its actual position for pass separation, even
            // though the precise impact was hidden between the two views.
            c.ball=ball
          }
        }
        continue
      }
      const p = s.point ?? nearest(s.view.path,s.time,80)
      if (!p) continue
      const c = contacts.get(s.view)
      if (c) {
        c.ball = p
        c.radius = s.view.flightRadius(p)
        // A high, lateral return beside a fully visible stationary player
        // rules out that player, but does not identify the hidden kicker.
        if (!s.bridge && c.part === 'player' && !c.measured && !c.overview && !c.ambiguous &&
            c.hips && p.confidence >= .7 && Math.abs(p.x*s.view.aspect-c.hips.x) > c.scale &&
            bounces[i]?.turned && outsideReach(s.view.poses,p,s.view.aspect,c)) {
          clear.set(s.view,{id:null,excluded:c.id,ball:p,time:s.time,strength:0})
        }
      }
      else if (!ranked.some(c => c.ambiguous) && (s.turn || rebounds.some(r => r.rise > 2*r.r && r.fall > r.r))) {
        clear.set(s.view,{ id:null, ball:p, time:s.time, strength:.3 })
      }
    }
    if (clear.size && this.team) {
      for (const view of this.views.values()) {
        const c = clear.get(view)
        if (c?.ball || c?.crossing || contacts.get(view)?.ambiguous) continue
        const ball = view.flightPoint(time)
        if (!ball) continue
        if (c) c.ball = ball
        else clear.set(view,{ id:null,ball,time,strength:0,support:true })
      }
    }
    // Preserve the last confirmed player for a later camera report of
    // the same kick. Only advance the reference on a separate impact.
    if (this.unresolved && time-this.unresolved.time >= MERGE_MS) {
      if (this.unresolved.contacts.size) {
        this.lastPlayer = this.unresolved.contacts
        this.passFrom = null
        this.lastDecision = this.unresolved.time
      }
      this.unresolved = null
    }
    const depthPass = this.team && this.depthPass(clear)
    const owner = this.team && !depthPass && this.resolvePlayer && this.sharedPlayer(clear,time)
    let change = !this.team || depthPass ? true : owner?.change ?? this.changed(clear)
    if (change === null && this.returnPass(clear,owner,time)) change = true
    const kind = change === null ? 'unknown' : change ? 'count' : 'repeat'
    // A flat or occluded kick can be reported twice, first by the motion
    // recovery path and then by a delayed camera. Leave the second chance
    // to identify the player, but only prompt for a correction once.
    if (change === null) {
      if (Math.abs(time-this.lastUnknown) < MERGE_MS) return
      this.lastUnknown = time
    }
    // An unresolved observation must not suppress a late, identifiable
    // contact from another view.
    if (change !== null) {
      this.unresolved = null
      this.lastDecision = time
      for (const hit of hits) hit.view.lastImpact = {time:hit.time,decision:time}
    }
    if (change) {
      this.passFrom = this.lastPlayer
      this.lastPlayer = clear
    }
    else if (change === null && [...clear.values()].some(c => c.id != null && !c.support && c.part !== 'hand') &&
        ([...this.lastPlayer.values()].every(c => c.id == null || c.support || c.overview ||
          c.crossing || c.part === 'player' && !c.measured) ||
          (time-this.lastDecision > 2*MERGE_MS && [...clear.values()].some(c => c.measured)))) {
      // Disjoint views can make it impossible to award this pass. A
      // measured recipient is still a valid reference for the next one.
      this.unresolved = { time,contacts:clear }
    } else if (change === false) {
      // Only carry forward cameras that can still see this player. An
      // old projection must not vote against a later observed exchange.
      for (const [view,c] of this.lastPlayer) {
        if (time-c.time > 2300) this.lastPlayer.delete(view)
      }
      for (const [view,c] of clear) {
        if (c.id != null && !c.support || !this.lastPlayer.has(view)) this.lastPlayer.set(view,c)
      }
    }
    const effect = scores.groin > .72 ? 'groin' : scores.face > .54 ? 'face' : null
    const part = !effect && best?.part === 'face' && signals.some(s => s.glancing) ? 'head' :
      !effect && ['hand','groin','face'].includes(best?.part) ? 'player' : best?.part
    report.kind = kind
    report.effect = effect
    // Renderers can constrain depth using the observed limb. A local
    // camera number is never a shared player number.
    if (best?.measured && !best.support && !best.ambiguous) {
      report.part=part
      if (this.views.size===1) report.localPlayer=best.id
    }
    report.evidence = kind === 'unknown' ? 'Player unclear' : kind === 'repeat' ? 'Same player' :
      hits.some(s => s.swing) ? 'High kick between camera views' :
      hits.some(s => s.bridge) ? 'Deflection across a gap' : 'Deflection · '+(part ?? 'player')
    if (owner) {
      report.player = owner.id
      report.identityConfidence = owner.confidence
    }
    this.onEvent({ kind, time, effect, part })
  }

  // When players line up, the foreground ball can cover a distant torso
  // or a bystander's wrist. Compare size over both flights to the same
  // torso. Require a second angle with an actual kick and a different
  // projection before overruling either a local or a shared player ID.
  depthPass(contacts) {
    if (contacts.size < 2) return false
    for (const [view,c] of contacts) {
      const a = this.lastPlayer.get(view)
      if (c.id == null || a?.id !== c.id || c.support || a.support ||
          !c.ball || !a.ball || !c.radius || !a.radius || !a.scale || !c.scale ||
          c.time-a.time < 400 || c.time-a.time > 1600 ||
          ![a,c].some(p => p.part === 'body' || p.part === 'hand')) continue
      const size = c.ball.r/a.ball.r, depth = (c.radius/a.radius)*(a.scale/c.scale)
      if (!(size < .62 && depth < .69 || size > 1/.62 && depth > 1/.69)) continue
      for (const [other,kick] of contacts) {
        const before = this.lastPlayer.get(other)
        if (other === view || !kick.measured || !['foot','leg'].includes(kick.part) ||
            !kick.ball || !before?.ball || Math.abs(before.time-a.time) > MERGE_MS) continue
        if (Math.abs(kick.ball.x-before.ball.x) > 10*Math.max(kick.ball.r,before.ball.r) ||
            (kick.raised && before.part === 'player' && c.part === 'hand' && a.measured &&
              c.scale > 11*c.ball.r*view.aspect)) return true
      }
    }
    return false
  }

  sharedPlayer(contacts,time) {
    const matched = []
    let owner, strongest = 0, mapped = 0
    for (const [view,c] of contacts) {
      if (!c.measured) continue
      strongest = Math.max(strongest,c.strength)
      const link = this.resolvePlayer(view,c.id,c.poseTime)
      if (!Number.isInteger(link?.id) || !(link.confidence >= .8 && link.confidence <= 1) ||
          link.estimated || link.faded) continue
      if (owner && owner.id !== link.id) return null
      if (!owner || link.confidence > owner.confidence) {
        owner = {id:link.id,confidence:link.confidence,time}
      }
      mapped = Math.max(mapped,c.strength)
      matched.push(c)
    }
    if (!owner || mapped < .75*strongest) return null
    const prior = [...this.lastPlayer.values()].find(c => c.owner?.time === this.lastDecision)?.owner
    if (prior && time-prior.time <= 2300) {
      owner.change = owner.id !== prior.id
      // Fall back to the local evidence if alignment would split a stable
      // player track or merge two players seen together in the same view.
      for (const [view,c] of contacts) {
        const a = this.lastPlayer.get(view)
        if (!a?.measured || !c.measured || Math.abs(a.time-prior.time) > MERGE_MS) continue
        if (owner.change && a.id === c.id) return null
        if (!owner.change && a.id !== c.id &&
            (a.visibleIds?.includes(c.id) || c.visibleIds?.includes(a.id))) return null
      }
    }
    // Snapshot the match. A later reassignment must not change a previous
    // call, and invalidating a camera removes just its own evidence.
    for (const c of matched) c.owner = owner
    return owner
  }

  // A -> B -> A. One camera can miss the middle kick entirely. Its
  // measured return to A needs either a shared room identity or a second
  // angle that tracked A and B together and witnessed the pass to B.
  returnPass(clear,owner,time) {
    if (!this.passFrom || time-this.lastDecision <= 400) return false
    for (const [view,c] of clear) {
      const from = this.passFrom.get(view)
      if (!from || !c.measured || from.id !== c.id) continue
      if (owner && from.owner?.id === owner.id && time-from.time < 3000 &&
          [...this.lastPlayer.values()].some(p => p.measured && p.swing)) return true
      if ((owner && from.owner?.id !== owner.id) || !from.measured || !c.raised || time-from.time >= 2000 ||
          this.lastPlayer.has(view)) continue
      for (const [angle,to] of this.lastPlayer) {
        const a = this.passFrom.get(angle)
        if (a?.ball && to.ball && !a.support && !to.support && Number.isInteger(a.id) && a.id >= 0 &&
            Number.isInteger(to.id) && to.id >= 0 &&
            a.id !== to.id && a.visibleIds?.includes(to.id) &&
            Math.abs(a.time-from.time) < MERGE_MS && Math.abs(to.time-this.lastDecision) < MERGE_MS) return true
      }
    }
    return false
  }

  changed(clear) {
    if (!this.lastPlayer.size) return clear.size ? true : null
    const known = map => new Map([...map].filter(([,c]) => c.id != null))
    const previous = known(this.lastPlayer), current = known(clear)
    // A projected bystander's hand can have the smallest pixel distance
    // in the room. When another angle sees the two actual players together
    // and the ball switches between them, favour that evidence. Conflicting
    // direct observations still go through the ordinary weighted vote.
    let distinct = false, stable = false
    for (const [view,c] of current) {
      const prior = previous.get(view)
      if (!prior || c.time-prior.time > 2300 || c.support || prior.support) continue
      // When the players line up, the ball can cross between two
      // simultaneously visible people with almost no sideways movement.
      // A large change of scale corroborates the local switch in depth.
      if (c.id !== prior.id && c.id >= 0 && prior.id >= 0 && c.ball && prior.ball &&
          c.time-prior.time > 400 && c.time-prior.time < 1500 &&
          (c.visibleIds?.includes(prior.id) || prior.visibleIds?.includes(c.id)) &&
          Math.min(c.ball.r,prior.ball.r) < .56*Math.max(c.ball.r,prior.ball.r) &&
          c.hips && prior.hips && Math.abs(c.hips.x-prior.hips.x) > Math.max(c.scale,prior.scale)) distinct = true
      if (c.id === prior.id) {
        if (c.measured && prior.measured) stable = true
      } else if (c.id >= 0 && prior.id >= 0 && (c.measured || prior.measured) &&
          c.distance <= 1.1 && prior.distance <= 1.1 && c.part !== 'hand' && prior.part !== 'hand' &&
          (c.visibleIds?.includes(prior.id) || prior.visibleIds?.includes(c.id))) distinct = true
    }
    if (distinct && !stable) return true
    // A broad person box can switch IDs when a bystander walks through
    // it. Prefer a consistent local pose track at both endpoints if the
    // only votes for a pass are from such boxes.
    let repeat = false, pass = false, overviewChange = false
    for (const [view,c] of current) {
      const a = previous.get(view)
      if (!a || c.time-a.time>1500) continue
      if (a.overview || c.overview) {
        if (a.id !== c.id) overviewChange = true
        continue
      }
      if (c.id<0 || a.id<0) continue
      if (a.id !== c.id) pass = true
      else if (a.ball && c.ball && (a.raised && c.raised || !a.support && !c.support) &&
          Math.abs(a.ball.x-c.ball.x) < (a.raised && c.raised ? 10 : 6)*Math.max(a.ball.r,c.ball.r) &&
          Math.min(a.ball.r,c.ball.r) > .7*Math.max(a.ball.r,c.ball.r)) repeat = true
    }
    if (repeat && !pass && overviewChange) return false
    const change = previous.size && current.size ? differentPlayer(previous,current) : null
    if (change || (change === false && [...current].some(([view,c]) => {
      const before = previous.get(view)
      return before && !c.support && !before.support && c.part !== 'player' && before.part !== 'player'
    }))) return change
    let wideViews = 0, depthChange = false
    for (const [view,c] of clear) {
      const prior = this.lastPlayer.get(view)
      if (!prior?.ball || !c.ball || c.time-prior.time > 2300) continue
      const body = c.id == null ? prior : c
      const other = body === c ? prior : c
      const player = view.at(other.time).find(p => p.id === body.id) ?? body
      const radius = Math.max(prior.ball.r,c.ball.r)
      const separation = Math.abs(prior.ball.x-c.ball.x)/radius
      if (!stable && c.time-prior.time > 400 && c.time-prior.time < 1600 && separation > 6 &&
          (prior.measured && prior.id === c.excluded || c.measured && c.id === prior.excluded)) return true
      if (separation > 8) wideViews++
      const sizeRatio = Math.min(prior.ball.r,c.ball.r)/radius
      // When one camera only saw the departing ball, a second camera can
      // still confirm the sender. A sustained pass across the first image
      // to a measured head is stronger than the recipient's hip position
      // projected back to a frame in which they weren't visible.
      if (separation > 12 && prior.support && prior.id == null && c.measured &&
          c.part === 'head' && c.time-prior.time > 400 && c.time-prior.time < 1500 &&
          c.ball.confidence > .7 && prior.ball.confidence > .7 &&
          [...previous.values()].some(p => p.measured && Math.abs(p.time-prior.time) < MERGE_MS) &&
          !view.at(prior.time).some(p => p.id === c.id) && view.flightSteps(c.time) >= 3) return true
      // One camera can see almost no horizontal displacement on a pass
      // directly towards it. Require independent lateral travel as well.
      if (separation <= 8 && sizeRatio < .58 && c.time-prior.time > 400 &&
          !prior.support && !c.support && (prior.measured || c.measured)) depthChange = true
      if (prior.id != null && prior.id === c.id && !prior.support && !c.support &&
          (prior.part === 'player' || c.part === 'player')) {
        // A foreground player can hide a second one. A loose torso match
        // at the wrong depth should not turn their pass into a repeat.
        // Conversely, following the same moving player across the picture
        // does not change ownership just because the ball travelled far.
        const ratio = c.radius && prior.radius &&
          Math.min(c.radius,prior.radius)/Math.max(c.radius,prior.radius)
        const overlap = [prior,c].some(p => p.part === 'player' &&
          p.scale > 11*p.ball.r*view.aspect)
        if (c.time-prior.time > 400 && overlap && sizeRatio < .56 && ratio && ratio < .66) return true
        if (prior.overview && prior.scale > 14*prior.ball.r*view.aspect &&
            [...clear.values()].some(p => p.measured && p.swing) && c.time-prior.time > 500) return true
        if (prior.measured && c.part === 'player' && !c.measured && separation > 10 &&
            c.time-prior.time > 400 && c.hips && c.ball.y < c.hips.y-1.6*c.scale &&
            [...clear.values()].some(p => p.measured && p.swing)) return true
        if (!overlap && sizeRatio > .65) continue
      }
      // When the two players line up, separation in depth can be much
      // larger than the distance between their projected contact points.
      if (c.time-prior.time > 400 && sizeRatio < .53 &&
          (c.raised || prior.raised || c.measured && prior.support || separation > 5)) return true
      if (player.hips) {
        const reach = Math.abs(other.ball.x*view.aspect-player.hips.x)/player.scale
        if (reach > 1.55 && separation > 6) return true
      } else if (separation > 14) return true
    }
    return wideViews >= 2 || (wideViews === 1 && depthChange) ? true : change
  }
}
