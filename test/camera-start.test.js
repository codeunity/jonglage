import test from 'node:test'
import assert from 'node:assert/strict'
import { CameraStart } from '../public/camera-start.js'

function deferred() {
  let resolve,reject
  const promise = new Promise((ok,fail) => {resolve = ok; reject = fail})
  return {promise,resolve,reject}
}

function camera() {
  const track = {stops:0,stop() { this.stops++; this.readyState = 'ended' }}
  return {track,getTracks:() => [track],getVideoTracks:() => [track]}
}

function fixture(t,permissions) {
  t.mock.timers.enable({apis:['setTimeout']})
  const video = {srcObject:null,play:async () => {}}
  const requests = []
  const start = new CameraStart(video,{
    getUserMedia(options) {
      const request = deferred()
      requests.push({...request,options})
      return request.promise
    }
  },permissions)
  return {start,requests,video}
}

test('Start camera requests a silent rear camera during the tap and hands off a playing preview',async t => {
  const {start,video,requests} = fixture(t)
  const stream = camera(),play = deferred()
  video.play = () => play.promise
  const opening = start.open()
  assert.equal(requests.length,1)
  assert.equal(requests[0].options.audio,false)
  assert.equal(requests[0].options.video.facingMode.ideal,'environment')
  requests[0].resolve(stream)
  await Promise.resolve()
  assert.equal(video.srcObject,stream)
  assert.ok(video.muted && video.playsInline)
  play.resolve()
  assert.equal(await opening,stream)
  start.cancel()
  t.mock.timers.tick(30000)
  assert.equal(stream.track.stops,0)
})

test('pagehide cancels an unanswered prompt and stops a late grant without touching the retry',async t => {
  const {start,video,requests} = fixture(t)
  const old = camera(),fresh = camera()
  const opening = start.open()
  start.cancel()
  assert.equal(await opening,null)
  const retry = start.open()
  requests[1].resolve(fresh)
  assert.equal(await retry,fresh)
  requests[0].resolve(old)
  await Promise.resolve()
  assert.equal(old.track.stops,1)
  assert.equal(fresh.track.stops,0)
  assert.equal(video.srcObject,fresh)
})

test('permission and playback stalls have independent deadlines and release their tracks',async t => {
  const {start,video,requests} = fixture(t)
  const old = camera(),fresh = camera(),play = deferred()
  const opening = start.open()
  t.mock.timers.tick(20000)
  await assert.rejects(opening,/permission prompt/)
  requests[0].resolve(old)
  await Promise.resolve()
  assert.equal(old.track.stops,1)
  video.play = () => play.promise
  const retry = start.open()
  t.mock.timers.tick(19999)
  requests[1].resolve(fresh)
  await Promise.resolve()
  t.mock.timers.tick(5999)
  assert.equal(fresh.track.stops,0)
  t.mock.timers.tick(1)
  await assert.rejects(retry,/preview timed out/)
  assert.equal(fresh.track.stops,1)
  assert.equal(video.srcObject,null)
  play.reject(new Error('late playback rejection'))
})

test('replacing a pending preview detaches it immediately and ignores its later result',async t => {
  const {start,video,requests} = fixture(t)
  const old = camera(),fresh = camera(),play = deferred()
  video.play = () => play.promise
  const opening = start.open()
  requests[0].resolve(old)
  await Promise.resolve()
  const retry = start.open()
  assert.equal(old.track.stops,1)
  assert.equal(video.srcObject,null)
  assert.equal(await opening,null)
  video.play = async () => {}
  requests[1].resolve(fresh)
  assert.equal(await retry,fresh)
  play.resolve()
  await Promise.resolve()
  assert.equal(old.track.stops,1)
  assert.equal(video.srcObject,fresh)
})

test('camera, permission and autoplay failures give distinct recovery instructions',async t => {
  const {start,video,requests} = fixture(t)
  for (const [name,text] of [['NotAllowedError',/Allow camera/],['NotFoundError',/No camera/],
    ['NotReadableError',/Close other camera apps/]]) {
    const opening = start.open()
    requests.at(-1).reject({name})
    await assert.rejects(opening,text)
  }
  const stream = camera()
  video.play = () => { throw new DOMException('blocked','NotAllowedError') }
  const opening = start.open()
  requests.at(-1).resolve(stream)
  await assert.rejects(opening,/playback was blocked/)
  assert.equal(video.srcObject,null)
  assert.equal(stream.track.stops,1)
})

test('resuming a paused stream cannot leak a late success or request another camera',async t => {
  const {start,video,requests} = fixture(t)
  const stream = video.srcObject = camera(),play = deferred()
  video.play = () => play.promise
  const resuming = start.resume(stream)
  start.cancel()
  assert.equal(await resuming,null)
  const retry = start.resume(stream)
  t.mock.timers.tick(6000)
  await assert.rejects(retry,/preview timed out/)
  play.resolve()
  assert.equal(await start.resume(stream),stream)
  assert.equal(stream.track.stops,0)
  assert.equal(requests.length,0)
})

test('a permission change during a stalled camera request updates the advice without a second request',async t => {
  const permission = Object.assign(new EventTarget(),{state:'prompt'})
  const {start,requests} = fixture(t,{query:async () => permission})
  const stages = []
  const opening = start.open(state => stages.push(state))
  assert.equal(requests.length,1)
  await Promise.resolve()
  permission.state = 'granted'
  permission.dispatchEvent(new Event('change'))
  assert.deepEqual(stages,['prompt','granted'])
  t.mock.timers.tick(20000)
  await assert.rejects(opening,{status:'access_timeout',timedOut:true,title:'Camera allowed, but no response'})
  assert.equal(requests.length,1)
  const old = camera()
  requests[0].resolve(old)
  await Promise.resolve()
  assert.equal(old.track.stops,1)
  const retry = start.open(state => stages.push(state),true)
  assert.deepEqual(requests[1].options,{video:{facingMode:{ideal:'environment'}},audio:false})
  const fresh = camera()
  requests[1].resolve(fresh)
  assert.equal(await retry,fresh)
  permission.state = 'denied'
  permission.dispatchEvent(new Event('change'))
  assert.equal(stages.at(-1),'preview')
})

test('a stalled permission prompt is distinguished from a blocked camera and a stalled device',async t => {
  const permission = {state:'prompt'}
  const {start,requests} = fixture(t,{query:async () => permission})
  const opening = start.open()
  await Promise.resolve()
  t.mock.timers.tick(20000)
  await assert.rejects(opening,{status:'permission',timedOut:true,title:'Waiting for permission timed out'})
  permission.state = 'denied'
  await assert.rejects(start.open(),{status:'permission',title:'Camera permission blocked'})
  const late = camera()
  requests[1].resolve(late)
  await Promise.resolve()
  assert.equal(late.track.stops,1)
})

test('a live playing event can complete startup when the browser leaves play pending',async t => {
  const {start,video,requests} = fixture(t,{query:() => Promise.reject(new Error('unsupported'))})
  const events = new EventTarget()
  video.addEventListener = events.addEventListener.bind(events)
  video.removeEventListener = events.removeEventListener.bind(events)
  video.play = () => new Promise(() => {})
  const stream = camera(), opening = start.open()
  requests[0].resolve(stream)
  await Promise.resolve()
  Object.assign(video,{paused:false,readyState:2})
  events.dispatchEvent(new Event('playing'))
  t.mock.timers.tick(6000)
  assert.equal(await opening,stream)
  assert.equal(stream.track.stops,0)
})
