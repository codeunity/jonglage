import test from 'node:test'
import assert from 'node:assert/strict'
import { hiddenImpact, returningImpact, reversal, rebound } from '../public/motion.js'
import { Referee } from '../public/referee.js'
import { tossTime } from '../public/vision.js'

const point = (time,x,y) => ({time,x,y,r:.02,confidence:1})

test('a kick first visible at the bottom of a gap needs a plausible approach and departure', () => {
  const path = [point(0,.5,.06),point(100,.55,.09),point(400,.7,.35),
    point(450,.7,.28),point(550,.69,.1)]
  assert.equal(returningImpact(path,1).time,400)
  assert.equal(returningImpact(path.slice(0,4),1),null)
  assert.equal(returningImpact(path.map((p,i)=>i<2 ? p : {...p,x:p.x-.4}),1),null)
})

test('a pass returns behind an obstruction, but a jump to another blue object is rejected', () => {
  const arc = [point(0,.39,.45),point(100,.48,.54),point(420,.5,.5),point(520,.4,.39)]
  const hit = hiddenImpact(arc,1)
  assert.ok(hit.turn && hit.bridge)
  assert.ok(hit.time > 100 && hit.time < 420)
  assert.ok(hit.point.y > .54)
  assert.equal(hiddenImpact(arc.map((p,i) => i>1 ? {...p,x:p.x-.36} : p),1),null)
  assert.equal(hiddenImpact(arc.map((p,i) => i>1 ? {...p,time:p.time+420} : p),1),null)
})

test('uneven frame spacing at a drop uses equal time before and after the bounce', () => {
  const arc = [[0,.39],[100,.58],[200,.69],[300,.75],[400,.66],[520,.6],[566,.58]]
    .map(([t,y])=>point(t,.5,y))
  const bounce = rebound(arc,arc[3],1,.75)
  assert.equal(bounce.weak,true)
  assert.equal(bounce.saved,false)
  assert.ok(bounce.fall > .28)
})

test('a distant launch is measured in ball radii in portrait and landscape', () => {
  for (const aspect of [9/16,16/9]) {
    const path = [.54,.51,.49,.48,.49,.51].map((y,i) => ({...point(i*75,.5,y),r:.009/aspect}))
    assert.equal(tossTime(path,0,aspect),0)
    assert.equal(tossTime(path.map(p => ({...p,y:.6})),0,aspect),null)
  }
})

test('visible upper bodies can disambiguate a pass across hidden legs', () => {
  const events = []
  const ref = new Referee(e=>events.push(e.kind))
  const v = ref.add('camera')
  v.resize(1280,720,0)
  ref.reset('live',0)
  for (const t of [0,600,1200,1800]) {
    v.scene([.22,.7].map(x => ({x,y:.28,w:.11,h:.21,score:.6})),t)
    if (!t) continue
    ref.observe('camera',{...point(t,t===1800 ? .7 : .29,.63),hit:true},t)
    ref.flush(t+500)
  }
  assert.deepEqual(events,['count','repeat','count'])
})

test('a flat pass that reverses in a blind spot needs evidence of a player', () => {
  for (const visible of [false,true]) {
    const events = []
    const ref = new Referee(e=>events.push(e.kind))
    const v = ref.add('camera')
    v.resize(900,900,0)
    ref.reset('live',0)
    if (visible) {
      for (const t of [0,550]) v.scene([{x:.48,y:.23,w:.11,h:.18,score:.6}],t)
    }
    for (const [t,x,y] of [[600,.36,.4],[700,.44,.41],[900,.44,.42],[1000,.36,.4]]) {
      ref.observe('camera',point(t,x,y),t)
    }
    ref.flush(1400)
    assert.deepEqual(events,visible ? ['count'] : [])
  }
})

test('an auxiliary camera with a missing view does not block a drop or restart from the next bounce', () => {
  const events = []
  const ref = new Referee(e=>{
    events.push(e.kind)
    if (e.kind==='floor') ref.reset('waiting',1000)
  })
  for (const i of [0,1]) ref.add(i).resize(900,900,0)
  ref.reset('live',0)
  const ys = [.23,.4,.6,.78,.72,.68,.67,.67]
  for (const [i,y] of ys.entries()) {
    ref.observe(0,{...point(i*70,.5,y),hit:i===5,hitTime:210},i*70)
    ref.observe(1,null,i*70)
  }
  ref.flush(800)
  assert.deepEqual(events,['floor'])
  for (const [i,y] of [.78,.73,.695,.68,.69,.72,.76].entries()) {
    ref.observe(0,point(1000+i*70,.5,y),1000+i*70)
  }
  assert.deepEqual(events,['floor'])
})

test('a frozen impact retains its approach and cannot hide the return', () => {
  const path = [[0,.21],[100,.32],[200,.44],[300,.44],[400,.44],[500,.34],[600,.27]]
    .map(([t,y])=>point(t,.45,y))
  const hit = reversal(path,1)
  assert.equal(hit.time,400)
  assert.equal(hit.began,200)
  const result = rebound(path,path[4],1,null)
  assert.ok(result.fall > .22 && result.rise > .16)
  assert.equal(reversal(path.map((p,i)=>({...p,x:.45+i*.05})),1),null)
})

test('a shallow takeoff occluded by a leg needs a player at the predicted crossing', () => {
  const points = [[0,.31,.66],[150,.33,.68],[450,.42,.28],[500,.445,.174]]
    .map(([t,x,y])=>point(t,x,y))
  const hit = hiddenImpact(points,1)
  assert.ok(hit.needsPlayer)
  assert.ok(hit.time > 150 && hit.time < 450)
  assert.equal(hiddenImpact(points.map((p,i)=>i===1 ? {...p,confidence:.3} : p),1),null)
  const events = []
  const ref = new Referee(e=>events.push(e.kind))
  ref.add('camera').resize(900,900,0)
  ref.reset('live',0)
  for (const p of points) ref.observe('camera',p,p.time)
  ref.flush(1000)
  assert.deepEqual(events,[])
})

test('an earlier shrinking hop in the same spot identifies the actual landing', () => {
  const path = [[0,.75],[100,.69],[200,.64],[300,.61],[400,.63],[500,.66],[600,.7],
    [700,.76],[800,.72],[900,.70],[1000,.71]].map(([t,y])=>point(t,.5,y))
  assert.equal(rebound(path,path[7],1,null).bounceStart,0)
  const passing = path.map((p,i)=>({...p,x:.1+i*.06}))
  assert.equal(rebound(passing,passing[7],1,null).bounceStart,undefined)
})
