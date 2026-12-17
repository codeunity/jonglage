// Compare the up/down motion of the ball in the two images. Differencing
// removes the horizon; normalising the correlation removes a constant
// magnification. Neither radius noise nor the estimated 3D track is used.
const step=20, radius=4, range=300

function velocity(samples,start,n) {
  const y=new Float64Array(n).fill(NaN)
  let prev
  for (const p of samples) {
    if (p.c<.53 || !Number.isFinite(p.y) || !Number.isFinite(p.t)) continue
    // Repeated phone tiles have a new presentation time but show the same
    // exposure. Keep its first timestamp, never backfill a long freeze.
    if (prev && (p.t<=prev.t || (p.x===prev.x && p.y===prev.y))) continue
    const dt=p.t-prev?.t
    // At low preview rates two or three 100 ms tiles can be identical.
    // Use these intervals for timing only, never for a new ball position.
    if (dt<=310 && Math.abs(p.y-prev.y)<.045+.0028*dt) {
      const end=Math.min(n-1,Math.floor((p.t-start)/step))
      for (let k=Math.max(0,Math.ceil((prev.t-start)/step));k<=end;k++) {
        y[k]=prev.y+(p.y-prev.y)*(start+step*k-prev.t)/dt
      }
    }
    prev=p
  }
  const v=new Float64Array(n).fill(NaN)
  for (let k=radius;k<n-radius;k++) {
    const d=y[k+radius]-y[k-radius]
    // Bound a fast pass near the phone or a momentary false detection.
    if (Number.isFinite(y[k])) v[k]=Math.max(-.14,Math.min(.14,d))
  }
  return v
}

function match(a,b,lag) {
  let xx=0,yy=0,xy=0,up=0,down=0,first=-1,last=-1,sign=0,turns=0
  for (let i=Math.max(0,lag);i<Math.min(a.length,b.length+lag);i++) {
    const x=a[i],y=b[i-lag]
    if (!Number.isFinite(x+y)) continue
    xx+=x*x
    yy+=y*y
    xy+=x*y
    if (x>.025 && y>.025) up++
    else if (x<-.025 && y<-.025) down++
    else continue
    if (sign*x<0) turns++
    sign=x
    if (first<0) first=i
    last=i
  }
  const support=step*Math.min(up,down),span=step*(last-first)
  const score=support>=360 && span>=1800 && turns>=3 ? xy/Math.sqrt(xx*yy) : 0
  return {score,span,support,turns}
}

// Offset in ms to ADD to the second camera's timestamps. Search beyond
// both limits so an out-of-range shift can't win at the boundary.
export function timeOffset(a,b) {
  if (a.length<14 || b.length<14) return null
  const end=Math.min(a.at(-1).t,b.at(-1).t)+range
  const start=Math.max(a[0].t-range,b[0].t-range,end-27000)
  const n=Math.floor((end-start)/step)
  if (!(n>100)) return null
  const va=velocity(a,start,n),vb=velocity(b,start,n)
  const limit=(range+160)/step, candidates=[]
  for (let lag=-limit;lag<=limit;lag++) candidates.push(match(va,vb,lag))
  const scores=candidates.map(c=>c.score)
  const peak=Math.max(...scores),i=scores.indexOf(peak)
  // Two unrelated kicks can have very similar flight times. Demand
  // stronger agreement with a short history, then limit confidence for
  // sparse overlap even if the recording itself was long.
  const {span,support,turns}=candidates[i]
  if (peak<Math.max(.6,1-span/21000) || Math.abs(i-limit)*step>range) return null
  const second=Math.max(...scores.filter((_,j)=>Math.abs(i-j)*step>=160))
  if (peak-second<.10) return null
  const left=peak-scores[i-1],right=peak-scores[i+1]
  const fine=left+right>0 ? .5*(left-right)/(left+right) : 0
  const offset=Math.max(-range,Math.min(range,Math.round((i-limit+fine)*step)))
  return {offset,quality:Math.min(1,peak)*Math.min(1,(peak-second)/.25,support/700,turns/5)}
}
