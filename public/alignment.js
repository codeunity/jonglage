// Map a second Room's floor plane to the reference Room. The cameras can
// have different effective focal lengths, so estimate scale as well as yaw
// and translation. Vertical joint offsets are already in local metres.
const clamp = (x,lo,hi) => Math.min(hi,Math.max(lo,x))
const sq = x => x*x
const angle = f => Math.atan2(f.sin,f.cos)
const wrap = a => Math.atan2(Math.sin(a),Math.cos(a))

function players(frame) {
  const list = []
  for (const p of frame.players ?? []) {
    const t=p.seenAt ?? frame.t
    if (p.faded || !p.shirt || Math.abs(frame.t-t)>340) continue
    const [r,g,b] = p.shirt, light=(r+g+b)/3
    if (light<44) continue
    const l=p.k[23], h=p.k[24]
    // At the range limit depth is clamped, so that pose cannot anchor a fit.
    if (!l || !h || (l[2]+h[2])/2>8.5) continue
    const a=p.k[11], c=p.k[12]
    const dx=h[0]-l[0]+(a && c ? c[0]-a[0] : 0)
    const dz=h[2]-l[2]+(a && c ? c[2]-a[2] : 0)
    list.push({x:(l[0]+h[0])/2,z:(l[2]+h[2])/2,
      axis:Math.hypot(dx,dz)>.25 ? Math.atan2(dz,dx) : null,
      light, chroma:[r/light-1,g/light-1,b/light-1],t})
  }
  return list
}

function shirtCost(a,b) {
  // Compare chromatic direction under different exposure. Near black and
  // middle grey there is too little colour to tell shirts apart.
  const u=a.chroma, v=b.chroma
  const x=Math.hypot(...u), y=Math.hypot(...v)
  const hue=u[0]*v[0]+u[1]*v[1]+u[2]*v[2]
  if (Math.max(a.light,b.light)>2.8*Math.min(a.light,b.light)) return Infinity
  if (Math.min(x,y)<.07 || hue<.69*x*y) {
    if (Math.min(a.light,b.light)<150 || Math.max(x,y)>.14) return Infinity
  }
  return Math.hypot(u[0]-v[0],u[1]-v[1],u[2]-v[2])+.05*Math.abs(Math.log(a.light/b.light))
}

function matches(a,b) {
  const left=players(a), right=players(b), pairs=[]
  for (const p of left) for (const q of right) {
    if (Math.abs(p.t-q.t)>175) continue
    const cost=shirtCost(p,q)
    if (cost<.23) pairs.push({p,q,cost})
  }
  // Require a mutual, unambiguous appearance match. Local track numbers
  // have no meaning in the other camera.
  return pairs.filter(m => !pairs.some(n => m!==n && (n.p===m.p || n.q===m.q) && n.cost<m.cost+.055))
}

function moving(frame,prev) {
  const p=frame.ball, q=prev?.ball, dt=frame.t-prev?.t
  if (!p || !q || frame.ballEstimated || prev.ballEstimated ||
      dt<25 || dt>245 || p[3]<.53 || q[3]<.45 || p[2]>=8.95) return false
  // Radius jitter makes a static blue patch move back and forth along
  // the same ray. Require angular or vertical motion and reject jumps.
  const dx=p[0]-q[0]*p[2]/q[2], dy=p[1]-q[1]
  return dx*dx+dy*dy>.005 && dx*dx+dy*dy<sq(.4+dt*.012)
}

function through(p,yaw,scale) {
  const cos=Math.cos(yaw), sin=Math.sin(yaw)
  return {cos,sin,scale,tx:p.x-scale*(cos*p.u-sin*p.v),tz:p.z-scale*(sin*p.u+cos*p.v)}
}

function between(a,b) {
  const x=b.x-a.x,z=b.z-a.z,u=b.u-a.u,v=b.v-a.v
  const d=x*x+z*z,e=u*u+v*v
  if (Math.min(d,e)<.6) return null
  const scale=Math.sqrt(d/e)
  if (scale<.55 || scale>1.8) return null
  return through(a,Math.atan2(z*u-x*v,x*u+z*v),scale)
}

function residual(f,p) {
  const {cos:c,sin:s,scale:k}=f
  const dx=p.x-f.tx-k*(c*p.u-s*p.v),dz=p.z-f.tz-k*(s*p.u+c*p.v)
  return (dx*dx+dz*dz)/(k*(p.player ? .81 : 1.21))
}

function weight(f,p) {
  const r=residual(f,p)
  if (r>=1) return 0
  const agreement=p.axis==null ? 1 : .65+.35*(f.cos*p.cos+f.sin*p.sin)
  return (1-r)*(p.player ? 2 : 1)*agreement
}

// Weighted 2D Procrustes fit. Use both sets of distances for scale to
// avoid systematically shrinking the noisier view. Left/right body axes
// give a weak yaw constraint when a person is seen nearly in profile.
function refine(samples,f) {
  let x=0,z=0,u=0,v=0,w=0
  for (const p of samples) {
    const a=weight(f,p)
    x+=p.x*a; z+=p.z*a; u+=p.u*a; v+=p.v*a; w+=a
  }
  if (w<4) return null
  x/=w; z/=w; u/=w; v/=w
  let dot=0,cross=0,source=0,target=0,axes=0,ax=0,az=0
  let n=0,first,last,error=0
  for (const p of samples) {
    const a=weight(f,p)
    if (!a) continue
    const i=p.x-x,j=p.z-z,k=p.u-u,l=p.v-v
    dot+=a*(i*k+j*l); cross+=a*(j*k-i*l)
    source+=a*(k*k+l*l); target+=a*(i*i+j*j)
    if (p.axis!=null) {
      axes+=a; ax+=a*p.cos; az+=a*p.sin
    }
    const r=residual(f,p)
    if (r<.65) { first??=p.t; last=p.t; n++ }
    error+=a*r
  }
  const spread=Math.sqrt(source*target)
  const agreement=Math.hypot(dot,cross)/(spread || 1)
  const oriented=axes>6 && Math.hypot(ax,az)>.88*axes
  // Two unrelated targets can describe similar short arcs. Without a
  // consistent body axis, require evidence beyond one arc and a majority
  // of matching observations, not a few chance inliers in a long history.
  if (n<(oriented ? 6 : 9) || n<samples.length*(oriented ? .28 : .55) ||
      last-first<(oriented ? 450 : 1800) || spread<w*(oriented ? .06 : .23) ||
      agreement<(oriented ? .38 : .74)) return null
  const noise=error/w
  const prior=noise*axes
  const scale=Math.sqrt((target+prior)/(source+prior))
  if (!(scale>=.55 && scale<=1.8)) return null
  const yaw=Math.atan2(cross+noise*az,dot+noise*ax)
  const result=through({x,z,u,v},yaw,scale)
  const support=Math.min(1,n/18)*Math.min(1,spread/(w*.6))
  result.quality=clamp(.24+.44*support+.32*agreement-noise,.1,1)
  return result
}

function solve(samples,prior) {
  let best,score=0
  function consider(f) {
    if (!f) return
    let value=0
    for (const p of samples) value+=weight(f,p)
    value*=1-.22*Math.abs(Math.log(f.scale))
    if (value>score) { score=value; best=f }
  }
  consider(prior)
  // Bounded, deterministic pair sampling. The same replay always gets
  // the same estimate, independent of how fast the viewer renders it.
  const n=samples.length
  for (let i=0;i<n;i++) {
    const p=samples[i]
    if (p.axis!=null) consider(through(p,p.axis,1))
    consider(between(p,samples[(i*37+7)%n]))
    consider(between(p,samples[(i*13+3)%n]))
  }
  for (let i=0;i<3 && best;i++) best=refine(samples,best)
  return best ?? null
}

function moved(samples,old,t) {
  // A phone can move without changing resolution or orientation. Do not
  // replace a good fit on the strength of one bad ball track. Require
  // independent support for the new location within the recent window.
  const recent=samples.slice(-32).filter(p=>t-p.t<4200)
  if (recent.length<10 || recent.at(-1).t-recent[0].t<900 ||
      recent.filter(p=>residual(old,p)>1).length<recent.length*.78) return null
  const f=solve(recent,null)
  if (!f || f.quality<.61 || recent.filter(p=>residual(f,p)<.65).length<recent.length*.75) return null
  return {fit:f,samples:recent}
}

export class Alignment {
  fit=null
  samples=[]
  lastSolve=-Infinity
  lastPose=-Infinity
  lastTime=-Infinity
  seenA=-Infinity
  seenB=-Infinity

  update(a,b) {
    if (!a || !b || Math.abs(a.t-b.t)>110 || a.t<=this.a?.t || b.t<=this.b?.t) return this.fit
    const t=Math.max(a.t,b.t)
    if (t-this.lastTime<65) return this.fit
    this.lastTime=t
    if (moving(a,this.a) && moving(b,this.b) && Math.abs(a.ball[1]-b.ball[1])<.85) {
      this.samples.push({t,x:a.ball[0],z:a.ball[2],u:b.ball[0],v:b.ball[2]})
    }
    this.a=a; this.b=b
    if (t-this.lastPose>=165) {
      this.lastPose=t
      let ta=this.seenA,tb=this.seenB
      for (const {p,q} of matches(a,b)) {
        if (p.t<=this.seenA || q.t<=this.seenB) continue
        ta=Math.max(ta,p.t)
        tb=Math.max(tb,q.t)
        const axis=p.axis!=null && q.axis!=null ? wrap(p.axis-q.axis) : null
        this.samples.push({t,x:p.x,z:p.z,u:q.x,v:q.z,player:true,axis,cos:Math.cos(axis),sin:Math.sin(axis)})
      }
      this.seenA=ta
      this.seenB=tb
    }
    if (this.samples.length<6 || t-this.lastSolve<450 || this.samples.at(-1).t<=this.lastSolve) return this.fit
    this.lastSolve=t
    this.samples=this.samples.filter(p=>t-p.t<40000).slice(-112)
    const old=this.fit
    const change=old && moved(this.samples,old,t)
    if (change) {
      this.samples=change.samples
      return this.fit=change.fit
    }
    const f=solve(this.samples,old)
    if (!f) return old
    if (!old) return this.fit=f
    const turn=wrap(angle(f)-angle(old))
    if (Math.abs(turn)>.6 && f.quality<old.quality+.15) return old
    const rate=f.quality>old.quality+.12 ? .45 : .16
    const yaw=angle(old)+turn*rate
    const mix=k=>old[k]+rate*(f[k]-old[k])
    return this.fit={cos:Math.cos(yaw),sin:Math.sin(yaw),scale:mix('scale'),
      tx:mix('tx'),tz:mix('tz'),quality:mix('quality')}
  }
}
