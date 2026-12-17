// Coordinates in the reference camera's optical frame (right, up, forward).
// A sighting is (x,y,1) before any floor clamp or trajectory smoothing.
// The ball's angular radius gives a noisy depth prior, never an exact range.
const clamp=(x,a,b)=>Math.max(a,Math.min(x,b))
const median=values=>values.sort((a,b)=>a-b)[values.length>>1]
const distance=(a,b)=>Math.hypot(a.x-b.x,a.y-b.y)

// Only interpolate between two nearby, measured sightings. In particular
// never build a calibration point from a ball forecast or across a long loss.
export function atTime(frames,t,maxGap=155) {
  let lo=0,hi=frames.length
  while (lo<hi) {
    const i=(lo+hi)>>1
    if (frames[i].t<t) lo=i+1
    else hi=i
  }
  const a=frames[lo-1],b=frames[lo]
  if (b && b.t===t) return b
  if (a && b && b.t-a.t<=maxGap && distance(a,b)<.06+.003*(b.t-a.t) &&
      Math.abs(Math.log(a.z/b.z))<.55) {
    const k=(t-a.t)/(b.t-a.t)
    return {t,x:a.x+k*(b.x-a.x),y:a.y+k*(b.y-a.y),z:a.z+k*(b.z-a.z),c:Math.min(a.c,b.c)}
  }
  const near=!b || (a && t-a.t<b.t-t) ? a : b
  if (near && Math.abs(near.t-t)<=24) return near
}

export function paired(a,b,offset) {
  // Use each point of the slower stream at most once.
  const swap=b.length>a.length
  const frames=swap ? a : b, other=swap ? b : a
  const pairs=[]
  let prev
  for (const p of frames) {
    const q=atTime(other,p.t+(swap ? -offset : offset))
    if (!q || (prev && (p.t-prev.p.t<44 || q.t<=prev.q.t ||
        distance(prev.p,p)<.008 || distance(prev.q,q)<.008))) continue
    pairs.push(swap ? [p,q] : [q,p])
    prev={p,q}
  }
  return pairs
}

// Camera centre, yaw, pitch, roll, and relative focal length. The first
// camera defines orientation and approximate metric scale. The lens prior
// is centred at the field of view used by Room.
function matrix([,,,yaw,pitch,roll]) {
  const c=Math.cos(yaw),s=Math.sin(yaw),u=Math.cos(pitch),v=Math.sin(pitch)
  const a=Math.cos(roll),b=Math.sin(roll)
  return [c*a+s*v*b,-c*b+s*v*a,-s*u, u*b,u*a,v, s*a-c*v*b,-s*b-c*v*a,c*u]
}

// Closest points on two measured rays. Reject near-parallel and backwards
// intersections. z and otherZ use the same units as the two radius priors.
export function intersectRays(fit,a,b) {
  const [tx,ty,tz,,,,k]=fit.pose,m=fit.matrix
  const x=m[0]*b.x+m[1]*b.y+m[2]*k
  const y=m[3]*b.x+m[4]*b.y+m[5]*k
  const z=m[6]*b.x+m[7]*b.y+m[8]*k
  const aa=a.x*a.x+a.y*a.y+1,bb=x*x+y*y+z*z,ab=a.x*x+a.y*y+z
  const at=a.x*tx+a.y*ty+tz,bt=x*tx+y*ty+z*tz,det=aa*bb-ab*ab
  const sine=Math.sqrt(Math.max(0,det/(aa*bb)))
  if (sine<.28) return
  const d=(bb*at-ab*bt)/det,e=(ab*at-aa*bt)/det
  if (!(d>.55 && d<11 && e>.55 && e<12)) return
  const miss=Math.hypot(d*a.x-tx-e*x,d*a.y-ty-e*y,d-tz-e*z)
  return {z:d,otherZ:e,miss,sine}
}

// Minimize the shortest distance between the rays (epipolar error).
// A softer residual between the two radius estimates fixes the otherwise
// arbitrary baseline scale. Both terms have bounded influence on the fit.
function residuals(pose,pairs,r) {
  const [tx,ty,tz,,,,k]=pose,m=matrix(pose)
  let i=0
  for (const [a,b] of pairs) {
    const x=m[0]*b.x+m[1]*b.y+m[2]*k
    const y=m[3]*b.x+m[4]*b.y+m[5]*k
    const z=m[6]*b.x+m[7]*b.y+m[8]*k
    const u=a.y*z-y,v=x-a.x*z,w=a.x*y-a.y*x
    r[i++]=(u*tx+v*ty+w*tz)/Math.sqrt(u*u+v*v+w*w+.0025)
    r[i++]=a.z*a.x-tx-b.z*x
    r[i++]=a.z*a.y-ty-b.z*y
    r[i++]=a.z-tz-b.z*z
  }
  return r
}

// Seven unknowns, with damped normal equations. Partial pivoting and
// parameter bounds keep a poorly conditioned flight from blowing up.
function solve(h,g) {
  for (let i=0;i<7;i++) {
    let m=i
    for (let l=i+1;l<7;l++) if (Math.abs(h[l][i])>Math.abs(h[m][i])) m=l
    if (m!==i) {
      ;[h[m],h[i]]=[h[i],h[m]]
      ;[g[m],g[i]]=[g[i],g[m]]
    }
    if (Math.abs(h[i][i])<1e-10) return false
    for (let j=i+1;j<7;j++) {
      const factor=h[j][i]/h[i][i]
      for (let k=i;k<7;k++) h[j][k]-=h[i][k]*factor
      g[j]-=g[i]*factor
    }
  }
  for (let i=6;i>=0;i--) {
    for (let j=i+1;j<7;j++) g[i]-=g[j]*h[i][j]
    g[i]/=h[i][i]
  }
  return true
}

function refine(initial,pairs) {
  const p=initial.slice(),n=pairs.length*4,eps=1e-5
  const r=new Float64Array(n),weights=new Float64Array(n)
  const j=p.map(()=>new Float64Array(n)),h=p.map(()=>new Float64Array(7)),g=new Float64Array(7)
  for (let pass=0;pass<14;pass++) {
    residuals(p,pairs,r)
    const noise=pass<4 ? .33 : .105
    for (let i=0;i<n;i+=4) {
      const range=r[i+1]**2+r[i+2]**2+r[i+3]**2
      const trust=pairs[i/4][0].c*pairs[i/4][1].c/(1+range/2)
      weights[i]=trust/(noise*noise+r[i]**2)
      weights[i+1]=weights[i+2]=weights[i+3]=trust/.48
    }
    for (let l=0;l<7;l++) {
      const before=p[l]
      p[l]+=eps
      residuals(p,pairs,j[l])
      p[l]=before
      for (let i=0;i<n;i++) j[l][i]=(j[l][i]-r[i])/eps
    }
    g.fill(0)
    for (let l=0;l<7;l++) {
      for (let i=0;i<n;i++) g[l]-=j[l][i]*weights[i]*r[i]
      for (let k=0;k<=l;k++) {
        let value=0
        for (let i=0;i<n;i++) value+=j[l][i]*weights[i]*j[k][i]
        h[k][l]=h[l][k]=value
      }
      const prior=l===6 ? 14 : l===5 ? 7 : l===4 ? 1 : 0
      h[l][l]+=prior+.02
      g[l]-=prior*(p[l]-(l===6 ? 1 : 0))
    }
    if (!solve(h,g)) return
    const rate=1/Math.max(1,Math.hypot(...g.slice(0,3))/1.4,Math.hypot(...g.slice(3))/.38)
    for (let l=0;l<7;l++) p[l]+=rate*g[l]
    p[4]=clamp(p[4],-1.42,1.42)
    p[5]=clamp(p[5],-.8,.8)
    p[6]=clamp(p[6],.66,1.5)
    if (pass>=6 && Math.hypot(...g)<.00025) break
  }
  return p
}

function seed(pairs) {
  // Coarse yaw sweep works even with no visible people or prior alignment.
  const r=new Float64Array(4*pairs.length)
  let best,score=Infinity
  for (let i=-8;i<8;i++) {
    const p=[0,0,0,i*Math.PI/8,0,0,1]
    residuals(p,pairs,r)
    for (let j=0;j<3;j++) p[j]=median(pairs.map((_,k)=>r[k*4+1+j]))
    let loss=0
    for (let j=0;j<r.length;j+=4) {
      loss+=Math.min(3,(r[j+1]-p[0])**2+(r[j+2]-p[1])**2+(r[j+3]-p[2])**2)
    }
    if (loss<score) { score=loss;best=p }
  }
  return best
}

function spread(pairs,index) {
  let x=0,y=0,xx=0,yy=0,xy=0
  for (const pair of pairs) {
    const p=pair[index]
    x+=p.x;y+=p.y;xx+=p.x*p.x;yy+=p.y*p.y;xy+=p.x*p.y
  }
  const n=pairs.length
  const a=xx/n-(x/n)**2,b=yy/n-(y/n)**2,c=xy/n-x*y/(n*n)
  return b>.001 && a*b-c*c>.00035*(a+b)
}

export const minimumPairs=24

export function fitRays(pairs,report={}) {
  report.pairs=pairs.length
  report.span=pairs.length ? Math.round(pairs.at(-1)[0].t-pairs[0][0].t) : 0
  if (pairs.length<minimumPairs) { report.state='collecting'; return null }
  if (report.span<2100) { report.state='brief'; return null }
  if (!spread(pairs,0) || !spread(pairs,1)) { report.state='narrow'; return null }
  const training=[],test=[]
  for (let i=0;i<pairs.length;i++) (i%4 ? training : test).push(pairs[i])
  const pose=refine(seed(training),training)
  if (!pose || !pose.every(Number.isFinite) || Math.hypot(...pose.slice(0,3))>13) {
    report.state='geometry'
    return null
  }
  const fit={pose,matrix:matrix(pose)}
  const errors=[]
  for (const [a,b] of test) {
    const hit=intersectRays(fit,a,b)
    if (!hit || Math.abs(Math.log(hit.z/a.z))>.46 || Math.abs(Math.log(hit.otherZ/b.z))>.5) continue
    errors.push(hit.miss)
  }
  const error=median(errors)
  const support=errors.filter(e=>e<.25).length/test.length
  report.support=Math.round(support*100)/100
  if (errors.length) report.error=Math.round(error*1000)/1000
  if (support<.68 || error>.15) {
    report.state=errors.length<test.length*.5 ? 'geometry' : 'mismatch'
    return null
  }
  report.state='confirming'
  return {...fit,error,support,count:pairs.length}
}
