import test from 'node:test'
import assert from 'node:assert/strict'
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
  return { fill,disk,frame:time => tracker.update({width,height},time) }
}

// Packed little-endian RGBA.
const cyan = 0xfff0b500, denim = 0xff523321, blue = 0xffe5a759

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
