import { calibrationReport } from './calibrate.js'
import { atTime, intersectRays, minimumPairs, paired } from './ball-geometry.js'

// A single laptop worker for all pairs. There is at most one outstanding
// job per phone. Inputs contain only numbers from the ball detector.
export class CalibrationWorker {
  jobs=new Map()
  next=0

  submit(a,b,done) {
    if (typeof Worker==='undefined' || this.disabled) {
      const {fit,report}=calibrationReport(a,b)
      return done(fit,report)
    }
    const id=++this.next
    try {
      if (!this.worker) {
        const worker=this.worker=new Worker(new URL('./calibration-worker.js',import.meta.url),{type:'module'})
        worker.onmessage=({data:{id,fit,report}})=>{
          const receive=this.jobs.get(id)
          this.jobs.delete(id)
          receive?.(fit,report)
        }
        worker.onerror=()=>this.stop(true)
      }
      this.jobs.set(id,done)
      this.worker.postMessage({id,a,b})
    } catch {
      this.jobs.delete(id)
      this.stop(true)
      done(null)
    }
  }

  stop(disabled=false) {
    this.worker?.terminate()
    this.worker=null
    this.disabled=disabled
    for (const receive of this.jobs.values()) receive(null)
    this.jobs.clear()
  }
}

export function readRays(cam,now) {
  const list=cam.rays,frames=cam.log.frames
  let i=frames.length
  while (i && frames[i-1].t>cam.readAt && now-frames[i-1].t<26000) i--
  for (;i<frames.length;i++) {
    const f=frames[i],r=f.ray,last=list.at(-1)
    if (!r || f.ballEstimated || r.c<.53 || r.t!==f.t) continue
    // Repeated preview tiles and timestamp duplicates are one exposure.
    if (last && (r.t<=last.t || Math.hypot(r.x-last.x,r.y-last.y)<.002)) continue
    list.push(r)
  }
  cam.readAt=frames.at(-1).t
  while (list.length && (now-list[0].t>26000 || list.length>360)) list.shift()
}

const compatible=(a,b)=>Math.hypot(...a.pose.slice(0,3).map((v,i)=>v-b.pose[i]))<1 &&
  Math.abs(Math.sin((a.pose[3]-b.pose[3])/2))<.15 &&
  Math.abs(a.pose[4]-b.pose[4])<.24 && Math.abs(a.pose[5]-b.pose[5])<.22 &&
  Math.abs(a.offset-b.offset)<55

export class BallCalibration {
  start=-Infinity
  lastSolve=-Infinity
  lastProgress=-Infinity
  lastEnd=-Infinity
  checked=-Infinity
  misses=0
  version=0
  report={state:'collecting',pairs:0}

  accept(next) {
    if (!next) return
    if (this.pending && next.last-this.pending.last>10000) this.pending=null
    const old=this.fit
    if (old && compatible(old,next)) {
      // Keep the better validated solution while the camera is stationary.
      if (next.error+.14*(1-next.support)<old.error+.14*(1-old.support) ||
          next.last-old.last>10000) this.fit=next
      this.pending=null
      return
    }
    // A single short arc can give a convincing but incorrect pose. Demand
    // a consistent second solve with additional captures before enabling it.
    if (this.pending && compatible(this.pending,next) && next.last>this.pending.last+700) {
      this.fit=next
      this.pending=null
      this.hit=null
      this.misses=0
    } else if (!this.pending || next.last>this.pending.last+700) this.pending=next
  }

  reset(t) {
    this.version++
    this.fit=this.hit=this.pending=null
    this.misses=0
    this.start=t
    this.report={state:'relearning',pairs:0}
  }

  update(a,b,t,solver) {
    if (this.fit && t-this.checked>15000) this.reset(t)
    const end=Math.min(a.at(-1)?.t,b.at(-1)?.t)
    if (!this.busy && t-this.lastSolve>=1300 && end>this.lastEnd && t-end<1000) {
      const left=a.filter(r=>r.t>this.start),right=b.filter(r=>r.t>this.start)
      if (Math.min(left.length,right.length)<minimumPairs) {
        if (t-this.lastProgress>=350) {
          this.lastProgress=t
          this.report={state:'collecting',pairs:paired(left,right,0).length}
        }
      } else {
        this.lastSolve=t
        this.lastEnd=end
        this.busy=true
        const version=this.version
        solver.submit(left,right,(fit,report)=>{
          this.busy=false
          if (this.version!==version) return
          if (report) this.report=report
          if (!fit) return
          const acquiring=!this.fit
          this.accept(fit)
          if (this.fit && acquiring) this.checked=t-350
        })
      }
    }
    const fit=this.fit
    if (!fit || !a.length || !b.length) return
    const time=Math.min(a.at(-1).t,b.at(-1).t+fit.offset)
    if (time<=this.checked || t-time>300) return
    const x=atTime(a,time),y=atTime(b,time-fit.offset)
    if (!x || !y || Math.abs(x.t-y.t-fit.offset)>25) return
    this.checked=time
    const hit=intersectRays(fit,x,y)
    if (!hit || hit.miss>.27 || Math.abs(Math.log(x.z/hit.z))>.45 ||
        Math.abs(Math.log(y.z/hit.otherZ))>.5) {
      this.hit=null
      if (++this.misses>=8) this.reset(time)
      return
    }
    this.misses=Math.max(0,this.misses-2)
    this.hit={...hit,time,x}
  }
}

// The existing player mapper uses upright floor coordinates. Use this
// approximation only until independent standing-player alignment is ready.
export function floorPose(fit) {
  if (!fit) return null
  const [tx,,tz,yaw,,,scale]=fit.pose
  return {tx,tz,cos:Math.cos(yaw),sin:Math.sin(yaw),scale,quality:.62}
}

// During a reference-camera occlusion there is no second ray to intersect.
// Transform the phone's own filtered range into the reference coordinates,
// including pitch and roll. A single view is never tagged as triangulated.
export function projectPhone(fit,frame,reference) {
  if (!fit || !frame.ray || !reference || frame.ballEstimated || !frame.ball) return
  const {x,y}=frame.ray
  const [tx,ty,tz,,,,k]=fit.pose,m=fit.matrix,d=frame.ball[2]
  const level=(reference.horizon-.5)/reference.focal
  const z=tz+d*(m[6]*x+m[7]*y+m[8]*k)
  const h=reference.cameraHeight+ty+level*tz
  const up=h+d*(m[3]*x+m[4]*y+m[5]*k)+level*(z-tz)
  if (!(z>.3 && z<10 && up>-.18 && up<4.8 && h>-.15 && h<4.5)) return
  return {position:[tx+d*(m[0]*x+m[1]*y+m[2]*k),Math.max(.082,up),z],
    fit:floorPose(fit),height:h}
}

// Depth from intersecting rays takes precedence over apparent ball size.
// During transport delay, carry only a rapidly decaying range correction.
// Never move the primary bearing to where the ball was in an older image.
export function stereoDepth(cameras,frame) {
  if (!frame.ray || !frame.ball || frame.ballEstimated) return
  const candidates=[]
  for (const cam of cameras) {
    const hit=cam.calibration?.hit
    if (!hit) continue
    const age=frame.t-hit.time
    if (age<0 || age>145 || Math.hypot(frame.ray.x-hit.x.x,frame.ray.y-hit.x.y)>.23) continue
    // Compare against the filtered range at the time of the crossing.
    // Using an older absolute z here would drag a moving ball backwards.
    const earlier=age>0 && cameras[0].log?.frames.findLast(f=>f.t<=hit.time && f.ball && !f.ballEstimated)
    const depth=hit.z-(earlier && hit.time-earlier.t<90 ? earlier.ball[2] : frame.ball[2])
    if (Math.abs(depth)>1.65) continue
    const weight=hit.sine*(1-hit.miss/.28)*(1-age/160)
    if (weight>.12) candidates.push({depth,weight,age})
  }
  if (!candidates.length) return
  candidates.sort((a,b)=>b.weight-a.weight)
  const best=candidates[0]
  let total=0,delta=0
  for (const c of candidates) {
    if (Math.abs(c.depth-best.depth)>.55) {
      if (c.weight>best.weight*.68) return
      continue
    }
    total+=c.weight
    delta+=c.weight*c.depth
  }
  const [x,y,z,confidence]=frame.ball,h=frame.sight[1]
  const factor=1+Math.max(-1,Math.min(1,delta/total))*Math.min(.9,total)/z
  const up=y<=.082 ? .082 : Math.max(.082,h+(y-h)*factor)
  return {ball:[x*factor,up,z*factor,confidence],triangulated:best.age<=25}
}

// A phone packet can complete the triangle after we have moved on to the
// next laptop exposure. Give the display buffer that crossing exactly once,
// tied to the earlier measured position. Keep the live tracker immutable.
export function delayedStereo(cameras,history,t) {
  let matches
  for (const cam of cameras) {
    const hit=cam.calibration.hit
    if (!hit || hit===cam.reportedHit) continue
    cam.reportedHit=hit
    const weight=hit.sine*(1-hit.miss/.28)
    if (weight<.3 || t-hit.time>210 || cameras[0].frame.t-hit.time<=25) continue
    let target,delta=25
    for (let i=history.length-1;i>=0 && history[i].t>=hit.time-24;i--) {
      const f=history[i]
      if (f.cut) break
      const dt=Math.abs(f.ballTime-hit.time)
      if (dt<delta && f.ball && !f.ballEstimated && f.sight?.[0]===0 && f.sight[2]===0) {
        target=f
        delta=dt
      }
    }
    if (!target || target.triangulated) continue
    const [x,,z]=target.ball
    if (Math.abs(x/z-hit.x.x)>.065 || Math.abs(z-hit.z)>1.25) continue
    matches ??=[]
    matches.push({name:cam.view.name,time:hit.time,target:target.t,depth:hit.z,weight})
  }
  return matches
}
