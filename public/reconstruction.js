// Display processing only. Work on new frame objects so no smoothed
// position, limb association or inferred arc reaches tracking or scoring.
const gravity=4.905e-6 // half g in metres per millisecond squared
const norm=(a,b)=>Math.hypot(a[0]-b[0],a[1]-b[1],a[2]-b[2])
const clamp=(v,min,max)=>Math.max(min,Math.min(max,v))
const round=n=>Math.round(n*1000)/1000
const impacts=new Set(['count','repeat','unknown','ceiling','floor','hand','retrieved','lost'])
export const isImpact=event=>impacts.has(event.kind)
const bodyParts={
  foot:[31,32,27,28],leg:[31,32,27,28,25,26],
  head:[0],face:[0],shoulder:[11,12],body:[11,12,23,24]
}

// Forecasts that predate a detected kick keep falling. Replace only the
// outgoing side when two subsequent camera fixes confirm the rising path.
// The measured endpoints and incoming direction stay untouched.
function departure(frames,i,write) {
  const a=frames[i]
  let j=i+1
  for (;j<frames.length;j++) {
    const b=frames[j]
    if (b.cut || b.fusion?.primary!==a.fusion?.primary || b.t-a.t>270) return
    if (b.ball && !b.ballEstimated) break
  }
  const b=frames[j],c=frames[j+1]
  if (!c || j<=i+1 || c.ballEstimated || !reaches(b,c) || Math.min(b.ball[3],c.ball[3])<.5) return
  const dt=b.t-a.t
  const rise=b.ball[1]-a.ball[1]
  if (rise<.18 || c.ball[1]<b.ball[1]-.02 || norm(a.ball,b.ball)>.22+.009*dt) return
  const expected=rise/dt-gravity*dt
  const actual=(c.ball[1]-b.ball[1])/(c.t-b.t)+gravity*(c.t-b.t)
  if (Math.abs(actual-expected)>.0038) return
  for (let k=i+1;k<j;k++) {
    const f=frames[k],age=f.t-a.t
    const ball=a.ball.slice(0,3).map((v,n)=>round(v+(b.ball[n]-v)*age/dt))
    ball[1]+=gravity*age*(dt-age)
    write(k,{...f,ball:[...ball,0],ballEstimated:true,ballTime:f.t})
  }
}

function reaches(a,b) {
  const dt=b.t-a.t
  return dt>0 && dt<=200 && a.ball && b.ball && !b.cut &&
    a.fusion?.primary===b.fusion?.primary && norm(a.ball,b.ball)<.25+.015*dt
}

// A kick can occur between a real observation and a stale forecast.
// Find reversals on the measured track, including side passes and headers.
// Ignore depth alone because a blurred ball can change radius abruptly.
function deflection(frames,i) {
  const m=frames[i]
  if (m.ballEstimated || m.ball[3]<.55) return false
  const sides=[]
  for (const dir of [-1,1]) {
    let j=i
    for (;;) {
      const k=j+dir,f=frames[k]
      if (!f || Math.abs(f.t-m.t)>160 ||
          !(dir<0 ? reaches(f,frames[j]) : reaches(frames[j],f))) return false
      j=k
      if (f.ballEstimated || Math.abs(f.t-m.t)<40) continue
      const dt=stamp(f)-stamp(m)
      if (dir*dt<30 || f.ball[3]<.5) return false
      sides.push([(f.ball[0]-m.ball[0])*1000/dt,
        (f.ball[1]-m.ball[1]+gravity*dt*dt)*1000/dt])
      break
    }
  }
  const [[x,y],[u,v]]=sides
  if (x*u+y*v>=-1.5 || Math.hypot(u-x,v-y)<=4.4) return false
  // An isolated blue patch in free space is poor evidence of a turn.
  return m.players.some(p=>!p.faded && p.k.some(q=>q && norm(q,m.ball)<.55))
}

// Penalise velocity changes inconsistent with gravity over neighbouring
// intervals. Weight by their *actual* durations. A 25 ms forecast between
// widely spaced observations should sit much closer to the first one.
function settle(frames,stops) {
  const out=frames.slice()
  for (let i=1;i<frames.length-1;i++) {
    const a=frames[i-1],m=frames[i],b=frames[i+1]
    if (stops.has(i) || !reaches(a,m) || !reaches(m,b)) continue
    const left=m.t-a.t,right=b.t-m.t
    if (left+right>285) continue
    const f=left/(left+right),ball=m.ball.slice()
    const strength=(m.triangulated ? .22 : m.ballEstimated ? .84 : .54)*
      Math.min(1,75/Math.min(left,right))
    for (let n=0;n<3;n++) {
      let expected=(1-f)*a.ball[n]+f*b.ball[n]
      if (n===1 && Math.min(a.ball[n],m.ball[n],b.ball[n])>.18) expected+=gravity*left*right
      const limit=n===1 ? .075 : .16
      ball[n]+=clamp((expected-ball[n])*strength,-limit,limit)
    }
    out[i]={...m,ball}
  }
  return out
}

// A late phone fix has a different exposure time from the fused frame.
// Fit position + velocity on the exposure clock. Keep it on that clock for
// playback too, which would otherwise compensate the same delay twice.
function stamp(f) {
  const lag=f.t-f.ballTime
  return !f.ballEstimated && lag>=0 && lag<=150 ? f.ballTime : f.t
}

// Local linear regression on y + g t²/2. Using the centre sample as well
// as its neighbours avoids a leave-one-out sawtooth at high capture rates.
// The second pass discounts outliers with a bisquare residual weight. Use
// a wider noise scale along depth because it depends on apparent diameter.
function fit(frames,i,stops) {
  const frame=frames[i], p=frame.ball
  if (!p || stops.has(i) || i===0 || i===frames.length-1) return frame
  let first=i,last=i
  for (const dir of [-1,1]) {
    let j=i
    for (let count=0;count<8;count++) {
      const k=j+dir,other=frames[k]
      if (!other || !(dir>0 ? reaches(frames[j],other) : reaches(other,frames[j]))) break
      if (Math.abs(other.t-frame.t)>265) break
      if (dir<0) first=k
      else last=k
      if (stops.has(k)) break
      j=k
    }
  }
  if (first===i || last===i) return frame
  const origin=stamp(frame),airborne=p[1]>.22
  const samples=[]
  let left=false,right=false
  for (let j=first;j<=last;j++) {
    const f=frames[j],dt=stamp(f)-origin
    if (Math.abs(dt)>275) continue
    const [x,y,z,c]=f.ball
    const weight=(f.ballEstimated ? .075 : f.triangulated ? 1.6 : c ?? .7)/(1+(dt/172)**2)
    if (!f.ballEstimated) {
      if (dt<0) left=true
      if (dt>0) right=true
    }
    samples.push({dt,weight,x,y:y+(airborne ? gravity*dt*dt : 0),z})
  }
  if (!left || !right) return frame
  let x,y,z,vx,vy,vz
  for (let pass=0;pass<2;pass++) {
    let w=0,t=0,tt=0,sx=0,sy=0,sz=0,mx=0,my=0,mz=0
    for (const q of samples) {
      const dt=q.dt
      let k=q.weight
      if (pass) {
        const d=((q.x-x-vx*dt)/.33)**2+((q.y-y-vy*dt)/.28)**2+((q.z-z-vz*dt)/.58)**2
        k*=.08+.92*Math.max(0,1-d)**2
      }
      w+=k; t+=dt*k; tt+=dt*dt*k
      sx+=q.x*k; sy+=q.y*k; sz+=q.z*k
      mx+=q.x*k*dt; my+=q.y*k*dt; mz+=q.z*k*dt
    }
    const det=w*tt-t*t
    if (w<.4 || det<1) break
    x=(sx*tt-mx*t)/det; y=(sy*tt-my*t)/det; z=(sz*tt-mz*t)/det
    vx=(mx*w-sx*t)/det; vy=(my*w-sy*t)/det; vz=(mz*w-sz*t)/det
  }
  if (x==null) return frame
  const ball=p.slice(),expected=[x,y,z]
  for (let a=0;a<3;a++) {
    const gain=frame.ballEstimated ? .96 : frame.triangulated ? .36 : a===2 ? .86 : a===0 ? .74 : .62
    const limit=a===1 ? .13 : .28
    ball[a]=round(p[a]+clamp((expected[a]-p[a])*gain,-limit,limit))
  }
  ball[1]=Math.max(.082,ball[1])
  // Two consecutive predictions carry little information about speed.
  // A fit dominated by distant measurements can pull just one of them
  // forward, undoing the shared tracker's limit during a camera handoff.
  if (frame.ballEstimated) {
    for (const other of [frames[i-1],frames[i+1]]) {
      if (!other.ballEstimated) continue
      const step=Math.abs(frame.t-other.t)*.011
      if (norm(ball,other.ball)>Math.max(step,norm(p,other.ball))) return frame
    }
  }
  return {...frame,ball}
}

// Ball diameter is a poor ruler during a blurred kick. Compare real
// landmark positions to the camera ray, not to the nearest body in 3D.
// An incompatible limb, a missing ID or two plausible players veto the fit.
function contactOffset(frame,players,event) {
  const b=frame.ball,eye=frame.sight
  if (!eye || frame.ballEstimated || b[3]<.52 || b[1]<.14) return
  const id=frame.fusion ? event?.player : event?.localPlayer
  const part=event?.part
  const explicit=id!=null && bodyParts[part] && (!frame.fusion || event.identityConfidence>=.8)
  // Two views can agree on a kick or header before the player has a
  // stable room ID. Accept a unique projected body part in that case.
  // Never broaden a weak or disputed identity to include bystanders.
  const supported=id==null && event?.views>=2 && event.scores?.touch>=.75 &&
    ['leg','foot','head'].includes(part)
  if (event && !explicit && !supported && part && !['leg','foot','player'].includes(part)) return
  if (event && !explicit && event.scores?.touch<.62) return
  const joints=explicit || supported ? bodyParts[part] : bodyParts.leg
  const dx=b[0]-eye[0], dz=b[2]-eye[2], d=Math.hypot(dx,dz)
  if (d<1) return
  const candidates=[]
  for (const p of players) {
    if (p.faded || (id!=null && p.id!==id)) continue
    let best
    for (const j of joints) {
      const q=p.k[j]
      if (!q || (!explicit && q[1]<(supported ? .12 : .27))) continue
      const along=((q[0]-eye[0])*dx+(q[2]-eye[2])*dz)/d
      const scale=along/d
      if (scale<.54 || scale>1.55 || Math.abs(d-along)>1.85) continue
      const across=(q[0]-eye[0])*dz/d-(q[2]-eye[2])*dx/d
      const dy=q[1]-(eye[1]+(b[1]-eye[1])*scale)
      const error=Math.hypot(across,dy*.8)
      if (Math.abs(across)>(explicit ? .33 : supported ? .27 : .19) ||
          error>(explicit ? .41 : supported ? .32 : .22) ||
          Math.abs(q[1]-b[1])>(explicit ? .47 : supported ? .37 : .28)) continue
      const score=error+Math.abs(d-along)*.065
      if (!best || score<best.score) best={q,score,along}
    }
    if (best) candidates.push(best)
  }
  candidates.sort((a,b)=>a.score-b.score)
  const best=candidates[0]
  if (!best || candidates[1]?.score<best.score+.13) return
  const depth=best.along-d
  if (Math.abs(depth)<.16) return
  const gain=explicit ? .91 : supported ? .77 : event ? .65 : .46
  // Keep the observed azimuth. Permit a small height correction for an
  // uncertain horizon, leaving room for the ball and the shoe surface.
  return [dx*depth/d*gain,clamp((best.q[1]-b[1])*.64,-.18,.18),dz*depth/d*gain]
}

export function refineFlight(frames,events,playersAt) {
  const original=frames
  const stops=new Set(),offsets=new Map()
  let cursor=0
  for (let i=0;i<frames.length;i++) {
    const f=frames[i]
    if (!f.ball) continue
    while (cursor<events.length && events[cursor].time<f.t-105) cursor++
    let event
    for (let j=cursor;j<events.length && events[j].time<=f.t+105;j++) {
      const e=events[j]
      if (!isImpact(e)) continue
      if (!event || Math.abs(e.time-f.t)<Math.abs(event.time-f.t)) event=e
    }
    const a=frames[i-1],b=frames[i+1]
    // A downward extrapolation just after a real kick can look like a
    // second valley. Use a single boundary for the entire contact.
    if (event && ((f.cut && event.time<f.t) ||
        (a && Math.abs(a.t-event.time)<=Math.abs(f.t-event.time)) ||
        (b && Math.abs(b.t-event.time)<Math.abs(f.t-event.time)))) continue
    const valley=a && b && reaches(a,f) && reaches(f,b) &&
      a.ball[1]-f.ball[1]>.055 && b.ball[1]-f.ball[1]>.055
    if (!event && (!valley || f.ballEstimated || a.ballEstimated || b.ballEstimated)) {
      if (deflection(frames,i)) stops.add(i)
      continue
    }
    stops.add(i)
    if (event && !['count','repeat'].includes(event.kind)) continue
    if (event && Math.abs(event.time-f.t)<65 && (b?.ballEstimated || !b?.ball)) {
      departure(frames,i,(j,point)=>{
        if (frames===original) frames=frames.slice()
        frames[j]=point
      })
    }
    const delta=contactOffset(f,playersAt(i),event)
    if (delta) offsets.set(i,delta)
  }
  const out=settle(frames.map((_,i)=>fit(frames,i,stops)),stops)
  // Spread a depth correction over the neighbouring flight instead of
  // moving the ball to a foot for one frame and immediately back again.
  for (const [i,delta] of offsets) {
    const reach=clamp(245+norm(delta,[0,0,0])*175,300,550)
    for (const dir of [-1,1]) {
      let end=i
      while (true) {
        const j=end+dir
        if (!frames[j] || !(dir>0 ? reaches(frames[end],frames[j]) : reaches(frames[j],frames[end]))) break
        end=j
        if (stops.has(j) || Math.abs(frames[j].t-frames[i].t)>=reach) break
      }
      const width=stops.has(end) ? Math.min(reach,Math.abs(frames[end].t-frames[i].t)) : reach
      for (let j=i+(dir===1 ? 1 : 0);dir*(end-j)>=0;j+=dir) {
        const a=j===i ? 1 : Math.max(0,1-Math.abs(frames[j].t-frames[i].t)/width)
        const weight=a*a*(3-2*a)
        if (weight<.01) continue
        const f=out[j],ball=f.ball.slice()
        for (let n=0;n<3;n++) ball[n]=round(ball[n]+delta[n]*weight)
        ball[1]=Math.max(.082,ball[1])
        out[j]={...f,ball,depthAdjusted:true}
      }
    }
  }
  return out
}
