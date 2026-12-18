// Match points once each within the labelled interval. Windows should contain
// some non-scoring play too, or precision will not catch spurious points.
const round=n=>+n.toFixed(2)
const pct=(n,total)=>total ? round(100*n/total) : null
const percentile=(a,p)=>a.length ? round(a.sort((a,b)=>a-b)[Math.ceil(p*a.length)-1]) : null
const norm=(a,b)=>Math.hypot(a[0]-b[0],a[1]-b[1],a[2]-b[2])

// Reproduce the scoreboard's correction for late landing calls. Use only
// replay decisions, never the recorded scores. A missing endpoint denotes
// a rally already in progress or still live when the recording stopped.
export function roundScores(calls,start) {
  const seconds=t=>round((t-start.at)/1000)
  const rounds=[]
  let current=start.phase==='live' ? {start:null,score:start.score ?? 0} : null
  let recent=[]
  for (const {kind,time} of calls) {
    if (kind==='toss') current={start:seconds(time),score:0}
    if (!current) continue
    if (kind==='count') {
      recent=recent.filter(t=>time-t<1600)
      recent.push(time)
      current.score++
    }
    if (!['floor','hand','lost','retrieved','reset'].includes(kind)) continue
    if (kind==='floor' || kind==='hand') current.score-=recent.filter(t=>t>=time-140).length
    rounds.push({...current,end:seconds(time),reason:kind})
    current=null
    recent=[]
  }
  if (current) rounds.push({...current,end:null,reason:null})
  return rounds
}

export function touchMetrics(times,{windows,toleranceMs=220}) {
  if (!windows?.length || !(toleranceMs>0)) throw new Error('Provide labelled windows and a positive tolerance')
  const missed=[],extra=[],errors=[]
  let last=-1
  for (const {start,end,points} of windows) {
    if (!(start>=last && end>start) || points.some((t,i)=>!(t>=start && t<end) || t<=points[i-1]))
      throw new Error('Use disjoint windows and increasing point times in seconds')
    last=end
    const hits=times.filter(t=>t>=1000*start && t<1000*end).sort((a,b)=>a-b)
    // Sequence alignment maximises matches, then minimises absolute time error.
    const rows=[hits.map(()=>0)]
    rows[0].push(0)
    const reward=(points.length+1)*toleranceMs
    for (const p of points) {
      const row=[0],prev=rows.at(-1)
      hits.forEach((t,i)=>{
        const error=Math.abs(t-p*1000)
        row.push(Math.max(prev[i+1],row[i],error<=toleranceMs ? prev[i]+reward-error : 0))
      })
      rows.push(row)
    }
    let i=points.length,j=hits.length
    while (i || j) {
      if (i && rows[i][j]===rows[i-1][j]) missed.push(points[--i])
      else if (j && rows[i][j]===rows[i][j-1]) extra.push(round(hits[--j]/1000))
      else errors.push(Math.abs(points[--i]*1000-hits[--j]))
    }
  }
  const matches=errors.length,expected=matches+missed.length,predicted=matches+extra.length
  return {windows:windows.length,toleranceMs,expected,predicted,matches,missed:missed.sort((a,b)=>a-b),
    extra:extra.sort((a,b)=>a-b),precision:pct(matches,predicted),recall:pct(matches,expected),
    f1:pct(2*matches,predicted+expected),timingMedianMs:percentile(errors,.5)}
}

// Blind the display reconstruction to isolated fixes. Remove all intervening
// extrapolations too. Estimates can depend directly on the hidden sample.
export function holdout(frames,events,reviewFrames) {
  const hidden=[],masked=frames.slice()
  let prev=-Infinity
  for (let i=1;i<frames.length-1;i++) {
    const f=frames[i]
    if (f.t-prev<500 || !f.ball || f.ballEstimated || f.ball[3]<.6 || f.ball[1]<.24) continue
    let j=i+1
    while (j<frames.length && (!frames[j].ball || frames[j].ballEstimated)) j++
    const a=frames[i-1],b=frames[j]
    if (!a.ball || a.ballEstimated || !b || b.t-a.t>330 || frames.slice(i,j+1).some(x=>
      x.cut || x.fusion?.primary!==a.fusion?.primary)) continue
    hidden.push(i)
    for (let k=i;k<j;k++) masked[k]={...masked[k],ball:null,ballTime:undefined,
      ballEstimated:false,sight:undefined,triangulated:false}
    prev=f.t
  }
  const restored=reviewFrames(masked,events)
  const errors=hidden.filter(i=>restored[i].ball).map(i=>100*norm(restored[i].ball,frames[i].ball))
  return {tested:hidden.length,recovered:errors.length,within20cm:errors.filter(e=>e<=20).length,
    recoveryPct:pct(errors.length,hidden.length),within20cmPct:pct(errors.filter(e=>e<=20).length,hidden.length),
    medianErrorCm:percentile(errors,.5),p90ErrorCm:percentile(errors,.9)}
}

// Sample the same elapsed time for every run. Velocity jumps are a display
// diagnostic. They can include real impacts, so report motion and coverage too.
export function motionMetrics(samples) {
  const jumps=[],speeds=[],delays=[]
  let visible=0,stale=0,prev,v,fast=0
  for (const {ball,t,delay,cut} of samples) {
    if (delay!=null) delays.push(delay)
    if (ball) visible++
    if (ball && prev?.ball && !cut) {
      const dt=t-prev.t
      const u=[0,1,2].map(k=>(ball[k]-prev.ball[k])*1000/dt)
      const speed=Math.hypot(...u)
      speeds.push(speed)
      if (speed>12) fast++
      if (speed<.001) stale++
      if (v) jumps.push(norm(u,v))
      v=u
    } else v=null
    prev={ball,t}
  }
  return {samples:samples.length,visiblePct:pct(visible,samples.length),stillPct:pct(stale,speeds.length),
    speedP95:percentile(speeds,.95),stepsOver12:fast,jumpP95:percentile(jumps,.95),
    jumpP99:percentile(jumps,.99),lagMedianMs:percentile(delays,.5)}
}

// Visual consistency only. A nearby landmark might belong to a bystander.
// Check independent visual timestamps, including ones missed by the referee.
export function contactMetrics(samples) {
  const gaps=[]
  const joints=[0,11,12,23,24,25,26,27,28,31,32]
  for (const f of samples) {
    if (!f?.ball) continue
    let best=Infinity
    for (const p of f.players) {
      if (p.faded) continue
      for (const j of joints) if (p.k[j]) best=Math.min(best,norm(f.ball,p.k[j]))
    }
    if (Number.isFinite(best)) gaps.push(100*best)
  }
  return {tested:samples.length,visible:gaps.length,within50cm:gaps.filter(d=>d<=50).length,
    medianGapCm:percentile(gaps,.5),p90GapCm:percentile(gaps,.9)}
}
