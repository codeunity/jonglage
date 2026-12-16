import test from 'node:test'
import assert from 'node:assert/strict'
import { Referee } from '../public/referee.js'
import { Floor } from '../public/floor.js'

// Offsets and radius are measured in frame heights, as if filming the same
// scene in landscape or portrait. The tracker sends x and r in frame widths.
function player(view, id = 1, center = .5) {
  const landmarks = Array(33).fill(null)
  const point = (index, dx, y) => {
    landmarks[index] = { x: center + dx / view.aspect, y, visibility: .95 }
  }
  point(0, 0, .218)
  for (const side of [0, 1]) {
    const sign = side ? 1 : -1
    point(2 + 3*side, sign * .015, .202)
    point(9 + side, sign * .01, .232)
    point(11 + side, sign * .05, .31)
    point(13 + side, sign * .13, .36)
    point(15 + side, sign * .2, .38)
    point(19 + side, sign * .23, .4)
    point(23 + side, sign * .035, .53)
    point(25 + side, sign * .045, .7)
    point(27 + side, sign * .045, .87)
    point(31 + side, sign * .07, .91)
  }
  return { id, landmarks }
}

function round(aspects = [16/9]) {
  const events = []
  const ref = new Referee(event => events.push(event))
  const views = aspects.map((aspect, i) => {
    const view = ref.add(i)
    view.resize(aspect * 900, 900, 1)
    return view
  })
  ref.reset('live', 0)
  function observe(time, y, dx = 0, hit = false, i = 0) {
    const { aspect } = views[i]
    ref.observe(i, y === null ? null : {
      x: .5 + dx / aspect, y, r: .022 / aspect, confidence: .95, hit
    }, time)
  }
  function path(ys, dx = 0, hitIndex = -1) {
    ys.forEach((y, i) => {
      const time = i * 40
      observe(time, y, dx, i === hitIndex)
      ref.flush(time)
    })
    ref.flush(ys.length * 40 + 400)
  }
  return { ref, views, events, observe, path, kinds: () => events.map(e => e.kind) }
}

test('one point per change of player, even with late pose data and a second camera', () => {
  const { ref, views, observe, kinds } = round([16/9, 9/16])
  // Two cameras face opposite directions and assign different local IDs.
  // The first player alternates knees before passing to the second player.
  for (const [time, dx] of [[100, -.175], [700, -.085], [1300, .175], [1900, -.175]]) {
    for (const i of [0, 1]) {
      const t = time + 60*i
      const view = views[i]
      const direction = i ? -1 : 1
      observe(t, .7, direction * dx, true, i)
      view.pose([-1, 1].map(s => player(view, (i+1)*10+s, .5 + direction*s*.13/view.aspect)), t)
    }
    ref.flush(time + 400)
  }
  assert.deepEqual(kinds(), ['count', 'repeat', 'count', 'count'])
})

test('an ambiguous overlap never establishes a new player', () => {
  const { ref, views: [view], observe, kinds } = round()
  view.pose([player(view, 1), player(view, 2)], 100)
  observe(100, .7, .045, true)
  ref.flush(500)
  assert.deepEqual(kinds(), ['unknown'])
})

test('solo mode counts successive touches despite missing poses', () => {
  const { ref, observe, kinds } = round()
  ref.team = false
  for (const time of [100, 800]) {
    observe(time, .7, 0, true)
    ref.flush(time + 400)
  }
  assert.deepEqual(kinds(), ['count', 'count'])
})

test('a rotation discards pending hits, poses and learned support points', () => {
  const { ref, views: [view], observe, kinds } = round()
  view.floor.remember({ x:.5, y:.86, r:.02, time:10 })
  view.pose([player(view)], 100)
  observe(100, .7, .045, true)
  ref.invalidate(view)
  view.resize(720, 1280, 2)
  ref.flush(500)
  assert.deepEqual(kinds(), [])
  assert.equal(view.floor.height({ x:.5, y:.86, r:.02, time:180 }), null)
  assert.deepEqual(view.at(100), [])
})

test('a second view of a stationary ball on the ground vetoes an apparent launch in another view', () => {
  for (const stationary of [true, false]) {
    const { ref, views: [, phone], observe, kinds } = round([1, 1])
    ref.reset('waiting', 0)
    phone.pose([player(phone)],50)
    const launch = [.84, .77, .71, .64, .615, .59, .6, .639, .68, .73, .77]
    for (let t = 0; t < 440 + launch.length * 40; t += 40) {
      if (stationary) observe(t, .85, 0, false, 1)
      if (t >= 440) observe(t, launch[(t-440)/40])
      ref.flush(t)
    }
    assert.deepEqual(kinds(), stationary ? [] : ['toss'])
  }
})

test('a hand rebound ends play, as does a stationary catch without a rebound', () => {
  for (const tail of [[.33, .25], [.4, .4, .4, .4, .4], [null, null, null, null]]) {
    const { ref, views: [view], path, kinds } = round([9/16])
    for (const t of [0, 125, 250, 375]) view.pose([player(view)], t)
    path([.19, .26, .33, .4, ...tail], .23, tail[0] === .33 ? 5 : -1)
    assert.deepEqual(kinds(), ['hand'])
    assert.equal(ref.phase, 'waiting')
  }
})

test('a header has no face effect and a groin contact is distinct from a knee', () => {
  for (const [y, dx, effect] of [[.17, 0, null], [.218, 0, 'face'], [.557, 0, 'groin'], [.7, .045, null]]) {
    const { ref, views: [view], events, observe } = round()
    view.pose([player(view)], 100)
    observe(100, y, dx, true)
    ref.flush(500)
    assert.equal(events[0].kind, 'count')
    assert.equal(events[0].effect, effect)
  }
})

test('floor beats a bounce hit and covers disappearing and resting balls', () => {
  for (const tail of [[.8, .72], [null, null, null, null], [.86, .86, .86, .86]]) {
    const { ref, views: [view], path, kinds } = round()
    view.floor.remember({ x:.5, y:.86, r:.022 / view.aspect, time:0 })
    path([.43, .58, .69, .79, .855, ...tail], 0, tail[0] === .8 ? 6 : -1)
    assert.deepEqual(kinds(), ['floor'])
    assert.equal(ref.phase, 'waiting')
  }
})

test('a rolling ball after a descent ends a round without feet in view', () => {
  const { ref, observe, kinds } = round()
  const ys = [.43, .58, .69, .79, ...Array(12).fill(.85)]
  for (const [i, y] of ys.entries()) {
    observe(i*40, y, i*.02)
    ref.flush(i*40)
  }
  ref.flush(1000)
  assert.deepEqual(kinds(), ['floor'])
})

test('automatic floor detection uses the planted foot, while a higher kick stays live', () => {
  for (const y of [.7, .89]) {
    const { views: [view], path, kinds } = round()
    view.pose([player(view)], 120)
    path([.35, .43, .52, .63, y, y-.07, y-.14], .045, 6)
    assert.deepEqual(kinds(), [y === .7 ? 'count' : 'floor'])
  }
})

test('a late pose can identify a floor bounce before it becomes a point', () => {
  const { ref, views: [view], observe, kinds } = round()
  const ys = [.35, .43, .52, .63, .89, .82, .75, .68, .59, .56, .58]
  for (const [i, y] of ys.entries()) {
    // The camera captured feet at 120 ms. Inference finishes at 280 ms,
    // after the 240 ms hit signal but before the referee settles it.
    if (i === 7) view.pose([player(view)], 120)
    observe(i*40, y, .045, i === 6)
    ref.flush(i*40)
  }
  ref.flush(600)
  assert.deepEqual(kinds(), ['floor'])
})

test('two rolling tracks at the same x establish separate near and far support', () => {
  const floor = new Floor()
  for (const [time,y,r] of [[0,.66,.01],[1200,.9,.025]]) {
    floor.reset()
    for (let i=0;i<10;i++) floor.observe({x:.4+i*.012,y,r,confidence:1},time+i*50)
  }
  assert.equal(floor.height({x:.5,r:.01,time:2400}),.66)
  assert.equal(floor.height({x:.5,r:.025,time:2400}),.9)
  assert.equal(floor.height({x:.92,r:.01,time:2400}),null)
})

test('an abrupt ceiling strike has an effect, a smooth apex has none', () => {
  const strike = round(), arc = round()
  strike.path([.25, .16, .08, .16, .25])
  arc.path([.106, .09, .084, .09, .106])
  assert.deepEqual(strike.kinds(), ['ceiling'])
  assert.deepEqual(arc.kinds(), [])
})

test('a downward swat ends the round only with a hand at the turn', () => {
  for (const withPlayer of [true,false]) {
    const { views:[view],path,kinds } = round()
    if (withPlayer) view.pose([player(view)], 80)
    path([.59,.48,.40,.48,.59], .23)
    assert.deepEqual(kinds(),withPlayer ? ['hand'] : [])
  }
})

test('two shrinking bounces without a floor reference refer back to the first impact', () => {
  const { ref, observe, events } = round()
  ref.team = false
  const path = [.21,.32,.49,.64,.78,.70,.65,.63,.64,.69,.78,.73,.71]
  for (const [i,y] of path.entries()) {
    observe(i*45,y,0,i===6 || i===12)
    ref.flush(i*45)
  }
  ref.flush(1000)
  assert.equal(events.at(-1).kind,'floor')
  assert.equal(events.at(-1).time,4*45)
})

test('a stationary false target in another view cannot turn a kick into a hand foul', () => {
  const { ref,views,observe,kinds } = round([1,1])
  views[0].pose([player(views[0])],200)
  views[1].pose([player(views[1])],200)
  for (let t=0;t<400;t+=40) observe(t,.40,.23,false,1)
  observe(200,.70,.045,true,0)
  ref.flush(550)
  assert.deepEqual(kinds(),['count'])
})

test('a descent to learned support can lose the last frame unless another view sees a save', () => {
  for (const saved of [true,false]) {
    const {ref,views,observe,kinds} = round([1,1])
    views[0].floor.remember({x:.5,y:.84,r:.022,time:0})
    for (const [i,y] of [.40,.50,.61,.72,.80,null,null,null,null,null].entries()) {
      observe(i*40,y)
      if (saved && i>=5) observe(i*40,.80-(i-5)*.05,0,false,1)
    }
    ref.flush(550)
    assert.deepEqual(kinds(),saved ? [] : ['floor'])
  }
})

test('a briefly hidden leg can still be attributed to the player in reach', () => {
  const {ref, views:[view],observe,kinds} = round()
  const left=player(view,1,.25), right=player(view,2,.75)
  view.pose([left,right],0)
  view.pose([right],350)
  observe(350,.74,-.31,true)
  ref.flush(670)
  view.pose([left,right],940)
  observe(940,.65,.31,true)
  ref.flush(1250)
  assert.deepEqual(kinds(),['count','count'])
})

test('a hand overlapping a raised foot does not disqualify a kick', () => {
  const {views:[view],path,kinds} = round()
  const raised=player(view)
  for (const i of [25,27,29,31]) raised.landmarks[i]={...raised.landmarks[19],y:.41}
  raised.landmarks[23].y=raised.landmarks[24].y=.46
  for (const time of [0,120,240]) view.pose([raised],time)
  path([.16,.22,.31,.4,.32,.22,.17],-.23,5)
  assert.deepEqual(kinds(),['count'])
})

test('a short trip out of frame at the top triggers one ceiling call and no score', () => {
  const {ref,observe,kinds}=round()
  for (const [t,y] of [[0,.32],[80,.18],[160,.035],[240,null],[320,null],[405,.03],[490,.16],[580,.29]]) {
    observe(t,y)
    ref.flush(t)
  }
  ref.flush(900)
  assert.deepEqual(kinds(),['ceiling'])
})

test('a weak rebound farther back in the room ends play above the near floor estimate', () => {
  const {ref,views:[view],path,kinds}=round()
  ref.team=false
  view.floor.remember({x:.5,y:.92,r:.022/view.aspect,time:0})
  path([.37,.49,.59,.72,.79,.74,.71,.69,.68,.69],0,6)
  assert.deepEqual(kinds(),['floor'])
})

test('the ball can descend across another player’s feet without a floor call', () => {
  const { views:[view],path,kinds } = round()
  const distant = player(view)
  for (const p of distant.landmarks) if (p) p.y = .3 + (p.y-.3)*.65
  view.pose([distant],120)
  path([.43,.57,.67,.72,.76,.8,.83,.85])
  assert.deepEqual(kinds(),[])
})

test('a midair disappearance alone is not a drop', () => {
  const { views:[view],path,kinds } = round()
  view.pose([player(view)],120)
  path([.29,.34,.4,.48,.56,null,null,null,null,null,null,null])
  assert.deepEqual(kinds(),[])
})

test('a delayed phone supplies the same flight over a shorter interval', () => {
  const { views:[view],observe } = round([1])
  for (let t=0;t<=420;t+=30) observe(t,.83-.0009*Math.abs(300-t))
  const {fall,rise,weak} = view.rebound(300)
  assert.ok(Math.abs(fall-rise)<.001)
  assert.equal(weak,false)
})

test('a kick continuing in another view overrules a low, weak-looking return', () => {
  const { ref,views,observe,kinds } = round([1,1])
  for (let t=0;t<=540;t+=45) {
    views[0].pose([player(views[0])],t)
    observe(t,t<=225 ? .89-.0014*(225-t) : .89-.0004*(t-225),.045,t===315)
    if (t>=135) {
      const capture=t-135
      views[1].pose([player(views[1])],capture)
      observe(capture,.7-.0013*Math.abs(225-capture),.045,capture===315,1)
    }
    ref.flush(t)
  }
  ref.flush(800)
  assert.deepEqual(kinds(),['count'])
})
