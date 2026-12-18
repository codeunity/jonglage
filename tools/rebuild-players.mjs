// Offline only. This requires reviewed camera-local identities. Each person
// has a unique, manually assigned outfit shared by all angles, including
// any timed corrections where a camera reused a number. Never group live
// colour samples or similar-looking shirts this way.
import fs from 'node:fs'
import { parseArgs } from 'node:util'
import { pathToFileURL } from 'node:url'
import { preferredView, updatePose } from '../public/fusion.js'
import { frameIndex } from '../public/space.js'

const median=values=>values.sort((a,b)=>a-b)[values.length>>1]
const distance=(a,b)=>Math.hypot(a.x-b.x,a.z-b.z)
const round=x=>Math.round(x*1000)/1000

function identities(combined) {
  const outfits={},ids=new Map()
  function lookup(view,local,t) {
    const saved=view.outfits?.[local]
    const profile=Array.isArray(saved) ? saved.findLast(p=>p.from<=t) : saved
    if (!profile) throw new Error('Missing reviewed identity in '+view.name+' for '+local+' at '+t)
    const {from,...kit}=profile
    const key=JSON.stringify(kit,Object.keys(kit).sort())
    if (!ids.has(key)) {
      const id=ids.size+1
      ids.set(key,id)
      outfits[id]=kit
    }
    return ids.get(key)
  }
  // Preserve the initial numbering before following later ID changes.
  for (const [id,profile] of Object.entries(combined.outfits ?? {})) {
    const first=Array.isArray(profile) ? profile[0] : profile
    lookup(combined,id,first.from ?? 0)
  }
  return {outfits,lookup}
}

function exposures(view,primary,lookup) {
  if (!primary && !view.roomPose) throw new Error('Missing fixed camera pose for '+view.name)
  const {x=0,z=0,yaw=0,scale=1}=view.roomPose ?? {}
  const fit={cos:Math.cos(yaw),sin:Math.sin(yaw),quality:primary ? 1 : .8}
  const cam={primary},byId=new Map()
  for (const frame of view.frames) for (const p of frame.players) {
    if (p.faded) continue
    const l=p.k[23] ?? p.k[24],r=p.k[24] ?? l
    if (!l || !(p.k[11] || p.k[12])) continue
    const id=lookup(view,p.id,frame.t)
    const t=p.seenAt ?? frame.t
    if (!byId.has(id)) byId.set(id,[])
    const list=byId.get(id)
    if (list.length && t<=list.at(-1).t) continue
    const lx=(l[0]+r[0])/2,lz=(l[2]+r[2])/2
    list.push({p,t,cam,fit,lx,lz,x:x+scale*(fit.cos*lx-fit.sin*lz),
      z:z+scale*(fit.sin*lx+fit.cos*lz)})
  }
  return byId
}

// For fixed cameras use paired exposures across the whole recording.
// In particular a player blocked at the beginning can be placed using
// the same player's later observations. Ignore isolated bad ranges.
function align(list,reference) {
  const dx=[],dz=[],cells=new Map()
  const cell=o=>Math.round(o.x/.55)+','+Math.round(o.z/.55)
  for (const o of list) {
    const i=frameIndex(reference,o.t),a=reference[i],b=reference[i+1]
    const p=b && b.t-o.t<o.t-a.t ? b : a
    if (!p || Math.abs(o.t-p.t)>125 || distance(o,p)>2.6) continue
    dx.push(p.x-o.x)
    dz.push(p.z-o.z)
    const key=cell(o)
    if (!cells.has(key)) cells.set(key,{dx:[],dz:[]})
    const local=cells.get(key)
    local.dx.push(p.x-o.x)
    local.dz.push(p.z-o.z)
  }
  if (dx.length<5) return
  const x=median(dx),z=median(dz)
  for (const local of cells.values()) {
    // Learn the residual locally when a player often returns to the
    // same part of the room. Keep sparse cells close to the global fit.
    const w=local.dx.length/(local.dx.length+12)
    local.x=(1-w)*x+w*median(local.dx)
    local.z=(1-w)*z+w*median(local.dz)
  }
  for (const o of list) {
    const local=cells.get(cell(o))
    o.x+=local?.x ?? x
    o.z+=local?.z ?? z
  }
}

// A bad torso crop can shift the apparent range by several metres. Check
// each candidate against both sides of the exposure before using its pose.
// Isolated sightings with no neighbours have no basis for correction.
function supported(lists) {
  const all=lists.flat().sort((a,b)=>a.t-b.t)
  // A slow phone sometimes has only three readings around a bad crop.
  // Check for a single excursion between two consistent neighbours.
  for (const list of lists) for (let i=1;i<list.length-1;i++) {
    const a=list[i-1],o=list[i],b=list[i+1]
    if (b.t-a.t<1000 && distance(a,b)<.85 && Math.min(distance(a,o),distance(b,o))>1.35)
      o.outlier=true
  }
  for (const o of all) {
    const start=frameIndex(all,o.t-500),end=frameIndex(all,o.t+500)
    const nearby=all.slice(start,end+1).filter(p=>Math.abs(p.t-o.t)<=500)
    if (nearby.length<5) continue
    const center={x:median(nearby.map(p=>p.x)),z:median(nearby.map(p=>p.z))}
    if (distance(o,center)>1.35 && nearby.filter(p=>distance(p,center)<.85).length>nearby.length/2)
      o.outlier=true
  }
  // Smooth only hip translation. The best actual exposure still supplies
  // every limb, so a quick kick keeps its original timing and height.
  return lists.map(list=>list.filter(o=>!o.outlier).map(o=>{
    const start=frameIndex(all,o.t-240), end=frameIndex(all,o.t+240)
    let x=0,z=0,total=0
    for (let i=start;i<=end;i++) {
      const p=all[i],dt=Math.abs(o.t-p.t)
      if (p.outlier || dt>240 || distance(p,o)>1.15) continue
      const w=(p.cam.primary ? 4 : 1)/(1+(dt/100)**2)
      total+=w
      x+=w*p.x
      z+=w*p.z
    }
    return {...o,x:x/total,z:z/total}
  }))
}

function draw(track,t) {
  const recent=[]
  for (const list of track.lists) {
    const o=list[frameIndex(list,t)]
    if (o && o.t<=t && t-o.t<=365) recent.push(o)
  }
  if (recent.length) {
    const best=preferredView(track,recent,t)
    if (!track.k || best.t>track.seenAt) {
      let {x,z}=best
      const dt=best.t-track.seenAt
      if (dt<1650) {
        const amount=Math.min(.65,(.08+.002*dt)/Math.max(.01,distance(track,{x,z})))
        x=track.x+amount*(x-track.x)
        z=track.z+amount*(z-track.z)
      }
      track.x=x
      track.z=z
      updatePose(track,recent)
    }
  }
  if (!track.k) return
  // Only bridge longer gaps when a nearby measurement of the same
  // reviewed player exists on both sides. Preserve the last real time.
  if (!recent.length) {
    const age=t-track.seenAt
    if (age>2600) return
    const next=track.lists.map(list=>list[list[0]?.t>t ? 0 : frameIndex(list,t)+1])
      .filter(o=>o && o.t-track.seenAt<=2600 && distance(track,o)<1.5)
      .sort((a,b)=>a.t-b.t)[0]
    if (next) {
      const w=age/(next.t-track.seenAt)
      const k=track.k.map(p=>p && [round(p[0]+w*(next.x-track.x)),p[1],round(p[2]+w*(next.z-track.z))])
      return {id:track.id,k,seenAt:track.seenAt,views:0,faded:true}
    }
    if (age>1650) return
  }
  const {id,k,seenAt}=track
  return {id,k,seenAt,views:recent.length,faded:!recent.length}
}

// A focused second detector pass may recover a small figure that the
// original full-frame detector missed. Keep reviewed additions separate
// so every individual camera replay remains available for comparison.
function withObservations(view,extra) {
  if (!extra) return view
  if (view.name!==extra.name) throw new Error('Review belongs to another camera')
  const outfits={...view.outfits}
  for (const [id,kit] of Object.entries(extra.outfits)) {
    if (outfits[id]) throw new Error('Reviewed pose would overwrite an existing camera ID')
    outfits[id]=kit
  }
  const additions=new Map(extra.frames.map(f=>[f.t,f.players]))
  const frames=view.frames.map(f=>{
    const players=additions.get(f.t)
    if (!players) return f
    additions.delete(f.t)
    return {...f,players:[...f.players,...players]}
  })
  if (additions.size) throw new Error('Unknown camera timestamp in reviewed poses')
  return {...view,outfits,frames}
}

export function rebuildReviewedPlayers(session,observations=[]) {
  const {combined}=session
  if (!combined?.frames?.length || !session.angles?.length) throw new Error('Expected a combined replay')
  if (new Set(combined.frames.map(f=>f.fusion?.primary)).size>1)
    throw new Error('Split reference camera changes into separate recordings before rebuilding')
  const {outfits,lookup}=identities(combined)
  const cameras=[session,...session.angles].map((view,i)=>
    exposures(withObservations(view,observations[i]),i===0,lookup))
  const tracks=Object.keys(outfits).map(key=>{
    const id=Number(key),lists=cameras.map(cam=>cam.get(id) ?? [])
    for (const list of lists.slice(1)) align(list,lists[0])
    return {id,lists:supported(lists)}
  })
  const frames=combined.frames.map(f=>{
    if (f.cut) throw new Error('Split camera cuts into separate recordings before rebuilding')
    const players=tracks.map(track=>draw(track,f.t)).filter(Boolean)
    const estimated=players.filter(p=>p.faded).length
    return {...f,players,fusion:{...f.fusion,estimated}}
  })
  // Keep the original calls, timing and confidence. Translate an existing
  // shared number only. Never assign an owner to an unresolved event.
  const events=session.events.map(e=>e.player==null ? e :
    {...e,player:lookup(combined,e.player,e.time)})
  return {...session,events,combined:{...combined,frames,outfits}}
}

if (process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  const {values,positionals:[file]}=parseArgs({allowPositionals:true,options:{
    session:{type:'string'},out:{type:'string'},observations:{type:'string'},'reviewed-outfits':{type:'boolean'}
  }})
  if (!file || !values.out || !values['reviewed-outfits']) {
    throw new Error('Use an archive with unique reviewed outfits, --reviewed-outfits --session N --out NEW_FILE')
  }
  const root=JSON.parse(fs.readFileSync(file,'utf8'))
  const index=Number(values.session)-1
  const session=[root,...(root.archive ?? [])][index]
  if (!session) throw new Error('Unknown session')
  const observations=values.observations && JSON.parse(fs.readFileSync(values.observations,'utf8'))
  const updated=rebuildReviewedPlayers(session,observations)
  if (index===0) Object.assign(root,updated)
  else root.archive[index-1]=updated
  const result=JSON.stringify(root)
  if (Buffer.byteLength(result)>32*1024*1024) throw new Error('Replay exceeds the host size limit')
  fs.writeFileSync(values.out,result,{flag:'wx'})
}
