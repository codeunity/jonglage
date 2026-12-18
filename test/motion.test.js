import test from 'node:test'
import assert from 'node:assert/strict'
import { GRAVITY, hiddenImpact, returningImpact, reversal, rebound } from '../public/motion.js'
import { Referee } from '../public/referee.js'
import { tossTime } from '../public/vision.js'

const point = (time,x,y) => ({time,x,y,r:.02,confidence:1})

test('a tall distant bounce above the nearest shoe needs continuous vertical travel',()=>{
  const path=[.30,.42,.53,.67,.58,.52,.49].map((y,i)=>point(100*(i-3),.4+i*.01,y))
  assert.ok(rebound(path,path[3],1,.75).verticalDrop)
  assert.equal(rebound(path,path[3],1,.90).verticalDrop,false)
  path[1].x=.9
  assert.equal(rebound(path,path[3],1,.75).verticalDrop,false)
})

test('a sliding bounce at support uses the descent before the two bottom frames',()=>{
  const path=[[-360,.40,.4],[-240,.42,.53],[-170,.44,.61],[-104,.46,.71],
    [0,.5,.71],[68,.52,.66],[132,.54,.63]].map(p=>point(...p))
  const landing=rebound(path,path[4],1,.74)
  assert.ok(landing.weak && !landing.saved)
  assert.equal(rebound(path,path[4],1,null).weak,false)
  path[6]=point(132,.88,.12)
  assert.equal(rebound(path,path[4],1,.74),null)
})

test('a hidden pass between two apexes needs matched flights, a real turn and a body', () => {
  for (const aspect of [9/16,16/9]) {
    // Both visible endpoints are heading the wrong way for a conventional
    // low-point detector. The unseen impact is at (0.5, 0.72) at 600 ms.
    const arc = [-570,-488,-400,400,480,570].map(dt => ({
      ...point(600+dt,.5+(dt<0 ? .00024 : -.00035)*dt/aspect,
        .72-.001*Math.abs(dt)+.01*GRAVITY*dt*dt),r:.02/aspect
    }))
    const join = hiddenImpact(arc,aspect)
    assert.ok(join.bridge && join.needsPlayer)
    assert.ok(Math.abs(join.time-600) < 1 && Math.abs(join.point.y-.72) < .001)
    assert.ok(Math.abs(join.point.x-.5) < .001)
    const view = new Referee(()=>{}).add('front')
    view.resize(900*aspect,900,1)
    view.path = arc
    assert.equal(view.recovery(),null)
    const shift = (i,values) => arc.map((p,j)=>j===i ? {...p,...values} : p)
    assert.equal(hiddenImpact(shift(2,{confidence:.3}),aspect),null)
    assert.equal(hiddenImpact(shift(1,{y:.25}),aspect),null)
    assert.equal(hiddenImpact(arc.map((p,i)=>i<3 ? p : {...p,x:p.x+.09/aspect}),aspect),null)
    assert.equal(hiddenImpact(arc.map((p,i)=>i<3 ? p : {...p,time:p.time+400}),aspect),null)
    assert.equal(hiddenImpact(arc.map((p,i)=>i<3 ? p : {...p,x:1-p.x}),aspect),null)
  }
})

test('a single fast departure needs independent leg motion and a strong approach', () => {
  const path = [point(0,.41,.42),point(100,.43,.48),point(200,.45,.6),point(230,.46,.56)]
  assert.equal(reversal(path,1),null)
  assert.equal(reversal(path,1,p=>p.time===200).time,200)
  assert.equal(reversal(path.map((p,i)=>i===3 ? {...p,confidence:.3} : p),1,()=>true),null)
  assert.equal(reversal(path.map((p,i)=>i<2 ? {...p,y:.58} : p),1,()=>true),null)
})

test('a short descent and a half-second occlusion need tightly intersecting arcs and a player', () => {
  const path = [[0,.54,.25],[150,.55,.29],[700,.53,.31],[766,.52,.26]]
    .map(([time,x,y])=>({time,x,y,r:.016,confidence:.85}))
  const hit = hiddenImpact(path,1.78)
  assert.ok(hit.bridge && hit.needsPlayer)
  assert.ok(hit.time > 400 && hit.time < 500)
  const view = new Referee(()=>{}).add('front')
  view.resize(1780,1000,1)
  view.path = path
  assert.equal(view.recovery(),null)
  assert.equal(hiddenImpact(path.map((p,i)=>i<2 ? p : {...p,x:p.x+.2}),1.78),null)
  assert.equal(hiddenImpact(path.map((p,i)=>i===1 ? {...p,confidence:.35} : p),1.78),null)
})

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
