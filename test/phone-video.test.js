import test from 'node:test'
import assert from 'node:assert/strict'
import { CalibrationFeed, PhoneVideo } from '../public/phone-video.js'

const expensive = {lastFrameMs:40,readbackMs:35}
const quick = {lastFrameMs:8,readbackMs:6}

function camera(width=1280,height=720) {
  const load = new PhoneVideo()
  const requests = []
  const track = {
    readyState:'live',
    getSettings:() => ({width,height,frameRate:30}),
    getConstraints:() => ({facingMode:{ideal:'environment'},deviceId:{exact:'rear'}}),
    async applyConstraints(target) { requests.push(target) }
  }
  function feed(tracker,count=24) {
    for (let i=0;i<count;i++) load.observe(track,tracker)
  }
  return {load,track,requests,feed}
}

test('a slow tablet requests fewer source pixels once and preserves camera, aspect and pose detail', () => {
  for (const [w,h] of [[1280,720],[720,1280],[1280,960],[1920,1080]]) {
    const {load,requests,feed} = camera(w,h)
    feed(expensive,23)
    assert.equal(requests.length,0)
    feed(expensive,1)
    const [target] = requests
    assert.equal(target.deviceId.exact,'rear')
    assert.equal(target.facingMode.ideal,'environment')
    assert.equal(target.aspectRatio.ideal,w/h)
    assert.equal(target.width.ideal/target.height.ideal,w/h)
    assert.equal(Math.max(target.width.min,target.height.min),800)
    assert.equal(target.frameRate.ideal,30)
    assert.ok(target.width.ideal*target.height.ideal < w*h*.5)
    feed(quick,96)
    assert.equal(load.reuseDetector,false)
    feed(expensive,72)
    assert.equal(requests.length,1)
    assert.equal(load.reuseDetector,true)
    feed(quick,72)
    assert.equal(load.reuseDetector,true,'no repeated pose resets')
  }
})

test('brief contention, a cold first frame or a moving ball cannot trigger a resize', () => {
  const {load,requests,feed} = camera()
  feed({lastFrameMs:1900,readbackMs:1850},1)
  feed(quick,23)
  feed(expensive,15)
  feed(quick,9)
  feed({...expensive,last:{stationary:false}})
  assert.equal(requests.length,0)
  assert.equal(load.reuseDetector,false)
  feed({...expensive,last:{stationary:true}})
  assert.equal(requests.length,1)
})

test('unsupported constraints and small or compute-bound cameras just reuse detector pixels', async () => {
  for (const scenario of ['no API','rejection','throw','small','compute']) {
    const {load,track,requests,feed} = scenario === 'small' ? camera(800,450) : camera()
    if (scenario === 'no API') delete track.applyConstraints
    if (scenario === 'throw') track.getSettings = () => { throw Error('driver') }
    if (scenario === 'rejection') track.applyConstraints = async () => { throw Error('unsupported') }
    feed(scenario === 'compute' ? {...expensive,readbackMs:5} : expensive)
    await Promise.resolve()
    assert.equal(load.reuseDetector,true)
    assert.equal(requests.length,0)
  }
})

test('capture mode stays fixed after calibration, even on a slow device', () => {
  const {load,requests,feed} = camera()
  load.fixedSource = true
  feed(expensive,60)
  assert.equal(requests.length,0)
  assert.equal(load.reuseDetector,true)
})

function shots(t) {
  const packets=[],draws=[],notices=[]
  const settings = {deviceId:'never-send-this',facingMode:'environment',zoom:1,focusMode:'continuous'}
  const track = {readyState:'live',getSettings:()=>settings}
  const video = {videoWidth:1280,videoHeight:720,readyState:4}
  const ctx = {}
  for (const key of ['translate','rotate','drawImage','scale']) ctx[key]=(...args)=>draws.push([key,...args])
  const canvas = {
    getContext:()=>ctx,
    toBlob(fn) { fn({type:'image/jpeg',size:1024}) }
  }
  const feed = new CalibrationFeed({video,track,live:()=>true,send:p=>packets.push(p),announce:m=>notices.push(m)})
  globalThis.document = {createElement:()=>canvas,hidden:false}
  globalThis.FileReader = class {
    readAsDataURL() {
      this.result='data:image/jpeg;base64,/9j/AA=='
      this.onload()
    }
  }
  t.after(()=>{ delete globalThis.document; delete globalThis.FileReader })
  return {feed,packets,draws,settings,notices,video,track,canvas}
}

test('calibration takes one upright still from the same track, shares no raw device ID', async t=>{
  const {feed,packets,draws,video,notices} = shots(t)
  const lens = await feed.refresh(1)
  assert.match(lens,/^[a-f0-9]{24}$/)
  assert.deepEqual(packets,[{type:'profile',width:720,height:1280,lens}])
  await feed.capture(17,1)
  await feed.capture(17,1)
  await feed.capture('18',1)
  assert.equal(packets.length,2)
  assert.deepEqual(packets[1],{type:'calibration',request:17,width:720,height:1280,lens,jpeg:'/9j/AA=='})
  assert.deepEqual(draws,[['translate',360,640],['scale',1,1],['rotate',Math.PI/2],['drawImage',video,-640,-360]])
  assert.equal(notices.length,2)
})

test('camera profiles change with rotation, zoom, source mode and sensor', async t=>{
  const {feed,settings,packets,video} = shots(t)
  await feed.refresh(0)
  await feed.refresh(0)
  await feed.refresh(2)
  settings.zoom=1.5
  await feed.refresh(2)
  settings.deviceId='new lens'
  await feed.refresh(2)
  Object.assign(video,{videoWidth:3840,videoHeight:2160})
  await feed.capture(1,2)
  assert.equal(packets.length,6)
  assert.equal(new Set(packets.map(p=>p.lens)).size,5)
  assert.deepEqual([packets[4].width,packets[4].height],[3840,2160])
  assert.deepEqual([packets[5].width,packets[5].height],[1920,1080])
  assert.equal(packets[4].lens,packets[5].lens)
})

test('hidden, stale, muted and superseded camera shots are never sent', async t=>{
  const {feed,canvas,track,draws,packets} = shots(t)
  document.hidden=true
  await feed.capture(1,0)
  document.hidden=false
  track.muted=true
  await feed.capture(2,0)
  track.muted=false
  feed.live=()=>false
  await feed.capture(3,0)
  feed.live=()=>true
  assert.equal(draws.length,0)
  let encoded
  canvas.toBlob=fn=>{encoded=fn}
  const pending=feed.capture(4,0)
  await feed.capture(5,0)
  await feed.refresh(2)
  encoded({type:'image/jpeg',size:1024})
  await pending
  assert.equal(packets.filter(p=>p.error).length,5)
  assert.ok(packets.every(p=>!p.jpeg))
})

test('oversize images retry at reduced quality and encoding stalls time out',async t=>{
  const {feed,canvas,packets}=shots(t)
  const qualities=[]
  canvas.toBlob=(fn,type,quality)=>{
    qualities.push(quality)
    fn({type,size:2*1024*1024})
  }
  await feed.capture(1,0)
  assert.deepEqual(qualities,[.92,.74])
  assert.ok(packets.at(-1).error)
  t.mock.timers.enable({apis:['setTimeout']})
  t.mock.method(performance,'now',()=>100000)
  canvas.toBlob=()=>{}
  const pending=feed.capture(2,0)
  t.mock.timers.tick(2501)
  await pending
  assert.ok(packets.at(-1).error)
  assert.equal(packets.at(-1).request,2)
  assert.ok(packets.every(p=>!p.jpeg))
})
