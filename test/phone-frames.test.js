import test from 'node:test'
import assert from 'node:assert/strict'
import { cameraFrames, PhoneWorkload } from '../public/phone-frames.js'

test('slow detector or poses temporarily reduce optional work, keeping recording detail', () => {
  for (const [frameMs, pose] of [[28, {ms:140}], [11, {ms:248}], [10, {lateResults:1}]]) {
    const work = new PhoneWorkload()
    assert.deepEqual(work.preview(10,false,false),{lite:false,fps:8})
    work.observe(100,frameMs,pose)
    assert.deepEqual(work.preview(100,false,false),{lite:true,fps:5})
    assert.deepEqual(work.preview(100,true,false),{lite:false,fps:8})
    work.observe(140,12,{ms:110})
    assert.deepEqual(work.preview(2500,false,false),{lite:true,fps:5})
    assert.deepEqual(work.preview(3200,false,false),{lite:false,fps:8})
    assert.deepEqual(work.preview(3200,true,false),{lite:false,fps:14})
    assert.deepEqual(work.preview(3200,true,true),{lite:true,fps:5})
  }
})

test('spread advisory checks across frames while allowing repeated obstruction evidence', () => {
  const work = new PhoneWorkload()
  work.observe(0,20,{})
  assert.ok(work.checkDue(0,false))
  assert.equal(work.checkDue(600,false), false)
  assert.equal(work.checkDue(1200,true), false)
  assert.ok(work.checkDue(1233,false))
  assert.ok(work.checkDue(2600,true))
  assert.ok(work.checkDue(3200,false))
})

test('only a busy phone defers a coincident preview and never starves the preview stream', () => {
  const work = new PhoneWorkload()
  assert.equal(work.previewDue(101,100,true),true)
  work.observe(110,9,{ms:240})
  assert.equal(work.previewDue(199,200,false),false)
  assert.equal(work.previewDue(200,200,true),false)
  assert.equal(work.previewDue(233,200,false),true)
  assert.equal(work.previewDue(450,400,true),true)
  assert.equal(work.previewDue(3200,3200,true),true)
})

function fixture(t,{processor=true,videoCallback=true}={}) {
  const restore = []
  function install(key,value) {
    const old = Object.getOwnPropertyDescriptor(globalThis,key)
    Object.defineProperty(globalThis,key,{configurable:true,value})
    restore.push(() => old ? Object.defineProperty(globalThis,key,old) : delete globalThis[key])
  }
  let now, callback, resolveRead, options
  const jobs = [], closed = []
  const track = {}
  const reader = {
    read:() => new Promise(resolve => { resolveRead = resolve }),
    async cancel() { this.cancelled = true }
  }
  t.mock.method(performance,'now',() => now)
  install('MediaStreamTrackProcessor',processor ? class {
    constructor(init) {
      options = init
      this.readable = {getReader:() => reader}
    }
  } : undefined)
  install('VideoFrame',class {
    constructor(video) { this.pixels = video.pixels; this.timestamp = video.timestamp }
    close() { closed.push(this.pixels) }
  })
  install('document',{createElement:() => ({
    getContext:() => ({
      drawImage(frame) { this.pixels = frame.pixels },
      getImageData() { return {data:Uint8Array.of(this.pixels)} }
    })
  })})
  const schedule = fn => { callback = fn; return 42 }
  const cancel = id => { assert.equal(id,42); callback = null }
  const video = {readyState:2,currentTime:0,videoWidth:1280,videoHeight:720}
  if (videoCallback) {
    video.requestVideoFrameCallback = schedule
    video.cancelVideoFrameCallback = cancel
  } else {
    install('requestAnimationFrame',schedule)
    install('cancelAnimationFrame',cancel)
  }
  const stop = cameraFrames(video,track,(input,at,capture) => {
    if (input.fail) throw new Error('Unsupported drawImage source')
    jobs.push({direct:input !== video,at,...capture})
  })
  t.after(() => {
    if (callback) stop()
    for (const reset of restore) reset()
  })
  return {
    jobs,reader,closed,options,track,stop,video,
    async read(at,frame) {
      now = at
      const raw = {displayWidth:1280,displayHeight:720,
        metadata:() => ({captureTime:frame.captureTime}),
        close() { this.closed = (this.closed ?? 0)+1 },...frame}
      resolveRead({value:raw})
      await Promise.resolve()
      assert.equal(raw.closed,1)
    },
    display(at,captureTime,pixels,mediaTime=at/1000) {
      now = at
      video.pixels = pixels
      video.timestamp = mediaTime * 1e6
      callback(at-1,videoCallback ? {captureTime,mediaTime} : undefined)
    }
  }
}

test('capture metadata allows processing before presentation and releases the frame immediately', async t => {
  const f = fixture(t)
  assert.deepEqual(f.options,{track:f.track,maxBufferSize:1})
  await f.read(132,{captureTime:100})
  assert.deepEqual(f.jobs,[{direct:true,at:132,time:100,captureTimeAvailable:true}])
  f.display(152,100)
  await f.read(165,{captureTime:133})
  f.display(185,133)
  f.display(218,166) // display fallback during a stalled track read
  await f.read(220,{captureTime:166})
  assert.deepEqual(f.jobs.map(j => j.time),[100,133,166])
  f.stop()
  assert.equal(f.reader.cancelled,true)
  await f.read(231,{captureTime:199}) // already pending during pause
  assert.equal(f.jobs.length,3)
})

test('three distinct matching frames map a foreign media clock without subtracting camera delay', async t => {
  const f = fixture(t)
  const stamp = time => 9_876_543_210 + time*1000
  for (let i=0;i<3;i++) {
    const time = 100+i*33
    await f.read(time+35,{timestamp:stamp(time),pixels:i})
    f.display(time+55,time,i)
  }
  await f.read(234,{timestamp:stamp(199),pixels:3})
  assert.deepEqual(f.jobs.at(-1),{direct:true,at:234,time:199,captureTimeAvailable:true})
  f.display(254,199.1,3)
  assert.equal(f.jobs.length,4)
  assert.deepEqual(f.closed,[0,1,2],'stop sampling pixels after synchronization')
  // A discontinuity must fall back to the real camera time, never to arrival.
  await f.read(267,{timestamp:stamp(5232),pixels:4})
  f.display(287,232,4)
  assert.equal(f.reader.cancelled,true)
  assert.deepEqual(f.jobs.at(-1),{direct:false,at:287,time:232,captureTimeAvailable:true})
})

test('identical images cannot establish a clock and calibration work is bounded', async t => {
  const f = fixture(t)
  for (let i=0;i<17;i++) {
    const time = 100+i*33
    await f.read(time+30,{timestamp:time*1000,pixels:42})
    f.display(time+50,time,42)
  }
  assert.equal(f.reader.cancelled,true)
  assert.equal(f.jobs.length,17)
  assert.ok(f.jobs.every(j => !j.direct && j.at-j.time === 50))
})

test('inconsistent clock offsets disable direct reads without losing display frames', async t => {
  const f = fixture(t)
  await f.read(130,{timestamp:100000,pixels:1})
  f.display(150,100,1)
  await f.read(163,{timestamp:123000,pixels:2})
  f.display(183,133,2)
  assert.equal(f.reader.cancelled,true)
  assert.deepEqual(f.jobs.map(j => j.time),[100,133])
})

test('a missing display timestamp cannot restamp a direct observation', async t => {
  const f = fixture(t)
  await f.read(130,{captureTime:100})
  f.display(150)
  assert.equal(f.jobs.length,1)
  f.display(310)
  assert.equal(f.reader.cancelled,true)
  assert.deepEqual(f.jobs.at(-1),{direct:false,at:310,time:309,captureTimeAvailable:false})
})

test('rotation, stale frames and unsupported direct drawing fall back safely', async t => {
  const f = fixture(t)
  await f.read(123,{captureTime:100,displayWidth:720,displayHeight:1280})
  f.display(150,100)
  await f.read(820,{captureTime:200})
  f.display(835,200)
  await f.read(861,{captureTime:830,fail:true})
  f.display(880,830)
  assert.equal(f.reader.cancelled,true)
  assert.deepEqual(f.jobs.map(j => [j.direct,j.time]),[[false,100],[false,830]])
})

test('callback fallback is labeled and cannot drop frames while a processor is idle', t => {
  const f = fixture(t)
  f.display(120)
  f.display(153)
  f.display(186,187)
  f.display(219,180)
  assert.deepEqual(f.jobs.map(j => [j.time,j.captureTimeAvailable]),
    [[119,false],[152,false],[185,false]])
  f.display(252,199)
  assert.deepEqual(f.jobs.at(-1),{direct:false,at:252,time:199,captureTimeAvailable:true})
})

test('without video callbacks, animation frames skip repeated pixels and mark timing as approximate', t => {
  const f = fixture(t,{processor:false,videoCallback:false})
  f.display(120)
  f.display(136)
  f.video.currentTime += .033
  f.display(153)
  assert.deepEqual(f.jobs.map(j => [j.time,j.captureTimeAvailable]),[[119,false],[152,false]])
})
