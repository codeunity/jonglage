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

export class Room {
  constructor(aspect) {
    this.aspect = aspect
    this.focal = Math.max(.85,aspect*.67)
    this.cameraHeight = .93
    this.horizon = .5
    this.anchors = []
    this.players = new Map()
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
    const {aspect,focal,cameraHeight,horizon} = this
    const raw = limit(focal*torso/p.scale,1.05,9)
    const previous = this.players.get(p.id)
    // At a crossing a local tracker can hand the same number to a person
    // twice as far away. Do not animate an imaginary run between the two.
    const change = previous && Math.abs(Math.log(previous.raw/raw))
    const cut = change>.43 || (change>.15 && Math.abs(Math.log(previous.depth/raw))>.41)
    const old = cut ? null : previous
    const depth = old ? mix(old.depth,raw,.24) : raw
    const hipY = limit(cameraHeight+(horizon-p.hips.y)*depth/focal,.49,1.16)
    const k = []
    for (const i of joints) {
      const joint = p.points[i]
      if (!joint) continue
      const z = depth+limit(joint.z || 0,-1.2,1.2)
      const x = (joint.x-aspect/2)*z/focal
      const y = hipY+(p.hips.y-joint.y)*depth/focal
      k[i] = [x,y,z]
    }
    const feet = [27,28,31,32].map(i=>k[i]).filter(Boolean)
    const base = feet.length ? limit(Math.min(...feet.map(p=>p[1]))-.045,-.2,.25) : hipY-.94
    for (const i of joints) {
      if (!k[i]) continue
      k[i][1] = Math.max(.03,k[i][1]-base)
      const before = old?.k[i]
      if (before && t-old.t < 220) {
        const rate = i >= 13 && i <= 20 || i >= 25 ? .79 : .56
        k[i] = k[i].map((v,j)=>mix(before[j],v,rate))
      }
      k[i] = k[i].map(rounded)
    }
    const head = average(k[7],k[8]) ?? k[0]
    k[0] = head?.map(rounded) ?? null
    this.players.set(p.id,{t,raw,depth,k,id:p.id,shirt:p.shirt,seenAt:p.poseTime ?? t})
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
      else players.push({id,k:p.k,faded:t-p.t>200,shirt:p.shirt,seenAt:p.seenAt})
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
      position = [x,Math.max(radius,y),depth,limit(ball.confidence,0,1)].map(rounded)
    }
    return {t:Math.round(t),players,ball:position,anchored:this.anchors.length>=3}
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
    // The selected live view can sample up to 40 Hz, the background at 20 Hz.
    while (this.frames[0].t < cutoff || this.frames.length > 1201) this.frames.shift()
    while (this.events.length && this.events[0].time < this.frames[0].t) this.events.shift()
  }
}

// Ball and pose workers finish at different rates. Ease only the displayed
// coordinates between observations. Never insert estimates in the timeline,
// project past the newest sample or connect the ball through an occlusion.
export class LiveMotion {
  sample(frame,now) {
    const previous=this.target
    if (!previous || frame.t<previous.t || frame.t-previous.t>145) {
      this.poseTime=frame.t
      this.fromPlayers=this.fromBall=null
      return this.target=this.shown=frame
    }
    if (frame!==previous) {
      this.target=frame
      // Start on this refresh instead of waiting a whole additional tick.
      const start=now-16
      this.fromBall=frame.ball && this.shown.ball
      this.ballStart=start
      this.ballDuration=limit(frame.t-previous.t,1,50)
      // Room reuses the same joints until there is a new pose. An incoming
      // ball frame must not restart a transition already in progress.
      if (frame.players.some(p=>previous.players.find(q=>q.id===p.id)?.k!==p.k)) {
        this.fromPlayers=this.shown.players
        this.poseStart=start
        this.poseDuration=limit(frame.t-this.poseTime,1,75)
        this.poseTime=frame.t
      }
    }
    let {players,ball}=frame
    if (this.fromBall) {
      const f=(now-this.ballStart)/this.ballDuration
      if (f>=1) this.fromBall=null
      else ball=ball.map((v,i)=>i===3 ? v : mix(this.fromBall[i],v,f))
    }
    if (this.fromPlayers) {
      const f=(now-this.poseStart)/this.poseDuration
      if (f>=1) this.fromPlayers=null
      else players=players.map(p=>{
        const old=this.fromPlayers.find(q=>q.id===p.id)
        if (!old || old.faded || p.faded || old.k===p.k) return p
        const k=p.k.map((xyz,i)=>xyz && old.k[i] ?
          xyz.map((v,j)=>mix(old.k[i][j],v,f)) : xyz)
        return {...p,k}
      })
    }
    this.shown=players===frame.players && ball===frame.ball ? frame : {...frame,players,ball}
    return this.shown
  }
}

export function frameIndex(frames,t) {
  let lo=0, hi=frames.length
  while (lo < hi) {
    const m = (lo+hi)>>1
    if (frames[m].t <= t) lo=m+1
    else hi=m
  }
  return Math.max(0,lo-1)
}
