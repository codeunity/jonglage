import test from 'node:test'
import assert from 'node:assert/strict'
import { Room, Timeline, LiveMotion, frameIndex } from '../public/space.js'
import { poseTiles, mergeTiles } from '../public/pose.js'
import { framing, FramingGuide, telemetry } from '../public/framing.js'
import { review } from '../public/lab.js'

function player(id,x,y,scale,shoes=true) {
  const shoulders={x,y},hips={x,y:y+scale}
  const points=Array(33).fill(null)
  points[0]={x,y:y-.09}
  points[11]=shoulders
  points[23]=hips
  points[13]={x:x-.12,y:y+.08,z:-.13}
  if (shoes) points[27]={x,y:y+scale*2.7}
  return {id,shoulders,hips,scale,points}
}

test('wide frame workers remap their overlap without resurrecting off-crop hands',()=>{
  const tiles=poseTiles(640,360,true)
  assert.equal(tiles.length,2)
  assert.equal(poseTiles(360,640,true).length,1)
  assert.equal(poseTiles(640,360,false).length,1)
  const pose=Array.from({length:33},()=>({x:.5,y:.5,visibility:1}))
  pose[15].x=1.1
  const out=mergeTiles([{...tiles[0],landmarks:[pose],worldLandmarks:[[{z:.1}]]}],640)
  assert.equal(out.landmarks[0][11].x,.3125)
  assert.equal(out.landmarks[0][15].visibility,0)
  assert.equal(out.worldLandmarks[0][0].z,.1)
})

test('apparent size places people at different depths and occlusions expire',()=>{
  const room=new Room(16/9)
  const people=[player(1,.62,.35,.21),player(2,1.3,.46,.14)]
  const {players,ball}=room.step(100,{people,time:100},{x:.5,y:.4,r:.016,confidence:.85})
  assert.equal(players.length,2)
  assert.ok(players[0].k[23][2]<players[1].k[23][2])
  assert.ok(players[0].k[13][2]<players[0].k[23][2])
  assert.ok(players.every(p=>p.k[27][1]>=0))
  assert.equal(ball[0],0)
  assert.equal(ball[3],.85)
  assert.equal(room.step(150,null,null).ball,null)
  assert.equal(room.step(350,null,null).players[0].faded,true)
  assert.equal(room.step(500,null,null).players.length,0)
})

test('one partially detected torso cannot teleport a player or refresh their sighting',()=>{
  const room=new Room(16/9)
  const step=(time,scale)=>room.step(time+50,{time,people:[
    {...player(1,.7,.25,scale),poseTime:time}
  ]}).players[0]
  const initial=step(0,.22)
  const glitch=step(70,.10)
  assert.equal(glitch.k,initial.k)
  assert.equal(glitch.seenAt,0)
  const restored=step(150,.22)
  assert.equal(restored.seenAt,150)
  assert.equal(restored.k[23][2],initial.k[23][2])
  step(210,.10)
  const confirmed=step(270,.10)
  assert.equal(confirmed.seenAt,270)
  assert.ok(confirmed.k[23][2]>initial.k[23][2]*2)
})

test('a fast kick stays raised even if the planted leg goes behind somebody',()=>{
  function kick(delay) {
    const room=new Room(16/9)
    const stand=player(1,.72,.26,.2)
    const first=room.step(40,{time:0,people:[{...stand,poseTime:0}]}).players[0]
    const raised=player(1,.72,.26,.2)
    raised.points[27]={x:.85,y:.57}
    const next=room.step(65+delay,{time:65,people:[{...raised,poseTime:65}]}).players[0]
    assert.ok(next.k[27][1]>.5)
    assert.ok(Math.abs(next.k[23][1]-first.k[23][1])<.03)
    return next.k
  }
  assert.deepEqual(kick(30),kick(180),'worker latency must not change the movement')
})

test('placement advice accounts for brief high arcs as well as persistent cropped feet',()=>{
  const guide=new FramingGuide()
  const people=[player(1,.44,.35,.21,false),player(2,1.3,.46,.14)]
  assert.equal(framing(people,16/9).feet,1)
  assert.equal(guide.update(people,16/9,0),'')
  for(let i=1;i<6;i++)guide.update(people,16/9,i*250)
  assert.match(guide.update(people,16/9,1500),/Tilt down/)
  guide.observe({y:.046,r:.015},16/9,1530)
  assert.match(guide.update(people,16/9,1750),/Move back/)
  assert.equal(guide.footRate,.5)
  assert.equal(guide.update([],16/9,10000),'')
  assert.equal(guide.footRate,null)
})

test('recent review history stays bounded and seeks to the nearest preceding frame',()=>{
  const log=new Timeline()
  log.events.push({time:500},{time:31000})
  for(let t=0;t<=32500;t+=50)log.add({t})
  assert.equal(log.frames[0].t,2500)
  assert.equal(log.events.length,1)
  assert.equal(frameIndex(log.frames,2555),1)
  assert.equal(frameIndex(log.frames,99999),log.frames.length-1)
})

test('live display keeps raw history and moves joints between slower pose observations',()=>{
  const live=new LiveMotion()
  const before={id:1,k:[[0,1,2],null]}
  const after={id:1,k:[[1,2,3],[2,1,3]]}
  const initial={t:0,players:[before],ball:[0,1,2,.75]}
  const next={t:100,players:[after],ball:[1,1,2,.86]}
  const original=structuredClone(next)
  assert.equal(live.sample(initial,0),initial)
  const a=live.sample(next,100),b=live.sample(next,116)
  assert.ok(a.ball[0]>0 && a.ball[0]<b.ball[0] && b.ball[0]<1)
  assert.equal(a.ball[3],.86)
  assert.equal(a.players[0].k[1],after.k[1])
  const third={t:133,players:[{...after}],ball:[2,1,2,.96]}
  const c=live.sample(third,133)
  assert.ok(b.players[0].k[0][0]<c.players[0].k[0][0])
  assert.equal(live.sample(third,168),third)
  assert.deepEqual(next,original)
})

test('no display interpolation across lost ball, swapped people, or stalled cameras',()=>{
  const live=new LiveMotion()
  const first={t:0,players:[{id:1,k:[[0,1,2]]}],ball:[0,1,2,.9]}
  const other={t:50,players:[{id:2,k:[[3,2,1]]}],ball:null}
  const back={t:100,players:[],ball:[3,2,1,.65]}
  live.sample(first,0)
  const shown=live.sample(other,50)
  assert.equal(shown.ball,null)
  assert.equal(shown.players[0],other.players[0])
  assert.equal(live.sample(back,100).ball,back.ball)
  const late={...first,t:255}
  assert.equal(live.sample(late,255),late)
})

test('the faster live timeline keeps the full 30 seconds available for review',()=>{
  const log=new Timeline()
  for(let t=0;t<=32500;t+=25)log.add({t})
  assert.equal(log.frames[0].t,2500)
  assert.equal(log.frames.length,1201)
})

test('revising a reviewed decision does not add another observation',()=>{
  const totals={}
  review(totals,'hand',undefined,true)
  review(totals,'hand',true,false)
  review(totals,'hand',false,false)
  assert.deepEqual(totals.hand,{n:1,right:0})
  assert.deepEqual(telemetry({engine:'Rust/Wasm',frameMs:1.55},{ms:25.04,fps:6.1},23.968),
    {wasm:true,frameMs:1.6,poseMs:25,poseFps:6.1,fps:24})
})

test('a sudden smaller blue patch near the floor is isolated until the target rises or moves away',()=>{
  const room=new Room(1)
  const send=(t,r,y,confidence=.85,x=.4)=>room.step(t,null,{x,y,r,confidence})
  send(0,.02,.5)
  const patch=send(100,.01,.74,.57)
  assert.ok(patch.ball)
  assert.ok(room.lowPatch)
  send(200,.01,.74)
  assert.ok(room.lowPatch)
  send(300,.01,.49)
  assert.equal(room.lowPatch,null)
  send(400,.01,.74)
  assert.equal(room.lowPatch,null)
})
