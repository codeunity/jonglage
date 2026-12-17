// Compare the same frames, camera count and time range. These are stability
// diagnostics, not 3D error relative to a motion-capture reference. For a
// group of four, check both missing players and duplicates. Faded figures
// count towards visible occupancy only, never towards fresh measurements.
const limbs = [[11,13],[12,14],[13,15],[14,16],[23,25],[24,26],[25,27],[26,28]]
const separation = (a,b) => Math.hypot(a[0]-b[0],a[1]-b[1],a[2]-b[2])
const percent = (n,total) => total ? +(100*n/total).toFixed(2) : 0
const p95cm = values => values.length ?
  +(100*values.sort((a,b)=>a-b)[Math.ceil(.95*values.length)-1]).toFixed(2) : 0

export function playerMetrics(frames) {
  const ids=new Set(), recent=new Map(), jitter=[], variation=[]
  let four=0, extra=0, fresh=0, ankles=0, raised=0, flips=0, previous
  for (const frame of frames) {
    if (frame.cut || frame.fusion?.primary!==previous?.fusion?.primary) recent.clear()
    previous=frame
    const players=frame.players ?? []
    if (players.length===4) four++
    if (players.length>4) extra++
    for (const {id,k,faded,seenAt} of players) {
      ids.add(id)
      if (faded) continue
      fresh++
      ankles+=Number(!!k[27])+Number(!!k[28])
      if (k[27]?.[1]>.45 || k[28]?.[1]>.45) raised++
      const t=seenAt ?? frame.t, last=recent.get(id)
      if (last && t<=last.t) continue
      const center=k[23] && k[24] && k[23].map((x,i)=>(x+k[24][i])/2)
      const axis=k[11] && k[12] && k[11].map((x,i)=>x-k[12][i])
      const continuous=last && t-last.t<=200
      if (continuous) {
        const a=last.before
        if (center && last.center && a?.center) {
          // Subtract a constant velocity trajectory at irregular sample
          // times. Abrupt real acceleration can raise this measure too.
          const f=(last.t-a.t)/(t-a.t)
          jitter.push(separation(last.center,a.center.map((v,i)=>v+f*(center[i]-v))))
        }
        for (const [i,j] of limbs) {
          if (k[i] && k[j] && last.k[i] && last.k[j])
            variation.push(Math.abs(separation(k[i],k[j])-separation(last.k[i],last.k[j])))
        }
        if (axis && last.axis && axis[0]*last.axis[0]+axis[2]*last.axis[2]<0 &&
            Math.hypot(axis[0],axis[2])>.12 && Math.hypot(last.axis[0],last.axis[2])>.12) flips++
      }
      recent.set(id,{k,t,center,axis,before:continuous && {t:last.t,center:last.center}})
    }
  }
  return {
    freshPlayersMean:frames.length ? +(fresh/frames.length).toFixed(3) : 0,
    fourPlayersPct:percent(four,frames.length),extraPlayersPct:percent(extra,frames.length),
    playerIds:ids.size,pelvisJitterP95Cm:p95cm(jitter),limbVariationP95Cm:p95cm(variation),
    shoulderFlips:flips,anklesSeenPct:percent(ankles,2*fresh),raisedLegPct:percent(raised,fresh)
  }
}
