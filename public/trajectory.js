// Display coordinates only. Nothing here creates a detector sample,
// a pose, a reversal or a point for the referee.
const g=9.81, floor=.082
const round=x=>Math.round(x*1000)/1000
const length=(a,b)=>Math.hypot(a[0]-b[0],a[1]-b[1],a[2]-b[2])
const cap=(x,n)=>Math.max(-n,Math.min(n,x))

export class Flight {
  // Use measured capture times. A 30 Hz laptop can reuse the same phone
  // observation several times, which must not reset velocity to zero.
  measure(p,t) {
    const dt=(t-this.time)/1000
    if (dt<=0) return
    const previous=this.point
    if (!previous || dt>.26 || length(previous,p)>.24+dt*13) {
      this.velocity=null
    } else {
      const velocity=[]
      for (let i=0;i<3;i++) {
        const vertical=i===1
        const gravity=vertical && p[1]>.15 ? g : 0
        const speed=(p[i]-previous[i])/dt-gravity*dt*.5
        const prior=this.velocity ? this.velocity[i]-gravity*dt : speed
        // A kick changes direction rapidly. Depth from apparent radius
        // has much more jitter than image height and needs more damping.
        const gain=vertical && speed*prior<0 ? .9 : i===2 ? .33 : .65
        velocity.push(cap(prior+(speed-prior)*gain,vertical ? 8 : 6))
      }
      this.velocity=velocity
    }
    this.point=p
    this.time=t
  }

  predict(t) {
    const p=this.point,v=this.velocity,dt=(t-this.time)/1000
    if (!p || !v || dt<=0 || dt>.18) return null
    const y=p[1]+dt*v[1]-(p[1]>.15 ? g*dt*dt/2 : 0)
    // Never invent a bounce or draw a ball travelling through the floor.
    if (y<floor-.08) return null
    return [round(p[0]+dt*v[0]),round(Math.max(floor,y)),round(p[2]+dt*v[2]),0]
  }
}

// Combine two bearing lines only if their intersection is well conditioned
// and agrees with the independent size estimates. Parallel phone views or
// an uncertain floor fit should not pull a point far along the viewing ray.
function intersect(a,b) {
  const {tx:x,tz:z}=a.fit
  const u=a.p[0]-x,v=a.p[2]-z,r=b.p[0]-b.fit.tx,s=b.p[2]-b.fit.tz
  const det=u*s-r*v
  if (Math.abs(det)<.42*Math.hypot(u,v)*Math.hypot(r,s)) return
  const k=((b.fit.tx-x)*s-(b.fit.tz-z)*r)/det
  const px=x+k*u,pz=z+k*v
  if (k<.7 || k>1.3 || Math.hypot(b.p[0]-px,b.p[2]-pz)>1.05) return
  return [px,pz]
}

// A ball only a few pixels wide has very unreliable apparent depth. If
// that would put it behind the reference camera, keep its measured bearing
// only when it passes through the visible playing area. The result is a
// marked estimate and never a contact or an alignment anchor.
function depthAlongRay(p,fit,players,previous) {
  const u=p[0]-fit.tx,v=p[2]-fit.tz
  const size=Math.hypot(u,v)
  let far=0
  for (const player of players) {
    if (player.faded) continue
    const hip=player.k[23] ?? player.k[24]
    if (!hip) continue
    const dx=hip[0]-fit.tx,dz=hip[2]-fit.tz
    if (Math.abs(dx*v-dz*u)>size*1.25) continue
    far=Math.max(far,(u*dx+v*dz)/size)
  }
  if (previous) {
    const dx=previous[0]-fit.tx,dz=previous[2]-fit.tz
    // At a crossing several players can be near one bearing. Preserve
    // depth from the last fix rather than switching between those people.
    if (Math.abs(dx*v-dz*u)<size*1.1) far=(u*dx+v*dz)/size
  }
  if (!far || far>size || far<.38*size) return false
  p[0]=fit.tx+u*far/size
  p[2]=fit.tz+v*far/size
  return true
}

export class SharedFlight extends Flight {
  sample(observations,t,players=[]) {
    const out=this.combine(observations,t,players)
    if (!out.ball) return out
    const dt=t-this.visibleAt
    const gap=this.lastVisible ? length(out.ball,this.lastVisible) : 0
    // A blank frame must not defeat the gate. An isolated false target
    // must not become the next velocity, either. Require an independent
    // second capture before accepting a conflicting new position.
    if (dt>0 && dt<440 && gap>.62+.011*dt) {
      const step=out.ballTime-this.time
      const following=step>0 && step<195 && length(this.point,out.ball)<.22+.009*step
      if (out.ballEstimated) return {ball:null}
      const age=out.ballTime-this.pending?.time
      if (!following && !(age>0 && age<210 && length(out.ball,this.pending.ball)<.28+.011*age)) {
        this.pending={ball:out.ball,time:out.ballTime}
        return {ball:null}
      }
    }
    if (!out.ballEstimated) {
      this.pending=null
      this.primary=out.primary
      this.bearing=null
      this.measure(out.ball,out.ballTime)
      delete out.primary
    } else if (out.bearingTime!=null) {
      this.bearing ??= new Flight()
      this.bearing.measure(out.ball,out.bearingTime)
      delete out.bearingTime
    }
    if (dt>0 && dt<440 && gap>.011*dt) {
      out.ball=out.ball.map((v,i)=>i===3 ? v :
        round(this.lastVisible[i]+(v-this.lastVisible[i])*.011*dt/gap))
      if (gap-.011*dt>.30) {
        out.ball[3]=0
        out.ballEstimated=true
      }
    }
    this.lastVisible=out.ball
    this.visibleAt=t
    return out
  }

  combine(observations,t,players) {
    const points=[]
    for (const {ball,fit,primary,time,height,triangulated,position} of observations) {
      if (time<=this.time || t-time>135 || ball[3]<.42) continue
      const [x,y,z,confidence]=ball
      const p=position ?? [fit.tx+fit.scale*(fit.cos*x-fit.sin*z),y,
        fit.tz+fit.scale*(fit.sin*x+fit.cos*z)]
      const estimate=p[2]<.15 && !primary && z>5 && fit.quality>=.42
      if (estimate && !depthAlongRay(p,fit,players,t-this.visibleAt<275 ? this.lastVisible : null)) continue
      if (p[2]<.15 || p[2]>10 || Math.abs(p[0])>7 || p[1]>5) continue
      const elapsed=time-this.time
      const delta=this.point ? length(this.point,p) : 0
      if (elapsed<280 && delta>.45+.012*elapsed) continue
      const expected=this.predict(time)
      const miss=expected ? length(expected,p) : 0
      // Suppress a distant, inconsistent phone as a player obscures the
      // laptop. Prefer a smooth handoff across cameras with a good fit.
      if (!primary && expected && miss>.48+.009*elapsed) continue
      const w=confidence*fit.quality*(primary ? 1.65 : estimate ? .28 : 1)/(1+miss*1.35+(t-time)/110)
      points.push({p,time,fit,w,primary,confidence,estimate,height,triangulated})
    }
    if (!points.length) {
      const ball=this.bearing?.predict(t) ?? this.predict(t)
      if (!ball && this.point && t-this.time<=110 && !this.velocity) {
        return {ball:[...this.point.slice(0,3),0],ballEstimated:true}
      }
      return ball ? {ball,ballEstimated:true} : {ball:null}
    }
    const best=points.sort((a,b)=>b.w-a.w)[0]
    if (best.estimate) {
      // Height and direction are still observed. Coast a brief dropout
      // without contaminating the velocity of the measured 3D flight.
      return {ball:[...best.p.map(round),0],ballEstimated:true,bearingTime:best.time}
    }
    let [x,y,z]=best.p,weight=best.w
    for (const other of points.slice(1)) {
      if (other.estimate) continue
      const dt=Math.abs(other.time-best.time)
      if (dt>85 || length(best.p,other.p)>1.15 || Math.abs(best.p[1]-other.p[1])>.72) continue
      const w=other.w*(1-dt/100)
      const k=w/(weight+w)
      weight+=w
      x+=k*(other.p[0]-x)
      y+=k*(other.p[1]-y)
      z+=k*(other.p[2]-z)
      if (dt>50 || Math.min(best.fit.quality,other.fit.quality)<.65) continue
      const crossing=intersect(best,other)
      if (!crossing) continue
      x+=k*(crossing[0]-x)
      z+=k*(crossing[1]-z)
    }
    const dt=best.time-this.time
    if (dt<220) {
      const expected=this.predict(best.time) ?? this.point
      const mix=best.primary===this.primary ? .12 : .4
      x+=mix*(expected[0]-x)
      z+=mix*(expected[2]-z)
      // Guard against a near-instant change of camera depth during a kick.
      const d=length(this.point,[x,y,z])
      const rate=Math.min(1,.011*dt/Math.max(.001,d))
      x=this.point[0]+rate*(x-this.point[0])
      y=this.point[1]+rate*(y-this.point[1])
      z=this.point[2]+rate*(z-this.point[2])
    }
    const ball=[round(x),round(y),round(z),best.confidence]
    const sight=[best.fit.tx,best.height ?? .93,best.fit.tz].map(round)
    return {ball,ballTime:best.time,primary:best.primary,sight,...(best.triangulated && {triangulated:true})}
  }
}
