import { Alignment } from './alignment.js'
import { Timeline, frameIndex } from './space.js'

const origin = {cos:1,sin:0,tx:0,tz:0,scale:1,quality:1}
const clamp = (x,lo,hi) => Math.min(hi,Math.max(lo,x))
const distance = (a,b) => Math.hypot(a.x-b.x,a.z-b.z)
const round = x => Math.round(x*1000)/1000

// All cameras use the laptop capture clock. Find the matching frame in the
// faster stream instead of pairing frames by their order of arrival.
function closest(frames,t) {
  const i=frameIndex(frames,t), a=frames[i], b=frames[i+1]
  return b && b.t-t < t-a.t ? b : a
}

function project(x,z,f) {
  return {x:f.tx+f.scale*(f.cos*x-f.sin*z),z:f.tz+f.scale*(f.sin*x+f.cos*z)}
}

function observation(p,cam) {
  const l=p.k[23] ?? p.k[24], r=p.k[24] ?? l
  if (!l || !(p.k[11] || p.k[12])) return null
  const x=(l[0]+r[0])/2, z=(l[2]+r[2])/2
  const pos=project(x,z,cam.fit)
  if (pos.z<.25 || pos.z>10 || Math.abs(pos.x)>6) return null
  return {...pos,lx:x,lz:z,p,cam,fit:cam.fit,t:p.seenAt ?? cam.frame.t}
}

// Exposure differs widely between the phones and the laptop. Colour can
// break a spatial tie, but similar shirts alone cannot link two people.
function appearance(a,b) {
  if (!a || !b) return .22
  const mean = c => (c[0]+c[1]+c[2])/3
  const x=mean(a), y=mean(b)
  const light=clamp((Math.abs(x-y)-35)/115,0,1)
  if (Math.min(x,y)<25) return light
  const hue=Math.hypot(a[0]/x-b[0]/y,a[1]/x-b[1]/y,a[2]/x-b[2]/y)
  return Math.min(1,.7*light+1.6*hue)
}

function cost(track,o) {
  const dt=Math.max(0,o.t-track.t)
  // A player returning after leaving the frame can recover an established
  // number near their last position. Retain no pose or score evidence for
  // that gap, and avoid re-identifying people just by a dark shirt.
  if (dt>4600) {
    if (!o.cam.primary || !track.shirt || !o.p.shirt ||
        Math.min(Math.max(...track.shirt),Math.max(...o.p.shirt))<100 ||
        appearance(track.shirt,o.p.shirt)>.25 || distance(track,o)>.85) return Infinity
    return .58+distance(track,o)
  }
  const prior=track.samples.get(o.cam)
  for (const [cam,p] of track.samples) {
    if (cam!==o.cam && Math.abs(o.t-p.t)<200 && distance(o,p)>1.35) return Infinity
  }
  const same=prior?.p.id===o.p.id && o.t-prior.t<1100
  const local=same && distance(prior,o)<1.55
  const d=distance(track,o)
  const margin=o.cam.primary ? 1 : 1.15
  if (d>Math.min(2.4,margin+dt*.0026+(local ? .95 : 0))) return Infinity
  const shirt=appearance(track.shirt,o.p.shirt)
  return d+shirt*.65+(dt>1000 ? .12 : 0)-(local ? .68 : 0)
}

function joints(o,track) {
  const {cos,sin}=o.fit
  // Keep the anatomical size of each limb when correcting camera scale.
  return o.p.k.map(v=>{
    if (!v) return null
    const dx=v[0]-o.lx,dz=v[2]-o.lz
    return [round(track.x+cos*dx-sin*dz),v[1],round(track.z+sin*dx+cos*dz)]
  })
}

function move(track,pos,t,rate) {
  const dt=Math.max(35,t-track.updated)
  const amount=Math.min(rate,(.12+dt*.003)/Math.max(.01,distance(track,pos)))
  const dx=(pos.x-track.x)*amount, dz=(pos.z-track.z)*amount
  track.x+=dx
  track.z+=dz
  track.vx=track.vx*.6+.4*dx/dt
  track.vz=track.vz*.6+.4*dz/dt
  track.updated=t
}

// A track has at most one observation from any given camera at a time.
// Only direct, timestamped associations are available to the referee.
class People {
  nextId=1
  tracks=[]

  assign(cam,t) {
    const observations=[]
    for (const p of cam.frame.players) {
      const time=p.seenAt ?? cam.frame.t
      if (p.faded || time<=cam.lastPose || t-time>410) continue
      const o=observation(p,cam)
      if (o) observations.push(o)
    }
    if (!observations.length) return
    cam.lastPose=Math.max(...observations.map(o=>o.t))
    const pairs=[]
    for (const o of observations) {
      for (const track of this.tracks) {
        const score=cost(track,o)
        if (score<1.6) pairs.push({track,o,score})
      }
    }
    const used=new Set()
    for (const pair of pairs.sort((a,b)=>a.score-b.score)) {
      const {o,track,score}=pair
      if (o.track || used.has(track)) continue
      o.track=track
      used.add(track)
      o.ambiguous=pairs.some(q=>q!==pair && (q.track===track || q.o===o) && q.score<score+.24)
    }
    for (const o of observations) {
      let track=o.track
      delete o.track
      if (!track) {
        // A brief, inconsistent depth estimate for a known local ID
        // (e.g. bending to retrieve the ball) is not a new person.
        const previous=this.tracks.find(a=>a.samples.get(cam)?.p.id===o.p.id)
        if (previous && o.t-previous.samples.get(cam).t<520) continue
        // A single bad crop or a second detection at a tile seam must
        // not become another player. Remote births need a stable fit.
        if ((!cam.primary && cam.fit.quality<.42) ||
            this.tracks.some(a=>distance(a,o)<(cam.primary ? .50 : .95)) || this.tracks.length>=16) continue
        track={x:o.x,z:o.z,vx:0,vz:0,t:o.t,updated:t,
          samples:new Map(),hits:0,shirt:o.p.shirt}
        this.tracks.push(track)
      }
      for (const old of this.tracks) {
        if (old===track || old.samples.get(cam)?.p.id!==o.p.id) continue
        old.samples.delete(cam)
        // A camera may reuse a number when two people cross. Keep an
        // established track available for the displaced person to reclaim.
        if (!old.samples.size && !old.id) old.t=-Infinity
      }
      const last=track.samples.get(cam)
      const consistent=last?.p.id===o.p.id && o.t-last.t<430 && distance(last,o)<.88
      o.streak=consistent ? last.streak+1 : 1
      track.samples.set(cam,o)
      if (cam.primary || !track.shirt) track.shirt=o.p.shirt ?? track.shirt
      track.t=Math.max(track.t,o.t)
      track.hits++
      track.dirty=true
      // Avoid overconfident ID changes at a crossing, after reacquisition
      // or while an auxiliary camera's alignment is still uncertain.
      if (track.id && o.streak>=3 && !o.ambiguous && distance(track,o)<.68 && o.fit.quality>=.68) {
        cam.links.push({id:track.id,local:o.p.id,time:o.t,confidence:Math.min(.97,.64+.34*o.fit.quality)})
      }
    }
    cam.links=cam.links.filter(link=>link.time>t-2500)
  }

  // Two views can acquire the same person independently on opposite sides
  // of the association gate. Reconcile converging tracks if no camera
  // actually saw both people together. Retain the longer-lived identity.
  reconcile(t) {
    for (let i=0;i<this.tracks.length;i++) {
      const a=this.tracks[i]
      for (let j=i+1;j<this.tracks.length;j++) {
        const b=this.tracks[j], d=distance(a,b)
        if (d>.8 || Math.max(t-a.t,t-b.t)>1500) continue
        let distinct=false
        for (const [cam,o] of a.samples) {
          const other=b.samples.get(cam)
          if (other && o.p.id!==other.p.id && o.t===other.t) distinct=true
        }
        if (distinct || (d>.52 && appearance(a.shirt,b.shirt)>.46)) continue
        const keepA=Boolean(a.id)===Boolean(b.id) ? a.hits>=b.hits : Boolean(a.id)
        const [keep,discard]=keepA ? [a,b] : [b,a]
        for (const [cam,o] of discard.samples) {
          if ((keep.samples.get(cam)?.t ?? -Infinity)<o.t) keep.samples.set(cam,o)
          cam.links=cam.links.filter(s=>s.id!==discard.id)
        }
        keep.dirty=true
        keep.t=Math.max(keep.t,discard.t)
        this.tracks.splice(j--,1)
        if (discard===a) {
          this.tracks[i]=keep
          i--
          break
        }
      }
    }
  }

  // The slower person detector can still see a torso after loss of the
  // full pose. Only extend a unique existing track. A box cannot create
  // a body, supply a contact or lend a player ID to the referee.
  support(cam,t) {
    const scan=cam.view.overview
    if (!scan || scan.time===cam.lastBox || t-scan.time>600) return
    cam.lastBox=scan.time
    const {aspect,focal}=cam.view.room
    for (const b of scan.people) {
      if (b.score<.35 || b.h<.2) continue
      const x=(b.x+b.w/2-.5)*aspect/focal
      const near=this.tracks.filter(p=>Math.abs(p.x/p.z-x)<Math.max(.075,b.w*.45*aspect/focal))
      if (near.length!==1) continue
      const track=near[0]
      if (t-track.t>350 && t-track.t<2200 && Math.abs(1.7*focal/track.z-b.h)<.25) {
        track.boxTime=scan.time
      }
    }
  }

  step(cameras,t) {
    this.tracks=this.tracks.filter(a=>t-a.t<(a.hits>=12 ? 12000 : 1600))
    for (const cam of cameras) this.assign(cam,t)
    this.reconcile(t)
    if (cameras[0]?.view.room) this.support(cameras[0],t)
    const players=[]
    for (const a of this.tracks) {
      for (const [cam,o] of a.samples) if (t-o.t>1400 || !cameras.includes(cam)) a.samples.delete(cam)
      const recent=[...a.samples.values()].filter(o=>t-o.t<=365)
      if (recent.length && a.dirty) {
        a.dirty=false
        const rank=o=>(o.cam.primary ? 1.4 : o.fit.quality)-(t-o.t)/600
        const best=recent.sort((l,r)=>rank(r)-rank(l))[0]
        let x=0,z=0,w=0
        for (const o of recent) {
          if (distance(best,o)>1.1) continue
          const weight=(o.cam.primary ? 2 : o.fit.quality)/(1+(t-o.t)/170)
          x+=o.x*weight
          z+=o.z*weight
          w+=weight
        }
        move(a,{x:x/w,z:z/w},t,.57)
        const k=joints(best,a)
        for (const o of recent.slice(1)) {
          if (Math.abs(o.t-best.t)>115 || distance(best,o)>.8) continue
          const other=joints(o,a)
          for (const i of [0,11,12,13,14,15,16,19,20,23,24,25,26,27,28,31,32]) {
            if (!k[i] && other[i]) k[i]=other[i]
          }
        }
        a.k=k
        if (!a.id && (recent.length>=2 || best.streak>=(best.cam.primary ? 3 : 5))) a.id=this.nextId++
      }
      if (!a.id || !a.k) continue
      const age=t-a.t
      const hold=a.hits>=12 ? 1650 : 660
      if (age>hold && !(t-a.boxTime<720 && age<2450)) continue
      const faded=!recent.length
      // Coast a short, bounded distance, then hold and fade. The projected
      // position never feeds back into the identity or scoring history.
      const dt=clamp(age-350,0,200)
      const k=faded ? a.k.map(v=>v && [round(v[0]+a.vx*dt),v[1],round(v[2]+a.vz*dt)]) : a.k
      players.push({id:a.id,k,faded,views:recent.length})
    }
    return players
  }
}

function combinedBall(cameras,t) {
  const points=[]
  for (const cam of cameras) {
    const {ball,t:time}=cam.frame
    if (!ball || t-time>125 || ball[3]<.42) continue
    if (!cam.primary) {
      // Exclude persistent blue background patches and abrupt target swaps.
      const prev=closest(cam.view.log.frames,time-135)
      if (!prev.ball || prev.t>=time || time-prev.t>260 || ball[2]>=8.95) continue
      const dx=ball[0]-prev.ball[0]*ball[2]/prev.ball[2], dy=ball[1]-prev.ball[1]
      if (Math.hypot(dx,dy)<.08 || Math.hypot(dx,dy)>.5+.014*(time-prev.t)) continue
    }
    const {x,z}=project(ball[0],ball[2],cam.fit)
    points.push({x,z,y:ball[1],confidence:ball[3],w:ball[3]*cam.fit.quality*(cam.primary ? 2 : 1),time})
  }
  if (!points.length) return null
  const best=points.sort((a,b)=>b.w-a.w)[0]
  let x=0,y=0,z=0,w=0
  for (const p of points) {
    if (distance(p,best)>1.15 || Math.abs(p.y-best.y)>.82 || Math.abs(p.time-best.time)>85) continue
    x+=p.w*p.x
    y+=p.w*p.y
    z+=p.w*p.z
    w+=p.w
  }
  return [round(x/w),round(y/w),round(z/w),best.confidence]
}

export class CombinedRoom {
  id='combined'
  name='Combined'
  log=new Timeline()
  frameTime=-Infinity
  cameras=new Map()
  people=new People()

  resolve(view,id,time) {
    const cam=this.cameras.get(view)
    if (!cam || cam.epoch!==view.epoch || !cam.fit || !(this.log.frames.at(-1)?.fusion.aligned>=2)) return null
    return cam.links.findLast(link=>link.local===id && Math.abs(link.time-time)<1) ?? null
  }

  capture(views,now) {
    for (const [v,c] of this.cameras) {
      if (views.get(v.id)!==v || c.epoch!==v.epoch || c.log!==v.log) this.cameras.delete(v)
    }
    const ready=[...views.values()].filter(v=>v.log?.frames.length && now-v.log.frames.at(-1).t<450)
    if (!ready.length) return
    const t=Math.max(...ready.map(v=>v.log.frames.at(-1).t))
    if (t-this.frameTime<25) return
    const primary=ready.find(v=>v.id==='laptop') ?? (ready.includes(this.primary) ? this.primary : ready[0])
    if (primary!==this.primary || !this.cameras.has(primary)) {
      this.cameras.clear()
      this.primary=primary
      this.people.tracks=[]
      this.log=new Timeline()
    }
    this.frameTime=t
    const ordered=[primary,...ready.filter(v=>v!==primary)]
    const aligned=[]
    for (const view of ordered) {
      let cam=this.cameras.get(view)
      if (!cam) {
        cam={view,epoch:view.epoch,log:view.log,primary:view===primary,align:new Alignment(),
          lastPose:-Infinity,links:[]}
        this.cameras.set(view,cam)
      }
      cam.frame=view.log.frames.at(-1)
      if (cam.primary) cam.fit=origin
      else {
        const sync=Math.min(aligned[0].frame.t,cam.frame.t)
        cam.fit=cam.align.update(closest(primary.log.frames,sync),closest(view.log.frames,sync))
      }
      if (cam.fit) aligned.push(cam)
    }
    const players=this.people.step(aligned,t)
    const cameras=aligned.map(c=>({name:c.view.name,x:round(c.fit.tx),z:round(c.fit.tz),
      yaw:round(Math.atan2(c.fit.sin,c.fit.cos))}))
    const frame={t,players,ball:combinedBall(aligned,t),anchored:aligned[0].frame.anchored,
      fusion:{sources:ready.length,aligned:aligned.length,primary:primary.name,cameras,
        estimated:players.filter(p=>p.faded).length}}
    this.log.add(frame)
    return frame
  }
}

export function setupFusion(ref) {
  const room=ref.combined=new CombinedRoom()
  ref.captureCombined=now=>room.capture(ref.views,now)
  ref.resolvePlayer=(view,id,time)=>room.resolve(view,id,time)
  return room
}
