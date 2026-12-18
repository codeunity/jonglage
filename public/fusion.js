import { Alignment } from './alignment.js'
import { Athlete, orient } from './athlete.js'
import { Timeline, frameIndex } from './space.js'
import { SharedFlight } from './trajectory.js'
import { BallCalibration, CalibrationWorker, delayedStereo, floorPose, projectPhone, readRays, stereoDepth } from './calibration.js'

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

// A ball-derived fit can place *people* a little too near or far. Learn the
// residual translation only from repeated, unambiguous hip pairs seen at the
// same time. Store camera-local measurements so a new fit doesn't double
// apply the correction. Never modify the optical calibration or ball rays.
function hipBias(cam,t) {
  const pairs=cam.hipPairs
  if (!pairs?.length) return
  const fit=cam.fit, dx=[], dz=[]
  for (const p of pairs) {
    if (t-p.t>20000 || fit.cos*p.cos+fit.sin*p.sin<.93) continue
    const loc=project(p.lx,p.lz,fit)
    dx.push(p.x-loc.x)
    dz.push(p.z-loc.z)
  }
  if (dx.length<5) return
  const mid=a=>a.sort((x,y)=>x-y)[a.length>>1]
  const x=mid(dx),z=mid(dz)
  const w=Math.min(.95,dx.length/10,1.9/Math.max(.01,Math.hypot(x,z)))
  return {x:x*w,z:z*w}
}

function observation(p,cam,bias) {
  const l=p.k[23] ?? p.k[24], r=p.k[24] ?? l
  if (!l || !(p.k[11] || p.k[12])) return null
  const x=(l[0]+r[0])/2, z=(l[2]+r[2])/2
  const raw=project(x,z,cam.fit)
  const pos=bias ? {x:raw.x+bias.x,z:raw.z+bias.z} : raw
  if (pos.z<.25 || pos.z>10 || Math.abs(pos.x)>6) return null
  return {...pos,raw,lx:x,lz:z,p,cam,fit:cam.fit,t:p.seenAt ?? cam.frame.t}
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
  const same=prior?.p.id===o.p.id && o.t-prior.t<1650
  const local=same && distance(prior,o)<1.55
  // When one camera's range briefly drifts, keep following a continuous
  // local track. Give a returning reference pose a chance to correct an
  // offset phone. The referee still requires raw spatial agreement.
  const following=local && prior.streak>=3 && o.t-prior.t<460 && distance(prior,o)<.65
  for (const [cam,p] of track.samples) {
    if (cam!==o.cam && Math.abs(o.t-p.t)<200 && distance(o,p)>(following || o.cam.primary ? 2.35 : 1.45)) return Infinity
  }
  const direct=o.cam.primary && o.t-track.center?.t<30000 && distance(track,o)<2.6
  const d=direct ? Math.min(distance(track,o),distance(track.center,o)+.15) : distance(track,o)
  const margin=o.cam.primary ? 1.3 : 1.15
  if (d>Math.min(2.4,margin+dt*.0026+(local ? .95 : 0))) return Infinity
  const shirt=appearance(track.shirt,o.p.shirt)
  return d+shirt*.65+(dt>1000 ? .12 : 0)-(following ? 1.08 : local ? .68 : 0)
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

// Attach the other camera's limb relative to the joint we already see.
// Pasting an absolute ankle from a slightly offset skeleton can double
// the length of a shin or make the foot jump when the preferred view changes.
const parents = {13:11,14:12,15:13,16:14,19:15,20:16,25:23,26:24,27:25,28:26,31:27,32:28}
function completePose(k,other) {
  for (const i of [0,11,12,23,24,13,14,15,16,19,20,25,26,27,28,31,32]) {
    if (k[i] || !other[i]) continue
    const j=parents[i]
    if (!j) {
      k[i]=other[i]
      continue
    }
    if (!k[j] || !other[j]) continue
    const offset=other[i].map((v,n)=>v-other[j][n])
    if (Math.hypot(...offset)>(i>=31 || i===19 || i===20 ? .34 : .65)) continue
    k[i]=k[j].map((v,n)=>round(v+offset[n]))
    k[i][1]=Math.max(.03,k[i][1])
  }
}

// Prefer a recent, clearly observed leg lift over an angle cropped at the
// waist. An isolated high foot with no rising knee is not enough.
function lifted(k) {
  for (const i of [0,1]) {
    const hip=k[23+i], knee=k[25+i], ankle=k[27+i]
    if (hip && knee && ankle && knee[1]>hip[1]-.32 && ankle[1]>.40 &&
        ankle[1]<hip[1]+.5 && ankle[1]>(k[28-i]?.[1] ?? .20)+.23) return true
  }
  return false
}

// Shared by the live room and offline review of labelled camera poses.
// Rank fresh views first. The same ordered list supplies missing joints.
export function preferredView(a,recent,t) {
  // A delayed laptop pose used to hide a kick already seen by a
  // phone. Use a short preference for the current angle only when
  // capture times and visible joints are otherwise comparable.
  const rank=o=>{
    let complete=0
    for (const i of [13,14,15,16,25,26,27,28,31,32]) if (o.p.k[i]) complete++
    const kick=o.t>=a.seenAt && lifted(o.p.k)
    return .36*o.fit.quality+complete*.027+(o.cam.primary ? .12 : 0)+(kick ? .36 : 0)+
      (o.cam===a.source ? .18 : 0)-(t-o.t)/320
  }
  return recent.sort((l,r)=>rank(r)-rank(l))[0]
}

export function updatePose(a,recent) {
  const best=recent[0]
  const k=joints(best,a)
  for (const o of recent.slice(1)) {
    const paired=!o.ambiguous && o.streak>=3 && !best.ambiguous && best.streak>=3
    if (Math.abs(o.t-best.t)>115 || distance(best,o)>(paired ? 1.15 : .8)) continue
    const other=joints(o,a)
    orient(other,k)
    completePose(k,other)
  }
  if (!a.pose || best.t>a.seenAt) {
    a.pose ??= new Athlete()
    a.k=a.pose.update(k,best.t)
    a.source=best.cam
    a.seenAt=best.t
  } else if (best.t===a.seenAt && recent.length>1) {
    // A slightly delayed camera may supply missing landmarks. Retain
    // the original stamp and never mutate a frame already recorded.
    orient(k,a.k)
    a.k=a.k.slice()
    completePose(a.k,k)
  }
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

// Choose clothing separately from the best pose. A phone seeing a kick
// shouldn't change the player's colours with every camera handoff. Let
// another clear angle supply missing details, e.g. feet below the laptop.
function dress(track,o) {
  const {appearance,shirt}=o.p
  if ((!appearance && !shirt) || (track.appearance && (o.ambiguous || o.streak<3))) return
  const next=appearance?.shirt || !shirt ? appearance : {...appearance,shirt}
  const previous=track.appearance
  if (!previous || o.cam.primary || o.cam===track.clothingSource || o.t-track.clothingTime>900) {
    track.appearance={...previous,...next}
    track.clothingSource=o.cam
    track.clothingTime=o.t
  } else if (Object.keys(next).some(key=>previous[key]==null)) {
    track.appearance={...next,...previous}
  }
}

// A repeated simultaneous count is evidence of how many people the group
// contains. Never accumulate held poses or add up different cameras. This
// is a prior for uncertain arrivals, not a limit on the number of players.
function recordGroup(cam,observations) {
  const t=cam.lastPose
  const n=observations.filter(o=>o.t===t).length
  const times=cam.countTimes ??= []
  for (let i=1;i<=n;i++) {
    const exposures=times[i] ??= []
    exposures.push(t)
    if (exposures.length>4) exposures.shift()
    if (exposures.length===4 && t-exposures[0]<=2000) {
      cam.groupSeen ??= []
      cam.groupSeen[i]=t
    }
  }
}

function groupSize(cameras,t) {
  let n=0
  for (const {groupSeen} of cameras) {
    if (!groupSeen) continue
    for (let i=n+1;i<groupSeen.length;i++) if (t-groupSeen[i]<45000) n=i
  }
  return n
}

// A new sighting alongside the existing group may be a split from another
// view. Wait for separation, two independent angles, or continued evidence
// from that angle. Someone entering alongside everyone else passes quickly.
function confirmed(a,best,recent,tracks,size,t) {
  const present=tracks.filter(b=>b.id && t-b.t<2600)
  if (size>=2 && present.length>=size) {
    const split=present.some(b=>distance(a,b)<3 && !(t-a.distinct?.get(b)<2000))
    if (split) a.uncertain=t
    const independent=recent.length>=2 && recent.every(o=>o.streak>=3 && !o.ambiguous) &&
      present.every(b=>distance(a,b)>2)
    if (!independent && t-a.uncertain<900) return best.t-best.since>=5000
  }
  const close=present.some(b=>distance(a,b)<1.55 && !recent.some(o=>b.samples.get(o.cam)?.t===o.t))
  const required=close ? (best.cam.primary ? 6 : 10) : (best.cam.primary ? 3 : 5)
  return (recent.length>=2 && !close) || best.streak>=required
}

// A track has at most one observation from any given camera at a time.
// Only direct, timestamped associations are available to the referee.
class People {
  nextId=1
  tracks=[]

  assign(cam,t,primary) {
    const observations=[]
    let bias
    for (const p of cam.frame.players) {
      const time=p.seenAt ?? cam.frame.t
      if (p.faded || time<=cam.lastPose || t-time>410) continue
      if (!observations.length) bias=hipBias(cam,t)
      const o=observation(p,cam,bias)
      if (!o) continue
      // The correction learned in the far corner need not apply near the
      // laptop. Keep a direct match when correction would pull it away.
      if (bias && this.tracks.some(track=>{
        const anchor=track.samples.get(primary)
        return anchor && Math.abs(anchor.t-o.t)<135 && distance(anchor,o.raw)<.55 &&
          distance(anchor,o.raw)<distance(anchor,o)
      })) {
        o.x=o.raw.x
        o.z=o.raw.z
      }
      observations.push(o)
    }
    if (!observations.length) return
    cam.lastPose=Math.max(...observations.map(o=>o.t))
    recordGroup(cam,observations)
    const pairs=[]
    for (const o of observations) {
      for (const track of this.tracks) {
        // Prefer an established, plausible match over a tentative duplicate.
        const score=cost(track,o)+(track.id ? 0 : .38)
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
        if ((!cam.primary && cam.fit.quality<.60) ||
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
      o.since=consistent ? last.since : o.t
      if (!cam.primary && consistent) {
        const anchor=track.samples.get(primary)
        o.agrees=anchor && Math.abs(o.t-anchor.t)<180 ? distance(anchor,o)<.38 : last.agrees
      }
      track.samples.set(cam,o)
      // A short average of stable primary observations dampens depth jumps at handoffs.
      if (cam.primary && o.streak>=3) {
        const c=track.center
        if (!c || o.t-c.t>30000) track.center={x:o.x,z:o.z,t:o.t}
        else {
          const w=.08
          c.x+=(o.x-c.x)*w
          c.z+=(o.z-c.z)*w
          c.t=o.t
        }
      }
      dress(track,o)
      if (cam.primary || !track.shirt) track.shirt=o.p.shirt ?? track.shirt
      track.t=Math.max(track.t,o.t)
      track.hits++
      track.dirty=true
      if (!cam.primary && !o.ambiguous && o.streak>=3) {
        const anchor=track.samples.get(primary)
        if (anchor && !anchor.ambiguous && anchor.streak>=3 && Math.abs(anchor.t-o.t)<135 &&
            distance(anchor,o)<1.3 && distance(anchor,o.raw)<2.5) {
          cam.hipPairs ??= []
          cam.hipPairs.push({x:anchor.x,z:anchor.z,t:o.t,lx:o.lx,lz:o.lz,cos:o.fit.cos,sin:o.fit.sin})
          if (cam.hipPairs.length>90) cam.hipPairs.shift()
        }
      }
      // Avoid overconfident ID changes at a crossing, after reacquisition
      // or while an auxiliary camera's alignment is still uncertain.
      const measured=track.measured ?? track
      if (track.id && o.streak>=3 && !o.ambiguous && distance(measured,o)<.68 &&
          distance(measured,o.raw)<.68 && o.fit.quality>=.68) {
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
        if (Math.max(t-a.t,t-b.t)>1500) continue
        let distinct=false
        for (const [cam,o] of a.samples) {
          const other=b.samples.get(cam)
          if (!other || o.p.id===other.p.id) continue
          // A brief occlusion changes the timestamp of only one person.
          // Keep the two identities if this camera was following both
          // continuously before one stepped in front of the other.
          const overlap=Math.min(o.t,other.t)-Math.max(o.since,other.since)
          // Preserve independent identities beyond the lifetime of the
          // last samples. Weak keys expire with the other track.
          if (o.t===other.t && Math.min(o.streak,other.streak)>=4 && distance(o,other)>.48) {
            a.distinct ??= new WeakMap()
            b.distinct ??= new WeakMap()
            a.distinct.set(b,o.t)
            b.distinct.set(a,o.t)
          }
          if (o.t===other.t || (a.source===cam && b.source===cam && overlap>=400)) distinct=true
        }
        const together=a.distinct?.get(b)
        // Even a long split across angles is safe if both original local
        // tracks have been observed continuously since the joint sighting.
        const continuous=p=>[...p.samples.values()].some(o=>o.since<=together && t-o.t<430)
        if (d>.8 || distinct || t-together<20000 ||
            (together!=null && continuous(a) && continuous(b)) ||
            (d>.52 && appearance(a.shirt,b.shirt)>.46)) continue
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
    for (const cam of cameras) this.assign(cam,t,cameras[0])
    this.reconcile(t)
    const size=groupSize(cameras,t)
    if (cameras[0]?.view.room) this.support(cameras[0],t)
    const players=[]
    for (const a of this.tracks) {
      for (const [cam,o] of a.samples) if (t-o.t>2100 || !cameras.includes(cam)) a.samples.delete(cam)
      const recent=[...a.samples.values()].filter(o=>t-o.t<=365)
      if (recent.length && a.dirty) {
        a.dirty=false
        const best=preferredView(a,recent,t)
        let x=0,z=0,w=0
        for (const o of recent) {
          if (distance(best,o)>1.1) continue
          const weight=(o.cam.primary ? 2 : o.fit.quality)/(1+((t-o.t)/145)**2)
          x+=o.x*weight
          z+=o.z*weight
          w+=weight
        }
        x/=w
        z/=w
        // Keep visual corrections out of the acceptance gate for scoring.
        a.measured ??= {x:a.x,z:a.z,vx:0,vz:0,updated:a.updated}
        move(a.measured,{x,z},t,.57)
        if (t-a.center?.t<12000 && !recent.some(o=>o.cam.primary) && !best.agrees) {
          // A depth disagreement at a handoff often lasts until the next
          // clean reference pose. Limit that jump while the player stays
          // close. Release the correction as the player travels away.
          const delta=distance(a.center,{x,z})
          const f=.72*clamp((2.3-delta)/1.1,0,1)*clamp((12000-(t-a.center.t))/4000,0,1)
          x+=f*(a.center.x-x)
          z+=f*(a.center.z-z)
        }
        move(a,{x,z},t,.57)
        updatePose(a,recent)
        if (!a.id && confirmed(a,best,recent,this.tracks,size,t)) a.id=this.nextId++
      }
      if (!a.id || !a.k) continue
      const age=t-a.t
      const hold=a.hits>=12 ? 1650 : 660
      // When a nearer player masks a well established track, retain its
      // faded silhouette only while the overlap persists. Require a live
      // foreground pose in the reference camera and an overlap at loss.
      // This display hold never refreshes the track or its scoring links.
      if (age<=350) a.maskedAt=undefined
      else if (age<3500 && a.hits>=20 && (age<720 || t-a.maskedAt<360)) {
        const blocked=this.tracks.some(b=>{
          if (!b.id || b.z+.8>a.z || !(t-b.samples.get(cameras[0])?.t<350)) return false
          return Math.abs(a.x/a.z-b.x/b.z)<.34/b.z+.29/a.z
        })
        if (blocked) a.maskedAt=t
      }
      if (age>hold && !(t-a.boxTime<720 && age<2450) && !(age<3500 && t-a.maskedAt<360)) continue
      const faded=!recent.length
      // Coast a short, bounded distance, then hold and fade. The projected
      // position never feeds back into the identity or scoring history.
      const dt=clamp(age-350,0,200)
      const k=faded ? a.k.map(v=>v && [round(v[0]+a.vx*dt),v[1],round(v[2]+a.vz*dt)]) : a.k
      players.push({id:a.id,k,faded,views:recent.length,seenAt:a.seenAt,appearance:a.appearance})
    }
    return players
  }
}

function ballSightings(cameras,t) {
  const points=[]
  const stereo=stereoDepth(cameras,cameras[0].frame)
  for (const cam of cameras) {
    // The fitted offset pairs optical exposures. A single-view packet
    // already has a laptop timestamp used by the flight and pose trackers.
    const {ball,t:time}=cam.frame
    if (!ball || cam.frame.ballEstimated || t-time>125 || ball[3]<.42) continue
    if (!cam.primary) {
      // The reference depth already includes this camera's ray. Counting
      // the same observation again would pull it back to the old range.
      if (stereo && cam.calibration.fit && t-cameras[0].frame.t<=80) continue
      if (cam.view.room?.lowPatch) continue
      // Exclude persistent blue background patches and abrupt target swaps.
      const history=cam.log.frames
      let prev=closest(history,time-120)
      if (!prev.ball || prev.ballEstimated || prev.t>=time) {
        prev=null
        for (let j=history.length-2;j>=0 && time-history[j].t<=245;j--) {
          if (history[j].t<time && history[j].ball && !history[j].ballEstimated) { prev=history[j];break }
        }
      }
      if (!prev || time-prev.t>260) continue
      const dx=ball[0]-prev.ball[0]*ball[2]/prev.ball[2], dy=ball[1]-prev.ball[1]
      const step=Math.hypot(dx,dy)
      // A tiny moving ball can reach the depth limit in a portrait view.
      // Demand significant travel then, instead of losing the entire arc.
      if (step>.5+.014*(time-prev.t)) continue
      // At the apex the projected ball can move less than a pixel. A
      // recently moving high arc may continue through a brief occlusion,
      // but a static blue light cannot acquire that initial lock.
      const high=ball[1]>1.6 && ball[3]>=.6
      const prior=cam.movingBall
      const near=high && prior && time-cam.movedAt<=800 &&
        Math.abs(ball[0]/ball[2]-prior[0]/prior[2])<.075 && Math.abs(ball[1]-prior[1])<.75
      const resumed=near && time-cam.movedAt>225 && step<.3 &&
        Math.abs(ball[0]/ball[2]-prior[0]/prior[2])>.012
      if (resumed || step>=(ball[2]>=8.95 ? .21 : .08)) {
        cam.movedAt=time
        cam.movingBall=ball
      } else if (!(time-cam.movedAt<=(near ? 225 : 140))) continue
    }
    // Bridge a short occlusion only while the last two-ray check is recent.
    let correction
    if (cam.primary) correction=stereo
    else if (!cam.align.fit || t-cam.calibration.hit?.time<500) {
      correction=projectPhone(cam.calibration.fit,cam.frame,cameras[0].view.room)
    }
    points.push({ball,fit:cam.fit,primary:cam.primary,time,height:cam.view.room?.cameraHeight,...correction})
  }
  return points
}

export class CombinedRoom {
  id='combined'
  name='Combined'
  log=new Timeline()
  frameTime=-Infinity
  cameras=new Map()
  people=new People()
  solver=new CalibrationWorker()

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
    if (ready.length<2 && this.solver.worker) this.solver.stop()
    if (!ready.length) return
    const t=Math.max(...ready.map(v=>v.log.frames.at(-1).t))
    if (t-this.frameTime<25) return
    const primary=ready.find(v=>v.id==='laptop') ?? (ready.includes(this.primary) ? this.primary : ready[0])
    if (primary!==this.primary || !this.cameras.has(primary)) {
      this.cameras.clear()
      this.primary=primary
      this.people.tracks=[]
      this.flight=new SharedFlight()
      this.log=new Timeline()
    }
    this.frameTime=t
    const ordered=[primary,...ready.filter(v=>v!==primary)]
    const aligned=[],pending=[]
    for (const view of ordered) {
      let cam=this.cameras.get(view)
      if (!cam) {
        cam={view,epoch:view.epoch,log:view.log,primary:view===primary,align:new Alignment(),
          calibration:new BallCalibration(),rays:[],readAt:-Infinity,lastPose:-Infinity,links:[]}
        this.cameras.set(view,cam)
      }
      cam.frame=view.log.frames.at(-1)
      readRays(cam,t)
      if (cam.primary) cam.fit=origin
      else {
        cam.calibration.update(aligned[0].rays,cam.rays,t,this.solver)
        const sync=Math.min(aligned[0].frame.t,cam.frame.t)
        cam.fit=cam.align.update(closest(primary.log.frames,sync),closest(view.log.frames,sync)) ??
          floorPose(cam.calibration.fit)
        if (!cam.calibration.fit) {
          const a=aligned[0].rays.at(-1),b=cam.rays.at(-1)
          const current=a && b && t-Math.min(a.t,b.t)<1800
          const detail=current ? cam.calibration.report : {state:'waiting'}
          pending.push({name:view.name,...detail})
        }
      }
      if (cam.fit) aligned.push(cam)
    }
    const players=this.people.step(aligned,t)
    const cameras=aligned.map(c=>{
      const {fit}=c.calibration
      const location=floorPose(fit) ?? c.fit
      const camera={name:c.view.name,x:round(location.tx),z:round(location.tz),
        yaw:round(Math.atan2(location.sin,location.cos))}
      if (fit) camera.calibration={samples:fit.count,offset:fit.offset,error:round(fit.error),support:round(fit.support)}
      return camera
    })
    const frame={t,players,...this.flight.sample(ballSightings(aligned,t),t,players),anchored:aligned[0].frame.anchored,
      fusion:{sources:ready.length,aligned:aligned.length,primary:primary.name,cameras,pending,
        learning:ready.length>1 && !cameras.some(c=>c.calibration),
        estimated:players.filter(p=>p.faded).length}}
    const delayed=delayedStereo(aligned,this.log.frames,t)
    if (delayed) frame.delayedStereo=delayed
    this.log.add(frame)
    return frame
  }
}

export function setupFusion(ref) {
  const room=ref.combined=new CombinedRoom()
  ref.captureCombined=now=>{
    const frame=room.capture(ref.views,now)
    if (frame) ref.trace?.calibration?.(frame)
    return frame
  }
  ref.resolvePlayer=(view,id,time)=>room.resolve(view,id,time)
  return room
}
