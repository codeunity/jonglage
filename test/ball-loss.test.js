import test from 'node:test'
import assert from 'node:assert/strict'
import { BallLoss } from '../public/ball-loss.js'
import { Referee } from '../public/referee.js'

function cameras() {
  const ref = new Referee(()=>{})
  ref.add('laptop').resize(640,480,0)
  ref.add('phone').resize(480,640,0)
  const loss = new BallLoss()
  loss.reset(0,true)
  const check = now => loss.update(ref.views,now)
  function frame(time, x, id = 'laptop', options = {}) {
    ref.observe(id,x == null ? null : {x,y:.45,r:.022,confidence:.85,...options},time)
  }
  return {ref,loss,check,frame}
}

test('one silent timeout 3 seconds after the last measured motion from either camera',()=>{
  const {loss,check,frame} = cameras()
  for (const t of [0,500,1000,1500,2000,2500]) {
    frame(t)
    assert.equal(check(t),false)
  }
  assert.equal(loss.remaining,500)
  frame(2720,.3,'phone')
  frame(2800,.34,'phone')
  frame(2880,.38,'phone')
  frame(3000)
  assert.equal(check(3000),false)
  assert.equal(loss.remaining,2880)
  frame(5879)
  assert.equal(check(5879),false)
  frame(5880)
  assert.equal(check(5880),true)
  frame(9999)
  assert.equal(check(9999),false)
})

test('preview, synthetic points, isolated detections, low confidence and frozen targets cannot extend play',()=>{
  const {ref,check,frame} = cameras()
  const view = ref.views.get('phone')
  for (let t=0;t<=3000;t+=50) {
    frame(t,.45+.003*Math.sin(t))
    view.ball = view.sample = {x:.26+t/5000,y:.4,r:.02,confidence:1,time:t}
    if (t < 800) frame(t,.26+t/5000,'phone',{projected:true})
    else if (t < 1800) frame(t,.26+t/5000,'phone',{confidence:.36})
    else if (t%300===0) frame(t,.26+t/5000,'phone')
    else frame(t,null,'phone')
    assert.equal(check(t),t===3000)
  }
})

test('losing every camera pauses the timer until frames resume',()=>{
  const {loss,check,frame} = cameras()
  frame(2100)
  assert.equal(check(2100),false)
  assert.equal(check(2300),false)
  assert.equal(loss.remaining,900)
  assert.equal(check(4200),false)
  assert.equal(loss.remaining,null)
  frame(9900,null,'phone')
  assert.equal(check(9900),false)
  assert.equal(loss.remaining,900)
  frame(10800,null,'phone')
  assert.equal(check(10800),true)
})

test('one jump in a frozen patch does not delay a reset',()=>{
  const {check,frame} = cameras()
  for (let t=0;t<=3000;t+=50) {
    frame(t,t===2950 ? .55 : .47)
    assert.equal(check(t),t===3000)
  }
})

test('manual rounds and undo wait for new, continuous ball motion',()=>{
  const {loss,check,frame} = cameras()
  frame(900,.4)
  frame(950,.44)
  frame(1000,.48)
  loss.reset(1010)
  assert.equal(check(1100),false)
  frame(1200,.52)
  frame(1250,.55)
  frame(1500,.58)
  assert.equal(check(1500),false)
  assert.equal(loss.remaining,null)
  frame(7200)
  assert.equal(check(7200),false)
  frame(7300,.31)
  frame(7350,.35)
  frame(7400,.39)
  assert.equal(check(7500),false)
  assert.equal(loss.remaining,3000)
  frame(10400)
  assert.equal(check(10400),true)
})

test('allow a brief return at the deadline, but two points alone do not buy a full timeout',()=>{
  for (const back of [true,false]) {
    const {loss,check,frame} = cameras()
    frame(2930,.4)
    frame(3000,.44)
    assert.equal(check(3000),false)
    frame(3070,back ? .48 : .44)
    frame(3250)
    assert.equal(check(3250),!back)
    if (back) assert.equal(loss.remaining,2820)
  }
})
