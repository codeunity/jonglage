import test from 'node:test'
import assert from 'node:assert/strict'
import { PhoneVideo } from '../public/phone-video.js'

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
