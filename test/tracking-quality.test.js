import test from 'node:test'
import assert from 'node:assert/strict'
import { trackingQuality } from '../public/lab.js'
import { LiveMotion, reviewFrames, replaySample } from '../public/playback.js'
import { frameIndex } from '../public/space.js'
import { touchMetrics, motionMetrics, holdout, roundScores } from '../tools/metrics.mjs'

const flight=t=>[t*.001,1.8-4.905e-6*(t-260)**2,2+t*.002,.95]
const frame=t=>({t,ball:flight(t),players:[],fusion:{primary:'Laptop'},sight:[0,1,0]})

test('round scores remove late bounces, preserve resets and flag partial rallies',()=>{
  const calls=[['count',1100],['count',1360],['floor',1500],['toss',2000],['count',2100],
    ['reset',2200],['toss',3000],['count',3200]].map(([kind,time])=>({kind,time}))
  assert.deepEqual(roundScores(calls,{phase:'live',score:4,at:1000}),[
    {start:null,end:.5,reason:'floor',score:5},
    {start:1,end:1.2,reason:'reset',score:1},
    {start:2,end:null,reason:null,score:1}
  ])
})

test('one-to-one point scoring prefers the closest time and reports both misses and extras',()=>{
  const windows=[{start:1,end:3,points:[1.2,1.7,2.1]},{start:4,end:5,points:[]}]
  const m=touchMetrics([0,1050,1210,1560,3100,4150],{windows})
  assert.equal(m.matches,2)
  assert.deepEqual(m.extra,[1.05,4.15])
  assert.deepEqual(m.missed,[2.1])
  assert.equal(m.timingMedianMs,10)
  assert.throws(()=>touchMetrics([],{windows:[...windows,...windows]}))
})

test('a late fix after a forecast gets enough time on screen to cover its distance',()=>{
  const frames=[frame(0),frame(100),frame(200)]
  frames[1].ballEstimated=true
  frames[2].ballTime=102
  frames[2].ball[2]=3.1
  const p=t=>replaySample(frames,frameIndex(frames,t),t).ball[2]
  assert.ok(p(125)<2.55)
  assert.equal(p(200),3.1)
})

test('an intermittent second camera can validate an arc beyond an intermediate prediction',()=>{
  const frames=[0,60,125,200,240,300].map(frame)
  frames[2].ball=null
  frames[4].ballEstimated=true
  const out=reviewFrames(frames,[])
  assert.equal(out[2].ballEstimated,true)
  assert.equal(out[2].ball[3],0)
  assert.ok(Math.abs(out[2].ball[1]-flight(125)[1])<.01)
  assert.equal(frames[2].ball,null)
  for (const kind of ['hand','retrieved','lost','count','repeat','floor','ceiling','unknown'])
    assert.equal(reviewFrames(frames,[{time:125,kind}])[2].ball,null)
  frames[3].cut=true
  assert.equal(reviewFrames(frames,[])[2].ball,null)
})

test('noisy depth approaches the known flight and does not change optical evidence',()=>{
  const frames=Array.from({length:15},(_,i)=>frame(i*40))
  frames.forEach((f,i)=>{f.ball[2]+=(i%2 ? -.065 : .065)+(i===6 ? .18 : 0)})
  const copy=structuredClone(frames)
  const error=rows=>rows.reduce((s,f)=>s+Math.abs(f.ball[2]-flight(f.t)[2]),0)
  const out=reviewFrames(frames,[])
  assert.ok(error(out)<error(frames)*.55)
  assert.deepEqual(frames,copy)
  assert.ok(out.every((f,i)=>f.ball[3]===frames[i].ball[3]))
})

test('a measured sideways turn near a player survives before the referee reports the hit',()=>{
  const frames=[0,60,120,180,240,300,360].map(frame)
  for (const f of frames) {
    f.ball[0]=-.003*Math.abs(180-f.t)
    const k=[]
    k[0]=[0,1.72,2.38]
    f.players=[{id:1,k}]
  }
  frames[2].ballEstimated=true
  assert.equal(reviewFrames(frames,[])[3].ball[0],frames[3].ball[0])
})

test('live presentation preserves a steady pass, camera changes and missing frames',()=>{
  const motion=new LiveMotion()
  for (let t=0;t<500;t+=16) {
    const f=frame(t)
    const shown=motion.present([f],0,t)
    assert.ok(Math.abs(shown.ball[0]-f.ball[0])<.001)
    assert.equal(shown.ball[3],f.ball[3])
  }
  const f=frame(500)
  f.fusion.primary='Phone 2'
  assert.equal(motion.present([f],0,500).ball,f.ball)
  assert.equal(motion.present([{...f,t:530,ball:null}],0,530).ball,null)
  const resumed=frame(550)
  assert.equal(motion.present([resumed],0,550).ball,resumed.ball)
})

test('held-out points cannot leak via forecasts, and missing frames never count as a stationary ball',()=>{
  const frames=[0,50,100,150,200].map(frame)
  frames[2].ballEstimated=true
  const m=holdout(frames,[],masked=>{
    assert.equal(masked[1].ball,null)
    assert.equal(masked[2].ball,null)
    return masked
  })
  assert.equal(m.recovered,0)
  assert.equal(m.medianErrorCm,null)
  assert.equal(m.tested,1)
  frames[3].ball=null
  const stats=motionMetrics(frames)
  assert.equal(stats.visiblePct,80)
  assert.equal(stats.stillPct,0)
  frames[0].players=[{faded:true},{id:2}]
  const events=[{kind:'count',time:-1},{kind:'count',time:55},{kind:'unknown',time:80},
    {kind:'repeat',time:120},{kind:'count',time:220}]
  assert.deepEqual(trackingQuality(frames,events),{measured:3,estimated:1,missing:1,
    players:.2,points:1,unclear:1,repeats:1})
})
