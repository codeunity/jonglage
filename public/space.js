import { Flight } from './trajectory.js'

// Coordinates are right, up, away from the observing camera. Keep each
// camera in its own coordinate system until the alignment step. Preserve
// the original pose time so a held display frame never counts as a new sighting.
const limit = (x,lo,hi) => Math.max(lo,Math.min(hi,x))
const mix = (a,b,f) => a+(b-a)*f
const median = a => a.sort((x,y)=>x-y)[a.length>>1]
const rounded = x => Math.round(x*1000)/1000
const average = (a,b) => a && b ? a.map((v,i)=>(v+b[i])/2) : a ?? b
const torso = .51
const radius = .082
const joints = [0,7,8,11,12,13,14,15,16,19,20,23,24,25,26,27,28,31,32]
const parent = {13:11,14:12,15:13,16:14,19:15,20:16,25:23,26:24,27:25,28:26,31:27,32:28}

export class Room {
  constructor(aspect) {
    this.aspect = aspect
    this.focal = Math.max(.85,aspect*.67)
    this.cameraHeight = .93
    this.horizon = .5
    this.anchors = []
    this.players = new Map()
    this.flight = new Flight()
  }

  // Fit y(sole) ≈ horizon + cameraHeight / torsoLength * projectedTorso.
  // Learn from standing support at several distances. No fixed line in
  // image space can describe the floor. Estimates never control scoring.
  fit(people,t) {
    this.anchors = this.anchors.filter(a=>t-a.t < 4000).slice(-72)
    for (const p of people) {
      if (p.hips.y-p.shoulders.y < p.scale*.86) continue
      const feet = p.points.slice(27).filter(Boolean)
      if (!feet.length) continue
      const sole = Math.max(...feet.map(v=>v.y))
      const reach = (sole-p.hips.y)/p.scale
      if (reach < 1.34 || reach > 2.45 || sole > .992) continue
      this.anchors.push({t,sole,s:p.scale/torso})
    }
    const a = this.anchors
    if (!a.length) return
    const sx = a.reduce((n,k)=>n+k.s,0)/a.length
    const sy = a.reduce((n,k)=>n+k.sole,0)/a.length
    const variance = a.reduce((n,k)=>n+(k.s-sx)**2,0)
    if (variance/a.length > .001) {
      const slope = a.reduce((n,k)=>n+(k.s-sx)*(k.sole-sy),0)/variance
      if (slope > .38 && slope < 2.6) this.cameraHeight = mix(this.cameraHeight,slope,.05)
    }
    const horizon = median(a.map(k=>k.sole-this.cameraHeight*k.s))
    this.horizon = mix(this.horizon,limit(horizon,-.65,1.1),a.length < 6 ? .35 : .08)
  }

  project(p,t) {
    const {aspect,focal} = this
    if (p.shoulders.y-p.hips.y>.2*p.scale && p.points[0]?.y>p.hips.y) return
    const raw = limit(focal*torso/p.scale,1.05,9)
    const previous = this.players.get(p.id)
    const seenAt = p.poseTime ?? t
    const elapsed = previous ? Math.max(25,seenAt-previous.seenAt) : Infinity
    // At a crossing or deep bend a single partial torso can put a player
    // twice as far away. Wait for a second measurement before cutting to
    // a new depth. A held pose keeps its original observation timestamp.
    const change = previous && Math.abs(Math.log(previous.raw/raw))
    const cut = change>.43 || (change>.15 && Math.abs(Math.log(previous.depth/raw))>.41)
    if (cut && elapsed<210 && Math.abs(Math.log((previous.pending ?? previous.depth)/raw))>.20) {
      previous.pending = raw
      return
    }
    const old = cut ? null : previous
    const depth = old ? mix(old.depth,raw,.24) : raw
    // Position follows the filtered camera distance. Bound its effect on
    // limb lengths while someone runs towards or away from the camera.
    const span = limit(depth,raw*.92,raw*1.08)
    const feet = [27,28,31,32].map(i=>p.points[i]).filter(Boolean)
    const reach = feet.length ? (Math.max(...feet.map(f=>f.y))-p.hips.y)*span/focal+.045 : 0
    // If the only visible foot is raised, do not pin it to the floor or
    // drag the entire body down with the kick.
    const both = (p.points[27] || p.points[31]) && (p.points[28] || p.points[32])
    const planted = reach>.57 && (both || !old || reach>old.height-.15)
    const support = planted ? limit(reach,.60,1.15) : old ? mix(old.height,.94,.13) : .94
    const height = old && elapsed<220 ? mix(old.height,support,.56) : support
    const k = []
    for (const i of joints) {
      const joint = p.points[i]
      if (!joint) continue
      let z = depth+limit(joint.z || 0,-1.2,1.2)
      let x = ((joint.x-aspect/2)*z+(joint.x-p.hips.x)*(span-depth))/focal
      let y = height+(p.hips.y-joint.y)*span/focal
      const before = old?.k[i]
      if (before && elapsed<220) {
        // Use capture time to suppress small tremors while preserving a
        // fast kick or wrist movement, even if a worker finished late.
        // Its inferred depth is noisier than its measured image position.
        const priorY = before[1]+height-old.height
        const speed = Math.hypot(x-before[0],y-priorY,(z-before[2])*.3)*1000/elapsed
        const limb = i >= 13 && i <= 20 || i >= 25
        const rate = limb ? limit(1-Math.exp(-elapsed*(1+speed*1.5)/124),.3,.93) : .56
        x = mix(before[0],x,rate)
        y = mix(priorY,y,rate)
        z = mix(before[2],z,Math.min(rate,.69))
      }
      const base=k[parent[i]]
      if (base) {
        // Reject extreme monocular depth stretch while preserving the
        // measured direction of a kick. All lengths are in metres.
        const max=i>=31 || i===19 || i===20 ? .33 : i>=25 ? .62 : .48
        const size=Math.hypot(x-base[0],y-base[1],z-base[2])
        if (size>max) {
          x=mix(base[0],x,max/size)
          y=mix(base[1],y,max/size)
          z=mix(base[2],z,max/size)
        }
      }
      k[i] = [rounded(x),rounded(Math.max(.03,y)),rounded(z)]
    }
    const head = average(k[7],k[8]) ?? k[0]
    k[0] = head?.map(rounded) ?? null
    this.players.set(p.id,{t,raw,depth,k,height,id:p.id,shirt:p.shirt,appearance:p.appearance,seenAt})
  }

  step(t,pose,ball) {
    if (pose && pose.time !== this.lastPose && Math.abs(t-pose.time) < 450) {
      this.lastPose = pose.time
      this.fit(pose.people,t)
      for (const p of pose.people) this.project(p,t)
    }
    const players = []
    for (const [id,p] of this.players) {
      if (t-p.t > 380) this.players.delete(id)
      else players.push({id,k:p.k,faded:t-p.t>200,shirt:p.shirt,appearance:p.appearance,seenAt:p.seenAt})
    }
    let position = null
    if (ball && ball.r > 0) {
      // A radius change from motion blur is not an instantaneous depth jump.
      const distance = limit(radius*this.focal/(ball.r*this.aspect),1,9)
      const elapsed = t-this.ballTime
      const depth = elapsed < 260 ? mix(this.depth,
        limit(distance,this.depth-.18-.007*elapsed,this.depth+.18+.007*elapsed),.48) : distance
      this.depth = depth
      this.ballTime = t
      const x = (ball.x-.5)*this.aspect*depth/this.focal
      const y = this.cameraHeight+(this.horizon-ball.y)*depth/this.focal
      // When the ball passes a blue shoe, the new patch can be half its
      // diameter in a single frame. Keep the individual view available
      // for inspection but don't hand this low patch to another camera.
      if (elapsed<150 && this.flight.point?.[1]>.6 && y<.17 &&
          ball.r<this.lastRadius*.63 && ball.confidence<.7) {
        this.lowPatch={x:ball.x,r:this.lastRadius,until:t+900}
      }
      const patch=this.lowPatch
      if (patch && (t>patch.until || y>.34 || ball.r>patch.r*.84 ||
          Math.abs(ball.x-patch.x)>4*patch.r)) this.lowPatch=null
      this.lastRadius=ball.r
      position = [x,Math.max(radius,y),depth,limit(ball.confidence,0,1)].map(rounded)
      this.flight.measure(position,t)
    }
    const frame={t:Math.round(t),players,ball:position,anchored:this.anchors.length>=3}
    if (position) {
      frame.sight=[0,rounded(this.cameraHeight),0]
      // Retain the detector's optical bearing and angular size, before
      // depth smoothing, horizon estimation and floor clipping. These
      // numbers, never a reconstructed 3D position, train the rig.
      if (!this.lowPatch && ball.confidence>=.53) {
        const x=(ball.x-.5)*this.aspect/this.focal,y=(.5-ball.y)/this.focal
        const z=radius*this.focal/(ball.r*this.aspect)
        if (z>.75 && z<11 && Number.isFinite(x+y)) {
          frame.ray={t:frame.t,x,y,z,c:position[3]}
        }
      }
    }
    if (!position) {
      frame.ball=this.flight.predict(t)
      if (frame.ball) frame.ballEstimated=true
    }
    return frame
  }
}

// A fixed duration history lets the scoreboard keep running during a review.
// No camera images are retained.
export class Timeline {
  frames = []
  events = []
  add(frame) {
    this.frames.push(frame)
    const cutoff = frame.t-30000
    // A 25 ms minimum capture interval allows at most 40 Hz.
    while (this.frames[0].t < cutoff || this.frames.length > 1201) this.frames.shift()
    while (this.events.length && this.events[0].time < this.frames[0].t) this.events.shift()
  }
}

export { LiveMotion } from './playback.js'

export function frameIndex(frames,t) {
  let lo=0, hi=frames.length
  while (lo < hi) {
    const m = (lo+hi)>>1
    if (frames[m].t <= t) lo=m+1
    else hi=m
  }
  return Math.max(0,lo-1)
}
