import { isImpact, refineFlight } from './reconstruction.js'

// Display only. Camera measurements and decisions keep their original timestamps.
const span = 200
const mix = (a,b,f) => a+(b-a)*f
const distance = (a,b) => Math.hypot(a[0]-b[0],a[1]-b[1],a[2]-b[2])
const joints = [0,11,12,23,24,13,14,15,16,19,20,25,26,27,28,31,32]
const parent = {13:11,14:12,15:13,16:14,19:15,20:16,25:23,26:24,27:25,28:26,31:27,32:28}

function continuous(a,b) {
  return a && b && !b.cut && b.t>a.t && b.t-a.t<=span &&
    a.fusion?.primary===b.fusion?.primary
}

export function ballStep(a,b) {
  return a?.ball && b?.ball && continuous(a,b) && distance(a.ball,b.ball)<.25+.015*(b.t-a.t)
}

// Use a late optical crossing only on its original exposure. Keep the
// observed bearing and bound the correction between adjacent samples.
function withStereo(frames) {
  const depths=new Map()
  for (let i=0;i<frames.length;i++) {
    if (!frames[i].delayedStereo) continue
    for (const {target,depth,weight} of frames[i].delayedStereo) {
      let j=i
      while (j>0 && frames[j].t>target && continuous(frames[j-1],frames[j])) j--
      const f=frames[j]
      if (j===i || f.t!==target || !f.ball || f.ballEstimated || f.triangulated || !f.sight) continue
      const old=depths.get(j)
      if (old===null) continue
      if (old && Math.abs(old.depth-depth)>.55) depths.set(j,null)
      else if (!old || weight>old.weight) depths.set(j,{depth,weight})
    }
  }
  if (!depths.size) return frames
  const out=frames.slice()
  for (const [j,hit] of depths) {
    if (!hit) continue
    const f=frames[j], [x,y,z,c]=f.ball, h=f.sight[1]
    const limit=.002*Math.min(90,j ? f.t-frames[j-1].t : 90,frames[j+1].t-f.t)
    const scale=1+Math.max(-limit,Math.min(limit,(hit.depth-z)*hit.weight))/z
    const up=y<=.082 ? .082 : Math.max(.082,h+(y-h)*scale)
    out[j]={...f,ball:[x*scale,up,z*scale,c],triangulated:true}
  }
  return out
}

// In a review we know where a briefly hidden ball actually reappeared.
// Replace a short forward projection only when the observed approach and
// departure agree with one uninterrupted flight. Never smooth over a kick.
export function reviewFrames(frames,events) {
  frames=withStereo(frames)
  let result=frames, before=-1, left=-1, event=0
  for (let i=0;i<frames.length;i++) {
    const b=frames[i]
    if (i && !continuous(frames[i-1],b)) before=left=-1
    if (!b.ball || b.ballEstimated) continue
    const a=frames[left],prev=frames[before]
    // The ball can be hidden exactly at a touch. Matching velocities on
    // either side alone don't establish that it flew through untouched.
    while (a && events?.[event] && (events[event].time<=a.t || !isImpact(events[event]))) event++
    if (a && i-left>1 && b.t-a.t<=330 && !(events?.[event]?.time<b.t) &&
        Math.min(a.ball[1],b.ball[1])>.22 && Math.min(a.ball[3],b.ball[3])>=.55 &&
        sameArc(prev,a,b,nextObservation(frames,i))) {
      if (result===frames) result=frames.slice()
      for (let j=left+1;j<i;j++) {
        const {t}=frames[j], f=(t-a.t)/(b.t-a.t)
        const ball=a.ball.slice(0,3).map((v,n)=>mix(v,b.ball[n],f))
        ball[1]+=4.905e-6*(t-a.t)*(b.t-t)
        result[j]={...frames[j],ball:[...ball,0],ballEstimated:true,ballTime:t}
      }
    }
    before=left
    left=i
  }
  return events ? refineFlight(result,events,i=>replaySample(result,i,result[i].t).players) : result
}

// A replay or phone handoff often alternates fixes and forecasts. A forecast
// is neither independent evidence for the next velocity nor a camera cut.
function nextObservation(frames,i) {
  for (let j=i+1;j<frames.length;j++) {
    const f=frames[j]
    if (!continuous(frames[j-1],f) || f.t-frames[i].t>span) break
    if (f.ball && !f.ballEstimated) return f
  }
}

function sameArc(prev,a,b,next) {
  const gravity=.00981
  const span=b.t-a.t
  if (prev && !ballStep(prev,a)) prev=null
  if (next && !ballStep(b,next)) return false
  // For a very short blink, a single supporting velocity suffices high
  // above the floor. Longer or lower gaps need both sides of the arc.
  const single=!prev || !next
  if (single && ((!prev && !next) || span>185 || Math.min(a.ball[1],b.ball[1])<.52)) return false
  if (distance(a.ball,b.ball)>.08+.009*span) return false
  for (let i=0;i<3;i++) {
    const g=i===1 ? gravity : 0
    const mean=(b.ball[i]-a.ball[i])*1000/span
    const error=(i===2 ? 3.5 : 2.25)*(single ? .78 : 1)
    if (Math.abs(mean)>8) return false
    for (const dir of [-1,1]) {
      const q=dir<0 ? prev : next
      if (!q) continue
      const ref=dir<0 ? a : b
      const dt=q.t-ref.t
      const predicted=mean-g*(dt+dir*span)/2
      const drift=(q.ball[i]-ref.ball[i])*1000-predicted*dt
      // Express uncertainty as a distance. A 3 cm error in two fixes
      // only 25 ms apart should not veto an otherwise clean trajectory.
      if (Math.abs(drift)>error*Math.abs(dt)+(i===2 ? 75 : 32)) return false
    }
  }
  return true
}

function poseStep(a,b,dt) {
  if (!a || !b || a.id!==b.id || !!a.faded!==!!b.faded || dt<=0 || dt>span) return false
  const left=a.k[23] ?? a.k[24], right=b.k[23] ?? b.k[24]
  return !left || !right || distance(left,right)<.32+.005*dt
}

// Monotonic cubic interpolation on each axis. A direction reversal has
// zero tangent. Uneven capture intervals cannot create an extra extremum.
function tangent(d,v) {
  return d*v>0 ? 2*d*v/(d+v) : 0
}

function point(a,b,f,prev,next,back,ahead) {
  const v=[]
  for (let i=0;i<3;i++) {
    const d=b[i]-a[i]
    const start=prev ? tangent(d,(a[i]-prev[i])*back) : d
    const end=next ? tangent(d,(next[i]-b[i])*ahead) : d
    v.push(a[i]+d*f+f*(1-f)*((start-d)*(1-f)-(end-d)*f))
  }
  return v
}

function pose(a,b,f,dt,prev,next,back,ahead) {
  const k=b.slice()
  for (const i of joints) {
    const x=a[i],y=b[i],j=parent[i]
    if (!x || !y) {
      // Avoid snapping a foot to the ground during a brief landmark dropout.
      // Carry its local offset for at most 100 ms while its parent is visible.
      const old=x ? a : b
      if (old[i] && old[j] && k[j] && (x ? f : 1-f)*dt<=100) {
        k[i]=old[i].map((v,n)=>v-old[j][n]+k[j][n])
        k[i][1]=Math.max(.03,k[i][1])
      } else k[i]=!j ? x ?? y : null
      continue
    }
    const p=k[i]=point(x,y,f,prev?.[i],next?.[i],back,ahead)
    if (!k[j] || !a[j] || !b[j]) continue
    // Swing each leg around its hip/knee rather than shrinking it as it
    // crosses the centre of the swing. Bound corrections near a pose flip.
    const length=mix(distance(x,a[j]),distance(y,b[j]),f)
    const actual=distance(p,k[j])
    if (actual<.015 || Math.abs(length-actual)<.002) continue
    const scale=Math.min(1.33,Math.max(.75,length/actual))
    for (let n=0;n<3;n++) p[n]=mix(k[j][n],p[n],scale)
    p[1]=Math.max(.03,p[1])
  }
  return k
}

function samePose(a,b) {
  if (a===b) return true
  // Legacy replay exports lost capture timestamps and array identity.
  for (const i of joints) {
    if (a[i]===b[i]) continue
    if (!a[i] || !b[i] || distance(a[i],b[i])>.001) return false
  }
  return true
}

// A fast ball worker can emit several frames with the same slower pose.
// Find actual keyframes on either side of the playhead for each player,
// independently. Look ahead for delayed results tagged with capture time.
function keys(frames,index,t,player) {
  const ball=!player
  let start=index
  while (start && frames[start-1].t>=t-2*span && continuous(frames[start-1],frames[start])) start--
  let prev,a,b,next
  for (let i=start;i<frames.length && frames[i].t<=t+3*span;i++) {
    const frame=frames[i]
    if (i>start && !continuous(frames[i-1],frame)) break
    const item=ball ? frame.ball : frame.players.find(p=>p.id===player.id)
    if (!item || (!ball && item.faded!==player.faded)) {
      if (i>=index) break
      prev=a=b=next=undefined
      continue
    }
    // Shared ball coordinates have already been filtered on the display
    // clock. A late phone fix can predate the last forecast. It must still
    // replace that forecast at the time the combined view accepted it.
    const stamp=ball ? (frame.fusion && (frame.ballEstimated || !frame.sight) ? frame.t : frame.ballTime) : item.seenAt
    let time=Number.isFinite(stamp) && Math.abs(stamp-frame.t)<=450 ? stamp : frame.t
    const last=b ?? a
    if (ball && frame.fusion && last && time<frame.t) {
      // The fusion gate limits distance on the frame clock. A late phone
      // sample can be just 2 ms newer than the forecast it supersedes.
      // Preserve the exposure time only as far as the shared speed bound
      // permits. Otherwise a 90 ms step gets drawn in a single paint.
      const earliest=last.time+distance(item,last.item)/.011
      time=time<=last.time ? frame.t : Math.min(frame.t,Math.max(earliest,time))
    }
    if (last && (time<=last.time || (!ball && stamp==null && samePose(item.k,last.item.k)))) continue
    const key={time,item,frame}
    if (time<=t) {
      prev=a
      a=key
    } else if (!b) b=key
    else { next=key; break }
  }
  if (!a || !b) return {a}
  const fits=(x,y)=>x && y && (ball ?
    y.time-x.time<=span && distance(x.item,y.item)<.25+.015*(y.time-x.time) :
    poseStep(x.item,y.item,y.time-x.time))
  if (!fits(a,b)) return {a}
  const dt=b.time-a.time
  if (!fits(prev,a)) prev=null
  if (!fits(b,next)) next=null
  return {a,b,dt,f:(t-a.time)/dt,prev:prev?.item,next:next?.item,
    back:prev && dt/(a.time-prev.time),ahead:next && dt/(next.time-b.time)}
}

export function replaySample(frames,index,t) {
  const frame=frames[index]
  if (!frame || t<frame.t || t-frame.t>span) return frame
  let {ball,ballEstimated,depthAdjusted}=frame
  if (ball) {
    const {a,b,prev,next,f,back,ahead}=keys(frames,index,t)
    if (a) {
      ball=a.item
      ballEstimated=a.frame.ballEstimated
      depthAdjusted=a.frame.depthAdjusted
      if (b && f) {
        ball=point(a.item,b.item,f,prev,next,back,ahead)
        ball.push(a.item[3])
        ballEstimated ||= b.frame.ballEstimated
        depthAdjusted ||= b.frame.depthAdjusted
      }
    }
  }
  const players=frame.players.map(p=>{
    const {a,b,prev,next,f,dt,back,ahead}=keys(frames,index,t,p)
    if (!a) return p
    const k=b && f ? pose(a.item.k,b.item.k,f,dt,prev?.k,next?.k,back,ahead) : a.item.k
    return k===p.k ? p : {...p,k}
  })
  return {...frame,t,ball,ballEstimated,depthAdjusted,players}
}

// The display runs a short distance behind the incoming capture clock.
export class LiveMotion {
  moving=new Map()

  // Pose packets arrive later than ball detections. Sample a short shared
  // history at one capture time, so that feet do not trail the ball by a
  // worker round trip. Neither scoring nor the raw video waits for this.
  window(frames,events,now) {
    const latest=frames.at(-1)
    if (!latest) return {frames,t:0}
    if (this.latest!==latest) {
      if (!continuous(this.latest,latest)) this.playhead=this.track=undefined
      this.latest=latest
      const ages=latest.players.filter(p=>!p.faded && Number.isFinite(p.seenAt))
        .map(p=>latest.t-p.seenAt).sort((a,b)=>a-b)
      const lag=ages[ages.length>>1] ?? 100
      const target=Math.min(210,Math.max(95,lag+45))
      this.delay=this.delay==null ? target : mix(this.delay,target,.12)
      const age=Math.max(0,Math.min(400,now-latest.t))
      this.transport=this.playhead==null ? age : mix(this.transport,age,.12)
      let start=frames.length-1
      while (start && latest.t-frames[start-1].t<1050 &&
          continuous(frames[start-1],frames[start])) start--
      this.recent=reviewFrames(frames.slice(start),events)
    }
    // Let the clock run between packets without walking backwards when
    // the measured latency increases, or running ahead of a stalled feed.
    const target=Math.max(this.recent[0].t,Math.min(latest.t,now-this.transport-this.delay))
    const step=Math.max(0,now-this.lastTick)
    this.playhead=this.playhead==null || target-this.playhead>250 ? target :
      Math.max(this.playhead,Math.min(target,this.playhead+step*1.14))
    this.lastTick=now
    return {frames:this.recent,t:this.playhead}
  }

  // A new phone packet revises the recent fit, sometimes right under the
  // playhead. A damped position/velocity observer follows those corrections
  // without delaying a constant-speed pass. Increase bandwidth during fast
  // play. History belongs only to this live view, never to the referee.
  present(frames,index,t) {
    const shown=replaySample(frames,index,t)
    if (!shown?.ball) {
      this.track=null
      return shown
    }
    const last=this.track,dt=(t-last?.t)/1000,p=shown.ball
    if (!last || dt<0 || dt>.12 || shown.fusion?.primary!==last.primary ||
        distance(last.p,p)>.55+dt*13) {
      this.track={t,p,primary:shown.fusion?.primary}
      return shown
    }
    if (!dt) return {...shown,ball:last.p}
    const velocity=last.velocity ?? [0,1,2].map(n=>(p[n]-last.p[n])/dt)
    const speed=Math.hypot(...velocity)
    const pole=Math.exp(-dt*(24+Math.min(16,speed*2.6)))
    const alpha=1-pole*pole,beta=(1-pole)**2
    const ball=p.slice()
    for (let n=0;n<3;n++) {
      const forecast=last.p[n]+velocity[n]*dt
      const error=p[n]-forecast
      ball[n]=forecast+alpha*error
      velocity[n]+=beta*error/dt
    }
    const step=distance(ball,last.p)
    if (step>dt*11) {
      for (let n=0;n<3;n++) {
        ball[n]=mix(last.p[n],ball[n],dt*11/step)
        velocity[n]=(ball[n]-last.p[n])/dt
      }
    }
    ball[1]=Math.max(.082,ball[1])
    this.track={t,p:ball,velocity,primary:last.primary}
    return {...shown,ball}
  }

  // Direct single-frame callers have no history to sample.
  sample(frame,now) {
    const previous=this.target
    if (frame!==previous) {
      this.target=frame
      if (!continuous(previous,frame)) {
        this.moving.clear()
        this.ball=null
        return this.shown=frame
      }
      const dt=frame.t-previous.t
      const start=now-16
      this.ball=ballStep(previous,frame) && this.shown.ball ?
        {from:this.shown.ball,start,duration:Math.min(dt,82)} : null
      for (const p of frame.players) {
        const old=previous.players.find(q=>q.id===p.id)
        if (old?.k===p.k && old.faded===p.faded) continue
        const from=this.shown.players.find(q=>q.id===p.id)
        // A second view can refine the position of the same captured pose.
        const elapsed=(p.seenAt ?? frame.t)-(old?.seenAt ?? previous.t) || dt
        if (!poseStep(from,p,elapsed)) this.moving.delete(p.id)
        else this.moving.set(p.id,{from:from.k,start,duration:Math.min(elapsed,84)})
      }
      for (const id of this.moving.keys()) {
        if (!frame.players.some(p=>p.id===id)) this.moving.delete(id)
      }
    }
    let {players,ball}=frame
    if (this.ball) {
      const f=(now-this.ball.start)/this.ball.duration
      if (f>=1) this.ball=null
      else ball=ball.map((v,i)=>i===3 ? v : mix(this.ball.from[i],v,f))
    }
    if (this.moving.size) {
      const samples=players.map(p=>{
        const move=this.moving.get(p.id)
        if (!move) return p
        const f=(now-move.start)/move.duration
        if (f>=1) {
          this.moving.delete(p.id)
          return p
        }
        return {...p,k:pose(move.from,p.k,f,move.duration)}
      })
      if (this.moving.size) players=samples
    }
    this.shown=players===frame.players && ball===frame.ball ? frame : {...frame,players,ball}
    return this.shown
  }
}
