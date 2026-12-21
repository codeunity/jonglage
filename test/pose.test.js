import test from 'node:test'
import assert from 'node:assert/strict'
import { PoseTracker, portraitBand } from '../public/pose.js'

// Complete detector jobs explicitly, including the case in which a newer
// capture overtakes an older one. No camera, browser or model is required.
function fixture(t, parallel=true, phone=false) {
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
  if (phone) install('WebGL2RenderingContext',class {})
  install('Worker',class {
    constructor(url,options) { this.name=options?.name; workers.push(this) }
    postMessage({generation,time,frame}) {
      assert.equal(this.job,undefined,'never queue behind an unfinished capture')
      this.job={generation,time}
      this.frame=frame
    }
    ready(delegate='CPU') { this.onmessage({data:{ready:true,delegate}}) }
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
      if (typeof person === 'function') person(points)
      const landmarks=Array.isArray(person)
        ? person.map(x=>points.map(p=>({...p,x})))
        : person ? [points] : []
      this.onmessage({data:{...this.job,landmarks}})
      this.job=undefined
    }
    terminate() { this.stopped=true }
  })
  const pose=new PoseTracker({parallel,phone,onResult:r=>results.push(r)})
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

test('a portrait phone can acquire its first player after late and empty full scans',t=>{
  let now=0
  t.mock.method(performance,'now',()=>now)
  const {pose,workers,results}=fixture(t,false)
  const heights=[]
  const read=pose.ctx.getImageData.bind(pose.ctx)
  pose.ctx.getImageData=(x,y,w,h)=>{
    if (w===360) heights.push([y,h])
    return read(x,y,w,h)
  }
  const scan=(delay,person)=>{
    assert.equal(pose.update({width:720,height:1280,color:100},now),true)
    now+=delay
    workers[0].finish(person)
    now+=100
  }
  scan(510,true)
  scan(60,false)
  scan(60,false)
  scan(60,'distant')
  assert.deepEqual(heights,[[0,640],[130,400],[0,640],[130,400]])
  assert.deepEqual(results.map(f=>f.players.length),[0,0,1])
  assert.equal(results.at(-1).players[0].landmarks[11].y,.4781)
  assert.equal(results.at(-1).players[0].landmarks[27].visibility,0)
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

test('a player crossing does not force a new ID when both existing IDs still fit',t=>{
  const {workers,results,send}=fixture(t,false)
  send(0)
  workers[0].finish([.3,.55])
  send(100)
  // Both IDs can reach .41, but only the first can reach .17.
  workers[0].finish([.41,.17])
  assert.deepEqual(results.map(f=>f.players.map(p=>p.id)),[[1,2],[2,1]])
})

test('the phone pose budget includes camera age and skips expired work before pixel readback',t=>{
  let now=1000
  t.mock.method(performance,'now',()=>now)
  const {pose,workers,results}=fixture(t,false)
  const source={width:640,height:360,color:120}
  pose.update(source,540,460)
  assert.equal(pose.busy,false)
  pose.update(source,850,150)
  now+=310
  workers[0].finish(true)
  assert.equal(results.length,0)
  assert.equal(pose.lateResults,1)
  pose.update(source,1295,15)
  now+=320
  workers[0].finish(true)
  assert.equal(results[0].time,1295)
  assert.equal(pose.ms,320,'inference diagnostics must exclude capture and ball-tracker time')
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

test('reject a sideways fragment at either edge without hiding real crops, lunges or kicks',t=>{
  const {pose,workers,results}=fixture(t,false)
  function scan(adjust) {
    pose.update({width:1280,height:720,color:100},results.length*100)
    workers[0].finish(points=>{
      for (const [i,x,y,visibility=1] of [
        [0,.908,.591],[11,.926,.580],[12,.918,.619],[23,.957,.600],[24,.955,.624],
        [25,.981,.604,.29],[26,.982,.629,.13]
      ]) points[i]={x,y,visibility}
      for (let i=27;i<33;i++) points[i]={x:1.04,y:.62,visibility:0}
      adjust(points)
    })
    return results.at(-1).players.length
  }
  assert.equal(scan(()=>{}),0)
  assert.equal(scan(points=>points.forEach(p=>{p.x=1-p.x})),0)
  assert.equal(scan(points=>{points[26].visibility=.8}),1,'lunge with a visible knee')
  assert.equal(scan(points=>{points[27]={x:.85,y:.48,visibility:.8}}),1,'raised ankle')
  assert.equal(scan(points=>{points[25].y=.75}),1,'bent leg pointing down')
  assert.equal(scan(points=>{points[11].y=points[12].y=.48}),1,'seated with cropped legs')
  assert.equal(scan(points=>{for(let i=27;i<33;i++) points[i].x=.985}),1,'feet obscured in the frame')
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

test('a stalled fallback fetch is superseded and a late model cannot replace the new worker',async t=>{
  let now=0,resolve,closed=false
  t.mock.method(performance,'now',()=>now)
  const {pose,workers,send,results}=fixture(t,false)
  const old=pose.fallback(new Promise(done=>{resolve=done}))
  assert.ok(workers[0].stopped)
  now=21000
  send(now)
  assert.equal(workers.length,2)
  workers[1].ready()
  resolve({close(){closed=true}})
  await old
  assert.equal(closed,true)
  send(now)
  workers[1].finish(true)
  assert.equal(results[0].time,now)
  assert.equal(pose.state,'ready')
})

test('an expired result cannot renew the watchdog retry allowance',t=>{
  let now=0
  t.mock.method(performance,'now',()=>now)
  const {pose,workers,send,results}=fixture(t,false)
  send(now)
  now=4200
  send(now)
  workers[1].ready()
  send(now)
  now+=510
  workers[1].finish(true)
  send(now)
  now+=4200
  send(now)
  assert.equal(pose.state,'error')
  assert.equal(workers.length,2)
  assert.deepEqual(results,[])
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

const healthy = {fps:30,frameMs:6}
const congested = {fps:20,frameMs:24}

function probe(t) {
  let now=0
  t.mock.method(performance,'now',()=>now)
  const {pose,workers,results,send}=fixture(t,false,true)
  t.after(()=>pose.stop())
  const [cpu]=workers
  send(now)
  now+=190
  cpu.finish(true)
  pose.observeCamera(healthy)
  const gpu=workers[1]
  assert.equal(gpu.name,'jonglage-pose-gpu')
  const compare=(duration=42,person=true)=>{
    now+=100
    send(now)
    assert.ok(cpu.job)
    assert.equal(gpu.frame,cpu.frame)
    if (duration<190) {
      now+=duration
      gpu.finish(person)
      now+=190-duration
      cpu.finish(true)
    } else {
      now+=190
      cpu.finish(true)
      now+=duration-190
      gpu.finish(person)
    }
  }
  return {pose,cpu,gpu,results,workers,compare,send:()=>send(now+=300)}
}

for (const failed of ['context','ball rate','stall']) {
  test('a compatible faster GPU publishes only after six paired frames, CPU recovers from '+failed,t=>{
    const {pose,cpu,gpu,results,workers,compare,send}=probe(t)
    gpu.ready('GPU')
    for (let i=0;i<6;i++) compare()
    assert.equal(results.length,7,'one authoritative pose per exposure even during the probe')
    assert.equal(cpu.stopped,undefined)
    send()
    assert.equal(cpu.stopped,true)
    assert.equal(pose.delegate,'GPU')
    gpu.finish(true)
    assert.equal(results.length,8)
    assert.ok(results.every(p=>p.players[0].id===1))
    if (failed==='context') gpu.onerror()
    else if (failed==='stall') {
      send()
      for (let i=0;i<15;i++) send()
    } else {
      for (let i=0;i<3;i++) pose.observeCamera(congested)
    }
    assert.ok(gpu.stopped)
    assert.equal(pose.delegate,'CPU')
    assert.equal(workers.length,3)
    workers[2].ready()
    send()
    workers[2].finish(true)
    pose.observeCamera(healthy)
    assert.equal(results.length,9)
    assert.equal(workers.length,3,'no repeated GPU model loads')
  })
}

for (const failure of ['init','miss','different person','slow','disabled','timeout','rotation']) {
  test('CPU remains authoritative after a GPU trial fails by '+failure,t=>{
    t.mock.timers.enable({apis:['setTimeout']})
    const {pose,cpu,gpu,compare,workers,send}=probe(t)
    if (failure==='init') gpu.onerror()
    else if (failure==='disabled') gpu.ready('CPU')
    else if (failure==='timeout') t.mock.timers.tick(13000)
    else if (failure==='rotation') pose.reset()
    else {
      gpu.ready('GPU')
      compare()
      if (failure==='slow') for (let i=0;i<5;i++) compare(260)
      else compare(22,failure==='miss' ? false : [.33])
    }
    assert.equal(gpu.stopped,true)
    send()
    cpu.finish(true)
    assert.equal(pose.delegate,'CPU')
    assert.equal(cpu.stopped,undefined)
    assert.equal(pose.state,'ready')
    pose.observeCamera(healthy)
    assert.equal(workers.length,2)
  })
}

test('phone player cadence protects ball tracking after sustained overload and recovers',t=>{
  const {pose,workers,results,send}=fixture(t,false,true)
  const run=start=>{
    const before = results.length
    for (let i=0;i<30;i++) {
      send(start+i*1000/30)
      if (pose.busy) workers[0].finish(true)
    }
    return results.length-before
  }
  pose.observeCamera(congested)
  assert.ok(run(0)>=15)
  pose.observeCamera(congested)
  assert.ok(run(1000)<=11)
  pose.observeCamera(healthy)
  pose.observeCamera(healthy)
  assert.ok(run(2000)<=11)
  pose.observeCamera(healthy)
  assert.ok(run(3000)>=14)
  assert.equal(workers.length,1,'avoid GPU startup on an already fast CPU')
})

test('a permanently late phone tests GPU after its one-time pose resize',t=>{
  let now=0
  t.mock.method(performance,'now',()=>now)
  const {pose,workers,results,send}=fixture(t,false,true)
  t.after(()=>pose.stop())
  for (let i=0;i<5;i++) {
    send(now)
    now+=480
    workers[0].finish(true)
    pose.observeCamera(healthy)
    if (i<4) assert.equal(workers.length,1)
  }
  assert.equal(results.length,0)
  assert.equal(pose.width,416)
  assert.equal(workers[1].name,'jonglage-pose-gpu')
})
