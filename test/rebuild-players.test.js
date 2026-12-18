import test from 'node:test'
import assert from 'node:assert/strict'
import { rebuildReviewedPlayers } from '../tools/rebuild-players.mjs'

const dark={shirt:[35,30,31],pants:[20,40,90]}
const light={pants:[220,180,120],shirt:[35,30,31]}
const pose=(id,x,seenAt)=>{
  const k=[]
  for (const [j,y] of [[11,1.4],[23,.9]]) {
    k[j]=[x-.12,y,3]
    k[j+1]=[x+.12,y,3]
  }
  return {id,k,seenAt}
}
const shot=(t,...players)=>({t,players})
function session(times) {
  return {
    name:'Laptop',outfits:{1:dark,2:light},frames:[],
    angles:[{name:'Phone',outfits:{8:light,9:dark},frames:[],roomPose:{x:-2,z:0,yaw:0,scale:1}}],
    combined:{
      outfits:{1:dark,2:light},frames:times.map(t=>({
        t,players:[],fusion:{primary:'Laptop',estimated:0},ball:[0,.9,2,1]
      }))
    },
    events:[{time:100,player:2,kind:'count',localPlayer:8},{time:200,kind:'unclear'}]
  }
}

test('reviewed replay combines the same player once and preserves distinct teammates and calls',()=>{
  const s=session([0,100,200,600])
  s.frames=[shot(0,pose(1,0,0),pose(2,.5,0)),shot(100,pose(1,0,100))]
  s.angles[0].frames=[shot(0,pose(8,2.5,0),pose(9,2,0)),shot(600,pose(8,2.6,600))]
  const original=structuredClone(s)
  const r=rebuildReviewedPlayers(s)
  assert.deepEqual(s,original)
  assert.deepEqual(r.events,s.events)
  for (const f of r.combined.frames) {
    assert.deepEqual(f.players.map(p=>p.id),[1,2])
    assert.deepEqual(f.ball,[0,.9,2,1])
  }
  const first=r.combined.frames[0],last=r.combined.frames.at(-1)
  assert.deepEqual(first.players.map(p=>p.views),[2,2])
  assert.equal(first.players[1].k[23][0],.38)
  assert.equal(last.fusion.estimated,1)
  assert.equal(last.players[1].seenAt,600)
  assert.equal(last.players[0].seenAt,100)
})

test('a reused number changes owners only at its reviewed timestamp',()=>{
  const s=session([0,500,700])
  const history=[{...light,from:0},{...dark,from:500}]
  s.angles[0].outfits[8]=history
  s.angles[0].frames=[shot(0,pose(8,3,0)),shot(500,pose(8,1,500))]
  s.combined.outfits[6]=history
  s.events=[{time:490,player:6},{time:500,player:6},{time:700}]
  const r=rebuildReviewedPlayers(s)
  assert.deepEqual(r.events,[{time:490,player:2},{time:500,player:1},{time:700}])
  assert.deepEqual(r.combined.frames[0].players.map(p=>p.id),[2])
  assert.deepEqual(r.combined.frames[1].players.map(p=>[p.id,p.faded]),[[1,false],[2,true]])
})

test('held poses cannot refresh a track, and a short bridge needs a nearby return',()=>{
  for (const x of [.8,4]) {
    const s=session([0,600,1800,2400,4300])
    s.frames=[shot(0,pose(1,0,0)),shot(600,pose(1,0,0))]
    s.angles[0].frames=[shot(2400,pose(9,x+2,2400))]
    const frames=rebuildReviewedPlayers(s).combined.frames
    assert.equal(frames[1].fusion.estimated,1)
    if (x===.8) {
      const [p]=frames[2].players
      assert.equal(p.faded,true)
      assert.equal(p.views,0)
      assert.equal(p.seenAt,0)
      assert.equal(p.k[23][0],.48)
    } else assert.deepEqual(frames[2].players,[])
    assert.equal(frames[3].players[0].seenAt,2400)
    assert.deepEqual(frames[4].players,[])
  }
})

test('neighbouring exposures reject an isolated range jump',()=>{
  const times=[0,100,200,300,400,500,600]
  const s=session(times)
  s.frames=times.map(t=>shot(t,pose(1,t===300 ? 3 : 0,t)))
  const f=rebuildReviewedPlayers(s).combined.frames[3]
  assert.equal(f.players[0].seenAt,200)
  assert.equal(f.players[0].k[23][0],-.12)
})

test('rebuilding requires reviewed identities and a fixed reference',()=>{
  const s=session([0,100])
  s.angles[0].frames=[shot(0,pose(19,2,0))]
  assert.throws(()=>rebuildReviewedPlayers(s),/Missing reviewed identity/)
  delete s.angles[0].roomPose
  assert.throws(()=>rebuildReviewedPlayers(s),/Missing fixed camera pose/)
  s.combined.frames[1].fusion.primary='Phone'
  assert.throws(()=>rebuildReviewedPlayers(s),/reference camera changes/)
})

test('a focused camera pass only supplements the combined replay',()=>{
  const s=session([0,100])
  s.angles[0].frames=[shot(0),shot(100)]
  const extra={name:'Phone',outfits:{25:dark},frames:[shot(100,pose(25,2,100))]}
  const result=rebuildReviewedPlayers(s,[null,extra])
  assert.equal(result.combined.frames[1].players[0].id,1)
  assert.deepEqual(result.angles[0].frames[1].players,[])
  assert.equal(s.angles[0].outfits[25],undefined)
  assert.throws(()=>rebuildReviewedPlayers(s,[extra]),/another camera/)
  assert.throws(()=>rebuildReviewedPlayers(s,[null,{...extra,outfits:{9:dark}}]),/overwrite/)
  assert.throws(()=>rebuildReviewedPlayers(s,[null,{...extra,frames:[shot(900)]}]),/timestamp/)
})
