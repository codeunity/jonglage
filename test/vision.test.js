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

test('direct camera buffers and displayed frames give identical detections and hit times', () => {
  const direct = fixture(), shown = fixture()
  direct.tracker.wasm = detector()
  shown.tracker.wasm = detector()
  const hits = []
  for (const [i,y] of [70,85,100,115,130,145,160,175,190,175,160,145,130,115,100,85,70].entries()) {
    for (const f of [direct,shown]) {
      f.fill(denim)
      f.disk(230,y,7,cyan)
    }
    const time = 103.5+i*33
    const ball = direct.tracker.update({displayWidth:1280,displayHeight:720},time)
    assert.deepEqual(ball,shown.tracker.update({videoWidth:1280,videoHeight:720,readyState:2},time))
    if (ball?.hit) hits.push(ball.hitTime)
  }
  assert.equal(hits.length,1)
})

test('lighter tablet capture keeps the 480 px search and a distant ball through a full kick', t => {
  const {tracker,fill} = fixture()
  tracker.wasm = detector()
  let time = 0
  t.mock.method(performance,'now',() => time)
  const pixels = new Uint32Array(tracker.context.getImageData().data.buffer)
  tracker.context.drawImage = ({displayWidth,cy},left,top,w) => {
    // Sample the ball on each source's own pixel grid, then at detector size.
    const scale = displayWidth/w
    const offset = (center,d) => Math.floor((center+d+.5)*scale)+.5 - center*scale
    for (let dy=-4;dy<=4;dy++) for (let dx=-4;dx<=4;dx++) {
      if (Math.hypot(offset(230,dx),offset(cy,dy)) <= 3*scale) {
        pixels[(cy+dy)*w+230+dx] = cyan
      }
    }
    time += 20
  }
  const hits = []
  for (const [i,y] of [70,80,90,100,110,120,110,100,90,80,70].entries()) {
    fill(0xff333333)
    const [displayWidth,displayHeight] = i<4 ? [1280,720] : [864,486]
    const result = tracker.update({displayWidth,displayHeight,cy:y},i*33)
    assert.equal(tracker.canvas.width,480)
    assert.equal(tracker.canvas.height,270)
    assert.equal(tracker.readbackMs,20)
    assert.equal(tracker.lastFrameMs,20)
    assert.ok(result)
    if (result.hit) hits.push(result.hitTime)
  }
  assert.deepEqual(hits,[5*33])
})

test('sparse JavaScript scans agree with Wasm when a tiny patch disappears or grows', () => {
  const native = fixture(), fallback = fixture()
  native.tracker.wasm = detector()
  for (const [i,r] of [2,0,2,7,9,0,2,0,4].entries()) {
    for (const f of [native,fallback]) {
      f.fill(0xff333333)
      // Move the 13-pixel patch just outside the next ball. It should not
      // survive the fast exit for frames with fewer than 14 candidates.
      if (r) f.disk(r === 2 ? 110 : 120,125,r,cyan)
    }
    assert.deepEqual(fallback.frame(i*33),native.frame(i*33))
    assert.deepEqual(fallback.tracker.persistence,native.tracker.persistence)
  }
})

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

test('a steady blue window releases the lock and a larger ball can cross the same patch', () => {
  for (const wasm of [null,detector()]) {
    const {tracker,disk,fill,frame} = fixture()
    tracker.wasm = wasm
    tracker.initialHue = tracker.color.hue = 201
    // The overhead phone saw a blue reflection with nearly invariant
    // centre and radius around 10 px at the detector's working size.
    fill(0xff333333)
    disk(464,48,10,0xff9a5f22)
    assert.ok(frame(0))
    for (let i=1;i<=15;i++) frame(i*80)
    assert.equal(frame(1280),null)
    assert.equal(tracker.patches.length,1)
    tracker.reset(true)
    assert.equal(frame(1320),null)
    disk(200,100,6,cyan)
    const acquired = frame(1360)
    assert.ok(acquired && acquired.x < .5 && !acquired.hit)
    fill(0xff333333)
    disk(462,48,16,cyan)
    assert.ok(frame(1700).x > .95)
    fill(0xff333333)
    disk(464,48,10,0xff9a5f22)
    assert.ok(frame(63000))
    assert.equal(tracker.patches.length,0)
    assert.equal(tracker.engine,wasm ? 'Rust/Wasm' : 'JavaScript')
  }
})

test('two alternating stationary highlights are learned separately even with a saturated core', () => {
  for (const wasm of [null,detector()]) {
    const {tracker,disk,fill,frame} = fixture()
    tracker.wasm = wasm
    for (let i=0;i<24;i++) {
      fill(0xff333333)
      disk(i%2 ? 200 : 185,i%2 ? 94 : 70,4,cyan)
      const ball = frame(i*80)
      assert.ok(!ball?.hit)
      if (i>=16) assert.equal(ball,null)
    }
    assert.equal(tracker.patches.length,2)
    tracker.reset()
    assert.ok(frame(2000))
  }
})

test('a jump to a different blue target cannot complete a prior descent', () => {
  for (const wasm of [null,detector()]) {
    const {tracker,disk,fill,frame} = fixture()
    tracker.wasm = wasm
    for (const [i,y] of [45,60,78,67,54].entries()) {
      fill(0xff333333)
      disk(i<3 ? 60 : 140,y,4,cyan)
      const ball = frame(i*100)
      assert.ok(ball && !ball.hit)
      if (i>=3) assert.ok(ball.x>.25)
    }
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
