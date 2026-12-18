import test from 'node:test'
import assert from 'node:assert/strict'
import { PoseTracker, portraitBand } from '../public/pose.js'

// Complete detector jobs explicitly, including the case in which a newer
// capture overtakes an older one. No camera, browser or model is required.
function fixture(t, parallel=true) {
  const workers=[], results=[]
  const install=(key,value)=>{
    const previous=Object.getOwnPropertyDescriptor(globalThis,key)
    Object.defineProperty(globalThis,key,{configurable:true,value})
    t.after(()=>{
      if (previous) Object.defineProperty(globalThis,key,previous)
      else delete globalThis[key]
    })
  }
  install('navigator',{hardwareConcurrency:16,deviceMemory:8})
  install('document',{createElement:()=>({
    getContext:()=>({
      canvas:{},
      drawImage(source) { this.color=source.color },
      getImageData() { return {data:new Uint8Array(4*17*17).fill(this.color)} }
    })
  })})
  install('OffscreenCanvas',class {})
  install('Worker',class {
    constructor() { workers.push(this) }
    postMessage({generation,time,frame}) {
      assert.equal(this.job,undefined,'never queue behind an unfinished capture')
      this.job={generation,time}
      this.frame=frame
    }
    ready() { this.onmessage({data:{ready:true}}) }
    finish(person=false) {
      const points=Array.from({length:33},(_,i)=>({x:.5,y:i>=23 ? .6 : .3,visibility:1}))
      if (person==='distant') {
        for (const [i,p] of points.entries()) p.y=i>=23 ? .56 : .44
        points[27].y=1.02
      }
      if (person==='inverted') for (const p of points) p.y=1-p.y
      if (person==='bent') {
        for (const j of [11,12]) points[j]={x:.3,y:.62,visibility:1}
        points[27].y=.25
      }
      this.onmessage({data:{...this.job,landmarks:person ? [points] : []}})
      this.job=undefined
    }
    terminate() { this.stopped=true }
  })
  const pose=new PoseTracker({parallel,onResult:r=>results.push(r)})
  pose.start()
  for (const w of workers) w.ready()
  const send=(time,color=100)=>pose.update({width:640,height:360,color},time)
  return {pose,workers,results,send}
}

test('busy desktop tiles overlap independently and never emit out-of-order poses',t=>{
  const {pose,workers:w,results,send}=fixture(t)
  send(0)
  pose.ms=90
  send(60)
  assert.equal(w.length,4)
  w[2].ready()
  w[3].ready()
  send(100,111)
  send(200)
  w[0].finish(true)
  w[1].finish()
  assert.deepEqual(results[0].players[0].shirt,[100,100,100])
  assert.deepEqual(results[0].players[0].appearance.shirt,[100,100,100])
  send(250)
  w[1].finish()
  w[0].finish(true)
  w[2].finish(true)
  w[3].finish()
  assert.deepEqual(results.map(f=>f.time),[0,250])
  assert.equal(pose.busy,false)
  pose.stop()
  assert.ok(w.every(worker=>worker.stopped))
})

test('portrait cameras reproject the crop, discard inferred off-crop feet and periodically scan wide',t=>{
  const {pose,workers,results}=fixture(t,false)
  const heights=[]
  const ctx=pose.ctx,original=ctx.getImageData
  ctx.getImageData=function(x,y,w,h) {
    if (w===360) heights.push([y,h])
    return original.call(this,x,y,w,h)
  }
  for (const time of [0,100,900]) {
    pose.update({width:360,height:640,color:100},time)
    workers[0].finish('distant')
  }
  assert.deepEqual(heights,[[0,640],[130,400],[0,640]])
  const p=results[1].players[0]
  assert.equal(p.landmarks[11].y,.4781)
  assert.equal(p.landmarks[27].visibility,0)
  assert.equal(p.id,results[0].players[0].id)
  assert.equal(workers.length,1)
})

test('a direct phone frame retains its upright dimensions and original pose time',t=>{
  const {pose,workers,results}=fixture(t,false)
  pose.update({displayWidth:720,displayHeight:1280,codedWidth:1280,codedHeight:720,color:123},413.75)
  assert.deepEqual([pose.ctx.canvas.width,pose.ctx.canvas.height],[360,640])
  workers[0].finish(true)
  assert.equal(results[0].time,413.75)
  assert.deepEqual(results[0].players[0].shirt,[123,123,123])
})

test('portrait crops protect recent heads and shoes, then release stale bounds',()=>{
  const tracks=[{top:12,bottom:275,time:300},{top:345,bottom:630,time:100}]
  assert.deepEqual(portraitBand(360,640,tracks,500),{top:0,height:640})
  assert.deepEqual(portraitBand(360,640,tracks,700),{top:0,height:530})
  assert.deepEqual(portraitBand(360,640,tracks,900),{top:130,height:400})
})

test('upside-down ghosts are rejected while a leaning player with a raised foot survives',t=>{
  const {workers,results,send}=fixture(t,false)
  send(0)
  workers[0].finish('inverted')
  send(100)
  workers[0].finish('bent')
  assert.deepEqual(results.map(f=>f.players.length),[0,1])
})

test('old captures cannot cross rotation or disable the primary detector',t=>{
  const {pose,workers:w,results,send}=fixture(t)
  send(0)
  pose.ms=90
  send(60)
  w[2].onerror()
  assert.equal(pose.state,'ready')
  assert.ok(w[2].stopped && w[3].stopped)
  pose.update({width:360,height:640},70)
  w[0].finish(true)
  w[1].finish()
  assert.equal(results.length,0)
  pose.update({width:360,height:640},140)
  w[0].finish(true)
  assert.deepEqual(results.map(f=>f.time),[140])
})

test('a fast phone worker sustains 15 Hz poses from 30 Hz without adding a worker',t=>{
  const {pose,workers:w,results,send}=fixture(t,false)
  for (let i=0;i<30;i++) {
    send(i*1000/30)
    if (pose.busy) w[0].finish()
  }
  assert.ok(results.length>=15 && results.length<=16)
  send(1100)
  pose.ms=100
  send(1200)
  send(1300)
  assert.equal(w.length,1)
  w[0].finish()
  assert.equal(results.at(-1).time,1100)
})

test('a silent phone worker is replaced once and late messages cannot release its replacement',t=>{
  let now=0
  t.mock.method(performance,'now',()=>now)
  const {pose,workers,results,send}=fixture(t,false)
  send(870000)
  now=500
  send(880000)
  assert.equal(workers.length,1,'relay clock changes cannot trigger a restart')
  now=4100
  send(880100)
  assert.ok(workers[0].stopped)
  assert.equal(pose.state,'loading')
  workers[1].ready()
  send(880200)
  workers[0].finish(true)
  assert.equal(pose.busy,true)
  assert.deepEqual(results,[])
  workers[1].finish(true)
  assert.deepEqual(results.map(r=>r.time),[880200])
  assert.equal(pose.state,'ready')
})

test('a stalled phone model load has a bounded retry and a manual restart remains possible',t=>{
  let now=0
  t.mock.method(performance,'now',()=>now)
  const {pose,workers,send}=fixture(t,false)
  pose.stop()
  send(0)
  now=15000
  send(now)
  assert.equal(workers.length,2)
  now=21000
  send(now)
  assert.ok(workers[1].stopped)
  now=42000
  send(now)
  assert.equal(pose.state,'error')
  assert.ok(workers[2].stopped)
  now=70000
  send(now)
  assert.equal(workers.length,3)
  pose.stop()
  send(now)
  workers[3].ready()
  assert.equal(pose.state,'ready')
})

test('only consecutive slow phone scans reduce load and stale poses never reach the game',t=>{
  let now=0
  t.mock.method(performance,'now',()=>now)
  const {pose,workers,results}=fixture(t,false)
  const scan=duration=>{
    pose.update({width:720,height:1280,color:100},now)
    now+=duration
    workers[0].finish(true)
    now+=100
  }
  scan(500)
  scan(60)
  scan(500)
  scan(500)
  assert.equal(pose.reducedLoad,false)
  scan(500)
  assert.equal(pose.reducedLoad,true)
  assert.equal(results.length,1)
  scan(180)
  assert.equal(pose.ctx.canvas.height,416)
  assert.equal(pose.ctx.canvas.width,234)
  assert.equal(results.length,2)
  assert.equal(results[1].players[0].landmarks[11].y,.3)
  assert.equal(workers.length,1)
  pose.stop()
  assert.equal(pose.reducedLoad,false)
})
