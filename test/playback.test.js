import test from 'node:test'
import assert from 'node:assert/strict'
import { LiveMotion, replaySample, ballStep, reviewFrames } from '../public/playback.js'
import { frameIndex } from '../public/space.js'
import { replayFiles } from '../public/lab.js'

const sample=(frames,t)=>replaySample(frames,frameIndex(frames,t),t)
function player(x,id=1,seenAt) {
  const k=[]
  k[0]=[x,1.7,3]
  k[23]=[x,1,3]
  k[25]=[x,.56,3]
  k[27]=[x,.12,3]
  return {id,k,seenAt}
}
const frame=(t,x)=>({t,players:[player(x)],ball:[x,1,3,.8]})

test('delayed stereo corrects only the original measured sample, never across cuts or conflicting views',()=>{
  const frames=[0,50,100,150].map(t=>({...frame(t,.3),sight:[0,1,0],fusion:{primary:'Laptop'}}))
  frames[3].delayedStereo=[{time:52,target:50,depth:3.5,weight:.8}]
  const raw=structuredClone(frames)
  const reviewed=reviewFrames(frames)
  assert.deepEqual(frames,raw)
  assert.equal(reviewed[3],frames[3])
  assert.ok(reviewed[1].triangulated)
  assert.ok(Math.abs(reviewed[1].ball[2]-3.1)<1e-8)
  assert.ok(Math.abs(reviewed[1].ball[0]/reviewed[1].ball[2]-.1)<1e-8)
  frames[2].cut=true
  assert.equal(reviewFrames(frames)[1],frames[1])
  delete frames[2].cut
  frames[3].delayedStereo.push({time:53,target:50,depth:2.5,weight:.9})
  assert.equal(reviewFrames(frames)[1],frames[1])
})

test('a late measured phone fix replaces a projection even when captured earlier',()=>{
  const frames=[frame(0,0),frame(80,.12),frame(120,.18)]
  for (const f of frames) f.fusion={primary:'Laptop'}
  frames[1].ballEstimated=true
  frames[2].ballTime=67
  const fix=sample(frames,120)
  assert.equal(fix.ball[0],.18)
  assert.ok(!fix.ballEstimated)
})

test('review can reconstruct a short free flight with four anchors, never a reversal or cut',()=>{
  const frames=[-100,0,100,200,300].map(t=>frame(t,t/1000))
  frames[0].ball[1]=frames[4].ball[1]=.9
  frames[2].ball=null
  const out=reviewFrames(frames)
  assert.ok(out[2].ballEstimated)
  assert.ok(Math.abs(out[2].ball[1]-1.04905)<.0001)
  assert.equal(out[2].ball[3],0)
  assert.equal(frames[2].ball,null)
  assert.equal(reviewFrames(frames,[{time:100,kind:'count'}])[2].ball,null)
  assert.equal(reviewFrames(frames,[{time:100,kind:'hand'}])[2].ball,null)
  assert.ok(reviewFrames(frames,[{time:100,kind:'correction'}])[2].ballEstimated)
  frames[2].cut=true
  assert.equal(reviewFrames(frames)[2].ball,null)
  frames[2].cut=false
  frames[4].ball[1]=1.65
  assert.equal(reviewFrames(frames)[2].ball,null)
})

test('capture times align asynchronous poses and ball motion, including repeated frames',()=>{
  const frames=[0,50,100,150,200,250].map(t=>{
    const seenAt=Math.max(0,Math.floor((t-50)/100)*100)
    const ballTime=Math.max(0,t-50)
    return {t,players:[player(seenAt/1000,1,seenAt)],ballTime,ball:[ballTime/1000,1,3,.8]}
  })
  const before=structuredClone(frames)
  for (const t of [50,65,100,136,190,75,0]) {
    const shown=sample(frames,t)
    assert.ok(Math.abs(shown.ball[0]-t/1000)<1e-8)
    assert.ok(Math.abs(shown.players[0].k[0][0]-t/1000)<1e-8)
    assert.equal(shown.ball[3],.8)
  }
  assert.deepEqual(frames,before)
})

test('legacy replay holds no longer stall a swing and changing poses preserve bone length',()=>{
  const frames=[frame(0,0),frame(60,0),frame(120,0)]
  frames[2].players[0].k[27]=[.352,.296,3]
  const foot=sample(frames,60).players[0].k[27]
  assert.ok(foot[0]>0 && foot[0]<.352)
  assert.ok(Math.abs(Math.hypot(foot[0],foot[1]-.56)-.44)<1e-6)
  assert.deepEqual(sample(frames,120).players[0].k[27],[.352,.296,3])
})

test('irregular ball observations preserve reversals, estimates and timing',()=>{
  const frames=[frame(0,0),frame(60,.4),frame(160,.55),frame(195,.2)]
  frames[1].ballEstimated=true
  for(let t=0;t<=195;t++) {
    const {ball}=sample(frames,t)
    assert.ok(ball[0]>=0 && ball[0]<=.55)
  }
  assert.equal(sample(frames,60).ball[0],.4)
  assert.equal(sample(frames,90).ballEstimated,true)
  assert.equal(sample(frames,160).ball[0],.55)
  assert.ok(!sample(frames,160).ballEstimated)
})

test('no bridging over cuts, impossible speeds, missing players, camera switches or occlusions',()=>{
  const a=frame(0,0)
  for (const b of [frame(201,.3),frame(50,3),{...frame(80,.3),cut:true},
    {...frame(80,.3),fusion:{primary:'Phone 2'}},{...frame(80,.3),players:[],ball:null}]) {
    const frames=[a,b,frame(b.t+45,.4)]
    const shown=sample(frames,43)
    assert.ok(!ballStep(a,b))
    assert.equal(shown.ball[0],0)
    assert.equal(shown.players[0].k[23][0],0)
  }
  const hidden=frame(80,.3)
  hidden.players[0].faded=true
  assert.equal(sample([a,hidden],40).players[0].k[23][0],0)
  const lost={t:45,players:[],ball:null}
  assert.equal(sample([a,lost,frame(95,.1)],65).ball,null)
})

test('a late pose from a second person does not restart a live transition',()=>{
  const live=new LiveMotion()
  const a=player(0,1,0),b=player(0,2,0),c=player(.3,1,100),d=player(-.15,2,140)
  live.sample({t:0,players:[a,b]},0)
  const first=live.sample({t:100,players:[c,b]},100)
  const update={t:140,players:[c,d]}
  const middle=live.sample(update,140)
  const last=live.sample(update,170)
  assert.ok(middle.players[0].k[23][0]>first.players[0].k[23][0])
  assert.equal(last.players[0].k[23][0],.3)
  assert.ok(last.players[1].k[23][0]>-.15 && last.players[1].k[23][0]<0)
  assert.equal(live.sample(update,225),update)
})

test('archived sessions have independent playheads, durations and events across all angles',()=>{
  const file={name:'Recent',frames:[frame(1500,0)],events:[{time:100}]}
  const other={name:'Older',frames:[frame(750,0)],events:[{time:200}]}
  other.angles=[{name:'Phone',frames:[frame(1000,.2)]}]
  other.combined={name:'Both',frames:[frame(950,.1)]}
  const files=replayFiles({...file,archive:[other]})
  const recent=files.get('file'),both=files.get('file/archive1/combined'),phone=files.get('file/archive1/1')
  assert.equal(files.size,4)
  assert.equal(recent.session.end,1500)
  assert.equal(both.session.end,1000)
  assert.equal(both.session.count,2)
  assert.equal(both.session,phone.session)
  assert.equal(both.events,other.events)
  assert.notEqual(both.session,recent.session)
})
