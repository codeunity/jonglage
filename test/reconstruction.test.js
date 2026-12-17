import test from 'node:test'
import assert from 'node:assert/strict'
import { LiveMotion, replaySample, reviewFrames } from '../public/playback.js'
import { SharedFlight } from '../public/trajectory.js'

const fusion={primary:'Laptop'}
const sight=[0,.93,0]
const event={kind:'count',time:300,part:'foot',player:3,identityConfidence:.92,scores:{touch:.85}}
function kick() {
  const rows=[]
  for (let t=0;t<=600;t+=50) {
    const k=[]
    k[31]=[.18,.96,2.54]
    rows.push({t,players:[{id:3,k,seenAt:t}],fusion,sight,ball:[.23,1.13+Math.abs(t-300)*.003,3.48,.9]})
  }
  return rows
}

test('a registered kick can resolve noisy radius while preserving the camera bearing and history',()=>{
  const frames=kick(),before=structuredClone(frames)
  frames[7].ballEstimated=true
  frames[7].ball[1]=1.01
  const out=reviewFrames(frames,[event])
  const b=out[6].ball
  assert.ok(out[6].depthAdjusted)
  assert.ok(Math.abs(b[2]-2.54)<.15)
  assert.ok(Math.abs(b[0]/b[2]-.23/3.48)<.001)
  assert.equal(b[3],.9)
  for(let i=1;i<out.length;i++) {
    assert.ok(Math.abs(out[i].ball[2]-out[i-1].ball[2])<.28)
  }
  assert.deepEqual(frames[6],before[6])
  assert.ok(out[7].ballEstimated)
  assert.ok(out[7].ball[1]>out[6].ball[1])
})

test('a nearby bystander, stale limb or conflicting angle cannot attract a kick',()=>{
  for (const reason of ['id','other angle','faded','ambiguous','unsupported','prediction']) {
    const frames=kick()
    let e=event
    for (const f of frames) {
      if (reason==='id') f.players[0].id=8
      if (reason==='other angle') f.sight=[-4,1,3]
      if (reason==='faded') f.players[0].faded=true
      if (reason==='prediction') f.ballEstimated=true
      if (reason==='unsupported') f.players[0].k[31][0]=1.4
      if (reason==='ambiguous') {
        f.players.push({...f.players[0],id:5})
        e={...event,player:undefined}
      }
    }
    assert.ok(!reviewFrames(frames,[e]).some(f=>f.depthAdjusted),reason)
  }
})

test('a camera cut ends the correction and cannot be crossed by an inferred flight',()=>{
  const frames=kick()
  frames[7].cut=true
  frames[7].ball=null
  const out=reviewFrames(frames,[event])
  assert.equal(out[7].ball,null)
  assert.ok(!out.slice(7).some(f=>f.depthAdjusted))
})

test('a single conflicting fix cannot poison the next prediction or jump across a blank frame',()=>{
  const flight=new SharedFlight()
  const fit={tx:0,tz:0,scale:1,cos:1,sin:0,quality:1}
  const sample=(time,x)=>flight.sample([{time,primary:true,fit,ball:[x,1.1,3,.9]}],time)
  sample(0,0)
  sample(100,.65)
  const forecast=flight.sample([],260)
  assert.ok(forecast.ballEstimated)
  assert.equal(flight.sample([],290).ball,null)
  assert.equal(sample(400,-2.8).ball,null)
  assert.equal(flight.time,100)
  assert.equal(sample(400,-2.8).ball,null)
  const recovered=sample(460,-2.6)
  assert.ok(recovered.ballEstimated)
  assert.ok(Math.abs(recovered.ball[0]-forecast.ball[0])<=2.21)
  assert.equal(flight.time,460)
})

test('a late phone capture replaces a newer projection in a combined reconstruction',()=>{
  const frames=kick().slice(0,3)
  frames[1].ballEstimated=true
  frames[2].ballTime=40
  assert.equal(replaySample(frames,2,100).ball[1],frames[2].ball[1])
})

test('a later measurement cannot accelerate two forecasts during reacquisition',()=>{
  const frames=[5.05,4.5,3.8,3.7,3.65].map((z,i)=>({
    t:[0,50,150,210,265][i],players:[],ball:[0,.082,z,i<2 ? 0 : .95],ballEstimated:i<2
  }))
  const out=reviewFrames(frames,[])
  assert.ok(out[0].ball[2]-out[1].ball[2]<=.551)
  assert.ok(out[1].ballEstimated)
})

test('live presentation samples ball and feet on one clock through worker lag and a stall',()=>{
  const motion=new LiveMotion(),frames=[]
  let previous=-Infinity
  for (let t=0;t<1000;t+=50) {
    const seenAt=t-100,k=[]
    k[27]=[seenAt/1000,.4,3]
    const f={t,ball:[t/1000,.5,3,.8],players:[{id:2,k,seenAt}]}
    frames.push(f)
    const w=motion.window(frames,[],t+70)
    assert.ok(w.t>=previous && w.t<=t)
    previous=w.t
    if (t>300) {
      const index=w.frames.findLastIndex(p=>p.t<=w.t)
      const shown=replaySample(w.frames,index,w.t)
      assert.ok(Math.abs(shown.ball[0]-shown.players[0].k[27][0])<.005)
    }
  }
  assert.equal(motion.window(frames,[],2000).t,950)
  const resumed=motion.window([...frames,{t:2300,players:[],ball:null}],[],2400)
  assert.equal(resumed.t,2300)
  assert.equal(resumed.frames.length,1)
})
