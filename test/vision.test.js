import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { Tracker } from '../public/vision.js'
import { Referee } from '../public/referee.js'

// Feed raw pixels through the real segmentation and motion logic without
// a camera or a browser. Frame coordinates here are pixels at working size.
function fixture() {
  const width = 480, height = 270
  const pixels = new Uint8ClampedArray(width*height*4)
  const tracker = Object.create(Tracker.prototype)
  tracker.canvas = {}
  tracker.context = { drawImage() {}, getImageData:() => ({data:pixels}) }
  tracker.color = { hue:191, tolerance:16, saturation:.54, core:.72 }
  tracker.reset()
  function fill(color) {
    new Uint32Array(pixels.buffer).fill(color)
  }
  function disk(cx,cy,r,color) {
    const data = new Uint32Array(pixels.buffer)
    for (let y=-r;y<=r;y++) for (let x=-r;x<=r;x++) {
      if (x*x+y*y <= r*r) data[(cy+y)*width+cx+x] = color
    }
  }
  return { tracker,fill,disk,frame:time => tracker.update({width,height},time) }
}

// Packed little-endian RGBA.
const cyan = 0xfff0b500, denim = 0xff523321, blue = 0xffe5a759

const module = new WebAssembly.Module(readFileSync(new URL('../public/tracker.wasm',import.meta.url)))
const detector = () => new WebAssembly.Instance(module).exports

test('a flickering monitor is suppressed without hiding a moving ball or persisting across camera resets', () => {
  for (const wasm of [null,detector()]) {
    const {tracker,disk,fill,frame} = fixture()
    tracker.wasm = wasm
    tracker.initialHue = tracker.color.hue = 201
    const screen = 0xffb4500a
    for (let i=0;i<13;i++) {
      fill(0xff333333)
      disk(90,140,3+i%2,screen)
      const result = frame(i*80)
      if (i===0) assert.ok(result)
      if (i>=9) assert.equal(result,null)
    }
    assert.equal(tracker.patches.length,1)
    disk(300,140,8,0xffb47800)
    const real = frame(1040)
    assert.ok(real.x>.6 && !real.hit)
    tracker.reset()
    assert.equal(tracker.patches.length,0)
  }
})

test('a resting cyan ball stays visible despite noise in its apparent size', () => {
  for (const wasm of [null,detector()]) {
    const {tracker,disk,fill,frame} = fixture()
    tracker.wasm = wasm
    for (let i=0;i<20;i++) {
      fill(0xff333333)
      disk(90,140,5+i%2,cyan)
      assert.equal(frame(i*80).hit,false)
    }
    assert.equal(tracker.patches.length,0)
  }
})

test('backlit teal fills out an existing ball silhouette but cannot create a ball on its own', () => {
  for (const wasm of [null,detector()]) {
    const {tracker,disk,fill,frame} = fixture()
    tracker.wasm = wasm
    const shadow = 0xff151d04, dimBlue = 0xff2e2a08
    fill(0xffffffff)
    disk(240,110,11,shadow)
    assert.equal(frame(0),null)
    disk(240,110,6,dimBlue)
    const ball = frame(33)
    assert.equal(ball.r*480,11.5)
    assert.equal(tracker.engine,wasm ? 'Rust/Wasm' : 'JavaScript')

    // A small blue highlight in a long, dark fold is not a new ball.
    tracker.reset()
    fill(0xffffffff)
    for (let y=80;y<=140;y++) disk(240,y,6,shadow)
    disk(240,110,4,dimBlue)
    assert.equal(frame(66),null)
  }
})

test('Rust detects the same ball through a late load, denim, a merged background and a lost frame', () => {
  const native = fixture(), fallback = fixture()
  let memory
  for (let i=0;i<80;i++) {
    // Load while the ball is parked. Persistence must transfer to the new engine.
    if (i===13) native.tracker.wasm = detector()
    for (const {fill,disk} of [native,fallback]) {
      fill(i>35 && i<46 ? blue : 0xff333333)
      disk(150,145,35,denim)
      disk(150,145,7,cyan)
      if (i!==33) disk(240,Math.round(155+50*Math.cos(Math.max(0,i-24)/5)),7,cyan)
    }
    const ball = native.frame(i*33), expected = fallback.frame(i*33)
    assert.deepEqual(ball,expected)
    if (i>=13) {
      assert.equal(native.tracker.engine,'Rust/Wasm')
      memory ??= native.tracker.wasm.memory.buffer
      assert.equal(native.tracker.wasm.memory.buffer,memory)
    }
    if (i===16) assert.equal(native.tracker.last.stationary,true)
  }
  assert.ok(native.tracker.frameMs >= native.tracker.computeMs)
})

test('Wasm cameras have independent memory across a phone rotation and can fall back on the same frame', () => {
  const {tracker,disk,fill,frame} = fixture()
  tracker.wasm = detector()
  const other = fixture()
  other.tracker.wasm = detector()
  fill(0xff333333)
  disk(150,145,7,cyan)
  assert.ok(frame(0))
  assert.equal(other.frame(0),null)
  assert.notEqual(tracker.wasm.memory.buffer,other.tracker.wasm.memory.buffer)
  fill(0xff333333)
  assert.equal(tracker.update({width:270,height:480},33),null)
  assert.equal(tracker.last,null)
  assert.equal(tracker.engine,'Rust/Wasm')
  assert.equal(tracker.persistence.length,272*482)
  disk(150,145,7,cyan)
  assert.ok(frame(66))
  tracker.wasm = { detect() { throw new Error('test Wasm trap') } }
  assert.ok(frame(99))
  assert.equal(tracker.engine,'JavaScript')
})

test('standing up in blue clothing does not move a resting ball or start a round', () => {
  const { fill,disk,frame } = fixture()
  const ref = new Referee(() => assert.fail('stationary ball started a round'))
  ref.add('camera').resize(480,270,0)
  ref.reset('waiting',0)
  for (let i=0;i<60;i++) {
    fill(0xff333333)
    disk(240,198,7,cyan)
    const y = 110+Math.round(75*Math.cos(i/6))
    disk(184,y,38,denim)
    disk(184,y,7,cyan)
    const ball = frame(i*33)
    assert.equal(ball.hit,false)
    assert.ok(Math.abs(ball.x-.5) < .01)
    ref.observe('camera',ball,i*33)
  }
  assert.equal(ref.phase,'waiting')
})

test('crossing a blue background preserves the original contact time', () => {
  const { fill,disk,frame } = fixture()
  const hits = []
  const ys = [70,85,100,115,130,145,160,175,190,175,160,145,130,115,100,85,70]
  for (const [i,y] of ys.entries()) {
    fill(i>1 && i<14 ? blue : denim)
    disk(230,y,7,cyan)
    const ball = frame(i*33)
    assert.ok(ball && Math.abs(ball.y-y/270)<.01)
    if (ball.hit) hits.push(ball.hitTime)
  }
  assert.deepEqual(hits,[8*33])
})
