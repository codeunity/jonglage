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

test('two views of a shrinking bounce confirm a single floor call despite the visible rise',()=>{
  const {observe,ref,kinds}=round([1,1])
  const ys=[.22,.42,.65,.88,.72,.59,.52]
  ys.forEach((y,i)=>{
    for (const camera of [0,1]) observe(i*80,y,0,i===3,camera)
  })
  ref.flush(1000)
  assert.deepEqual(kinds(),['floor'])
  assert.match(ref.detection.evidence,/multiple views/)
})

test('two partial views of the next elevated kick open a single round at the first contact',()=>{
  const {observe,ref,views,events,kinds}=round([1,1])
  ref.reset('waiting',400)
  for (const [i,v] of views.entries()) {
    v.landing={time:0,y:.9,fall:.32}
    v.floor.remember({x:.5,y:.90,r:.022,time:0})
    for (const [j,y] of [.51,.54,.57,.52,.44].entries()) observe(800+j*60+i*20,y,0,j===4,i)
    if (!i) assert.deepEqual(kinds(),[])
  }
  ref.flush(1500)
  assert.deepEqual(kinds(),['toss','count'])
  assert.equal(events[0].time,920)
})

test('a continuous high pass requires travel on both sides, without a switch of target',()=>{
  const {views:[view]}=round([1])
  view.path=[.36,.3,.28,.3,.36].map((y,i)=>({x:.3+.08*i,y,time:i*80,r:.02,confidence:.9}))
  assert.equal(view.highPass(160),true)
  view.path[3].x=.33
  assert.equal(view.highPass(160),false)
  view.path[3].x=.99
  assert.equal(view.highPass(160),false)
  assert.equal(view.stillFlying(-40),false)
})

test('switching between two targets is not a solo impact, even with repeated frames', () => {
  for (const [returns,measured] of [[true,false],[false,false],[true,true]]) {
    const {ref,views:[view],kinds} = round([9/16])
    view.path = [.51,.63,.63,.5,returns ? .65 : .38].map((x,i) => ({
      x,y:x>.6 ? .07 : .10,time:50*i,r:.021,confidence:.95
    }))
    view.contact = () => measured ?
      {id:1,part:'leg',distance:.45,strength:.9,time:150,poseTime:150} :
      {id:-1,part:'player',overview:true,distance:1.35,strength:.42,time:150}
    ref.decide({time:150,signals:[{view,time:150,kind:'hit'}]})
    assert.deepEqual(kinds(),returns && !measured ? [] : ['count'])
    if (returns && !measured) assert.equal(ref.detection.evidence,'Alternating tracker targets')
  }
})

test('a changing overview box cannot outweigh a close repeat on the same local track',()=>{
  const {ref,views:[front,phone]}=round([1,1])
  const local={id:1,part:'leg',measured:true,strength:.8,time:100,ball:{x:.5,r:.02}}
  const overview={...local,overview:true,part:'player',strength:1,measured:false}
  ref.lastPlayer=new Map([[front,local],[phone,overview]])
  const current=new Map([[front,{...local,time:800}],[phone,{...overview,id:2,time:800}]])
  assert.equal(ref.changed(current),false)
  current.get(front).id=3
  assert.equal(ref.changed(current),true)
})

test('a change in depth needs a second visible player and cannot erase a measured repeat',()=>{
  const {ref,views:[front,phone]}=round([1,1])
  const player={time:300,part:'player',id:1,scale:.2,hips:{x:.8},strength:.5,ball:{x:.5,r:.02}}
  ref.lastPlayer=new Map([[front,player],[phone,player]])
  const local={...player,time:1100}
  const away={...local,id:2,hips:{x:.4},ball:{x:.5,r:.038}}
  const next=new Map([[front,local],[phone,away]])
  assert.equal(ref.changed(next),false)
  away.visibleIds=[1,2]
  assert.equal(ref.changed(next),true)
  player.measured=local.measured=true
  assert.equal(ref.changed(next),false)
})

test('a nearly vertical incoming ball can turn sideways without rising',()=>{
  const {views:[v]}=round([1])
  v.path=[[.49,.42],[.495,.46],[.50,.50],[.50,.54],[.52,.54]]
    .map(([x,y],i)=>({x,y,time:i*75,r:.02,confidence:.9}))
  assert.deepEqual(v.turn(),{kind:'turn',time:225})
  v.lastTurn=-Infinity
  v.path.at(-1).x=.51
  assert.equal(v.turn(),null)
})

test('a complete travelling hop can correct a late floor call unless a kick or a cut intervenes',()=>{
  for (const reason of ['hop','kick','cut','turn']) {
    const {ref,views:[v],events}=round([1])
    v.path=[.4,.48,.56,.63,.70,.65,.61,.59,.58,.59,.61,.65,.70,.67,.65,.64,.65]
      .map((y,i)=>({x:.25+.012*i,y,time:i*75,r:.02,confidence:.9}))
    if (reason==='cut') v.path[7].r=.007
    if (reason==='turn') v.path[8].x+=.09
    if (reason==='kick') v.contact=t=>t===300 ? {distance:.8,part:'foot'} : null
    ref.queue(v,{kind:'floor',time:900,resting:true})
    ref.flush(1500)
    assert.equal(events.at(-1)?.kind,'floor')
    assert.equal(events.at(-1)?.time,reason==='hop' ? 300 : 900,reason)
  }
})

test('a clipped header after an apex uses the head time and merges with the delayed phone report', () => {
  const {ref,views:[front,phone],events} = round([1,1])
  front.path = [[0,.31,.23],[100,.36,.15],[200,.43,.08],[300,.5,.13],[400,.505,.068]]
    .map(([time,x,y])=>({x,y,time,r:.045,confidence:.9}))
  assert.equal(front.turn(),null)
  front.pose([player(front)],300)
  const turn = front.turn()
  assert.ok(turn.glancing && turn.time === 300)
  ref.queue(front,{kind:'apex',time:200,excess:0})
  ref.queue(front,turn)
  ref.queue(phone,{kind:'hit',time:450})
  assert.equal(ref.pending.length,1)
  ref.flush(1000)
  assert.deepEqual(events.map(e=>[e.kind,e.time,e.part]),[['count',450,'head']])
  assert.equal(ref.lastPlayer.get(front).poseTime,300)
})

test('a measured turn keeps the sampled bottom when the reported time falls between frames', () => {
  const {ref,views:[front]} = round([1])
  for (const [time,y] of [[0,.28],[100,.39],[200,.52],[250,.44]]) {
    ref.observe(0,{x:.5,y,r:.02,confidence:.88,hit:time===250,hitTime:145},time)
  }
  const hit = ref.pending[0].signals.find(s=>s.kind==='hit')
  assert.equal(hit.time,145)
  assert.equal(hit.point.time,200)
  assert.equal(hit.point,front.path[2])
})

test('an excluded bystander supports a return but cannot overrule a direct repeat on a second camera', () => {
  const {ref,views:[front,phone]} = round([1,1])
  const touch = (time,id,x) => ({time,id,measured:true,strength:1,part:'leg',ball:{x,r:.02}})
  const previous = touch(100,4,.35), next = touch(900,4,.35)
  const away = {time:900,id:null,excluded:4,ball:{x:.5,r:.02}}
  ref.lastPlayer.set(front,previous)
  assert.equal(ref.changed(new Map([[front,away]])),true)
  ref.lastPlayer.set(phone,previous)
  assert.equal(ref.changed(new Map([[front,away],[phone,next]])),false)
  ref.lastPlayer.clear()
  ref.lastPlayer.set(front,away)
  assert.equal(ref.changed(new Map([[front,{...next,time:1600}]])),true)
})

test('a return after an isolated side-camera kick needs the same player in both local and room tracks', () => {
  for (const mode of ['same','different room','camera moved','stale']) {
    const {ref,views:[front,phone],kinds} = round([1,1])
    ref.resolvePlayer = (view,id,time) => view === front ?
      {id:mode === 'different room' && time > 1000 ? 77 : 42,confidence:.95} : null
    // At the opening kick the phone sees the sender too. It alone sees
    // the next player. The laptop then reacquires the original sender.
    const strike = (view,time,id,swing=false) => {
      view.path = [{time,x:.5,y:.53,r:.021,confidence:.9}]
      view.contact = () => ({time,poseTime:time,id,part:'leg',distance:.45,strength:.8,swing})
      ref.decide({time,signals:[{kind:'hit',view,time}]})
    }
    strike(front,100,1)
    ref.lastPlayer.set(phone,{time:100,id:3,part:'leg',strength:.8,support:true})
    strike(phone,850,4,true)
    if (mode === 'camera moved') ref.invalidate(front)
    strike(front,mode === 'stale' ? 3500 : 1600,1)
    assert.deepEqual(kinds(),['count','count',mode === 'same' ? 'count' : 'unknown'],mode)
  }
})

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

test('a return into a blind spot needs a witness that saw both local players together', () => {
  const {ref,views:[front,side]} = round([1,1])
  const pass = {id:1,measured:true,time:100}
  const sender = {id:4,time:140,ball:{r:.02},visibleIds:[4,5]}
  const recipient = {id:5,time:740,ball:{r:.03}}
  ref.passFrom = new Map([[front,pass],[side,sender]])
  ref.lastPlayer = new Map([[side,recipient]])
  ref.lastDecision = 740
  const current = new Map([[front,{id:1,measured:true,raised:true,time:1380}]])
  assert.equal(ref.returnPass(current,null,1380),true)
  pass.owner = {id:8}
  assert.equal(ref.returnPass(current,{id:8},1380),true)
  assert.equal(ref.returnPass(current,{id:9},1380),false)
  assert.equal(ref.returnPass(current,null,880),false)
  assert.equal(ref.returnPass(current,null,2500),false)
  sender.visibleIds = [4]
  assert.equal(ref.returnPass(current,null,1380),false)
  sender.visibleIds = [4,5]
  recipient.support = true
  assert.equal(ref.returnPass(current,null,1380),false)
})

test('a shared track distinguishes passes and repeats when different cameras see each kick', () => {
  const {ref,views,observe,kinds} = round([1,1])
  const queries = []
  const link = {id:12,confidence:.92}
  ref.resolvePlayer = (view,id,time) => {
    queries.push([views.indexOf(view),id,time])
    return link
  }
  // Both cameras happened to assign local ID 1 to different people.
  // A later track replacement on the laptop still belongs to player 13.
  for (const [t,i,id,shared] of [[100,0,1,12],[700,1,1,13],[1300,0,6,13]]) {
    link.id = shared
    observe(t,.7,.045,true,i)
    views[i].pose([player(views[i],id)],t-60)
    ref.flush(t+500)
    assert.equal(ref.detection.player,shared)
    assert.equal(ref.detection.identityConfidence,.92)
  }
  assert.deepEqual(queries,[[0,1,40],[1,1,640],[0,6,1240]])
  assert.deepEqual(kinds(),['count','count','repeat'])
})

test('a direct kick on a phone beats the same bystander along the laptop flight path', () => {
  const {ref,views:[front,side],observe,kinds} = round([1,1])
  ref.resolvePlayer = view => ({id:view === front ? 1 : 2, confidence:.93})
  front.pose([player(front)],100)
  observe(100,.7,.045,true)
  ref.flush(600)
  front.pose([player(front)],700)
  observe(620,.61,.045)
  observe(700,.7,.045)
  side.pose([player(side)],700)
  observe(700,.7,.045,true,1)
  ref.flush(1200)
  assert.deepEqual(kinds(),['count','count'])
  assert.equal(ref.detection.player,2)
})

test('weak, expired or estimated associations cannot establish a cross-camera pass', () => {
  for (const reason of ['weak','estimated','old pose','interpolated impact','long gap','conflict']) {
    const {ref,views,observe,kinds} = round([1,1,1])
    ref.resolvePlayer = view => ({
      id:views.indexOf(view)+1, confidence:reason==='weak' && view===views[1] ? .6 : .97,
      estimated:reason==='estimated' && view===views[1]
    })
    views[0].pose([player(views[0])],100)
    observe(100,.7,.045,true)
    ref.flush(600)
    const time = reason==='long gap' ? 3500 : 700
    views[1].pose([player(views[1])],time-(reason==='old pose' ? 180 : 0))
    if (reason==='interpolated impact') {
      ref.queue(views[1],{kind:'hit',time,bridge:true,point:{x:.545,y:.7,r:.022,time}})
    } else observe(time,.7,.045,true,1)
    if (reason==='conflict') {
      views[2].pose([player(views[2])],time)
      observe(time,.7,.045,true,2)
    }
    ref.flush(time+500)
    assert.deepEqual(kinds(),['count','unknown'],reason)
  }
})

test('a shared ID change cannot split a stable track or merge two players seen together', () => {
  for (const [next,dx,outcome] of [[2,0,'repeat'],[1,.3,'count']]) {
    const {ref,views:[view],observe,kinds} = round([1,1])
    ref.resolvePlayer = (v,id,time) => ({id:time===100 ? 1 : next,confidence:.99})
    for (const time of [100,700]) {
      view.pose([player(view,1),player(view,2,.8)],time)
      observe(time,.7,.045+(time===100 ? 0 : dx),true)
      ref.flush(time+500)
    }
    assert.deepEqual(kinds(),['count',outcome])
    assert.equal(ref.detection.player,undefined)
  }
})

test('a direct local repeat still counts as a repeat when that view loses its alignment', () => {
  const {ref,views:[front,side],observe,kinds} = round([1,1])
  ref.resolvePlayer = (view,id,time) => {
    if (view === front && time > 100) return null
    return {id:view === front ? 1 : 2, confidence:.95}
  }
  front.pose([player(front)],100)
  observe(100,.7,.045,true)
  ref.flush(600)
  front.pose([player(front)],700)
  side.pose([player(side)],700)
  observe(700,.7,.045,true)
  observe(700,.7,.045,true,1)
  ref.flush(1200)
  assert.deepEqual(kinds(),['count','repeat'])
  assert.equal(ref.detection.player,undefined)
})

test('an ambiguous overlap never establishes a new player', () => {
  const { ref, views: [view], observe, kinds } = round()
  view.pose([player(view, 1), player(view, 2)], 100)
  observe(100, .7, .045, true)
  ref.flush(500)
  assert.deepEqual(kinds(), ['unknown'])
})

test('late duplicates of an ambiguous touch prompt once and still allow identification', () => {
  const {ref,views:[front,side],observe,kinds} = round([1,1])
  for (const t of [100,200]) {
    front.pose([player(front,1),player(front,2)],t)
    observe(t,.7,.045,true)
    ref.flush(t+500)
  }
  side.pose([player(side,7)],220)
  observe(220,.7,.045,true,1)
  ref.flush(800)
  assert.deepEqual(kinds(),['unknown','count'])
})

test('a delayed copy of a scored kick does not create another point', () => {
  const {ref,views:[front,side],observe,kinds} = round([1,1])
  front.pose([player(front)],100)
  observe(100,.7,.045,true)
  ref.flush(500)
  side.pose([player(side)],380)
  ref.queue(side,{kind:'hit',began:160,time:380})
  ref.flush(950)
  assert.deepEqual(kinds(),['count'])
})

test('a flat pass reversing left to right at a knee need not rise vertically', () => {
  const {ref,views:[view],observe,kinds} = round([1])
  view.pose([player(view)],300)
  for (const [t,x,y] of [[0,.85,.39],[100,.78,.46],[200,.65,.58],[300,.545,.7],[400,.65,.68]]) {
    observe(t,y,x-.5)
  }
  ref.flush(900)
  assert.deepEqual(kinds(),['count'])
})

test('a pass in depth beats a loose torso guess, ordinary lateral motion does not', () => {
  const {ref,views:[view]} = round([1])
  const prior = {id:1,part:'leg',scale:.28,hips:{x:.23,y:.65},time:200,
    ball:{x:.46,r:.044},radius:.04,strength:.8}
  ref.lastPlayer.set(view,prior)
  for (const [x,r,radius,expected] of [[.33,.019,.02,true],[.33,.019,.038,false],[.81,.041,.04,false]]) {
    const current = {...prior,part:'player',time:1050,ball:{x,r},radius}
    assert.equal(ref.changed(new Map([[view,current]])),expected)
  }
})

test('a changing blue patch beside a stationary foot cannot turn a floor bounce into a pass', () => {
  const {ref,views:[view],kinds} = round([1])
  view.pose([player(view)],300)
  view.path = [[0,.46,.74],[100,.46,.74],[200,.55,.89],[300,.55,.89],[400,.48,.74],[500,.48,.74]]
    .map(([time,x,y])=>({time,x,y,r:.022,confidence:.85}))
  const point=view.path[3]
  assert.equal(view.flightSteps(300),2)
  assert.equal(view.contact(300,true,point).part,'foot')
  assert.ok(view.rebound(300,point).grounded)
  ref.decide({time:300,signals:[{view,time:300,point,kind:'hit'}]})
  assert.ok(!kinds().includes('count'))
})

test('a high kick retains only a nearby measured endpoint in its own camera',()=>{
  for (const [x,time,confidence,keep] of [[.28,400,.9,true],[.96,400,.9,false],
    [.28,280,.9,false],[.28,400,.4,false]]) {
    const {ref,views:[view,other]}=round([1,1])
    const swing={id:1,hips:{x:.4,y:.52},scale:.2,time:450,poseTime:400,part:'foot',
      strength:.48,distance:1.32,raised:true,crossing:true}
    const ball={x,y:.45,time,r:.022,confidence}
    const flight=[{view,ball},{view:other,ball:{...ball,x:.6}}]
    ref.decide({time:450,signals:[{view,time:450,kind:'hit',bridge:true,swing,flight}]})
    assert.equal(ref.lastPlayer.get(view).ball,keep ? ball : undefined)
    assert.equal(ref.lastPlayer.get(view).measured,false)
  }
})

test('cross-camera recovery needs both flights and one moving, raised shoe', () => {
  for (const scenario of ['kick','no swing','two players','no descent','continued','late rise','rotation']) {
    const {ref,views:[front,side,other],observe,kinds} = round([1,1,1])
    const players = scenario==='two players' ? [1,2] : [1]
    const raised = id => {
      const p=player(other,id)
      p.landmarks[25]={x:.41,y:.51,visibility:1}
      p.landmarks[27]={x:.28,y:.54,visibility:1}
      return p
    }
    other.pose(players.map(id=>scenario==='no swing' ? raised(id) : player(other,id)),200)
    other.pose(players.map(raised),420)
    for (const [t,y] of [[100,.25],[200,.32],[300,.42],[400,.54]]) {
      observe(t,scenario==='no descent' ? .54 : y)
    }
    const t=scenario==='late rise' ? 1000 : 510
    observe(t,.4,0,false,1)
    if (scenario==='continued') observe(t+60,.68)
    observe(t+100,.3,-.08,false,1)
    if (scenario==='rotation') ref.invalidate(side)
    ref.flush(t+700)
    assert.deepEqual(kinds(),scenario==='kick' ? ['count'] : [],scenario)
    if (scenario==='kick') {
      assert.equal(ref.detection.views,3)
      assert.equal(ref.lastPlayer.get(other).ball,undefined)
      assert.equal(ref.lastPlayer.get(other).measured,false)
    }
  }
})

test('a shrinking, clipped endpoint needs a steep approach and nearby support', () => {
  for (const scenario of ['drop','level unknown','shallow']) {
    const floor = new Floor()
    if (scenario!=='level unknown') {
      floor.remember({x:.5,y:.578,r:.014,time:0})
      floor.remember({x:.5,y:.588,r:.008,time:0})
    }
    for (const [t,y,r] of [[0,.38,.012],[100,scenario==='shallow' ? .54 : .42,.012],
         [200,.56,.014],[300,.57,.008]]) floor.observe({x:.5,y,r,confidence:.8},t)
    assert.equal(floor.observe(null,500)?.time,scenario==='drop' ? 300 : undefined,scenario)
  }
})

test('a stale anonymous impact cannot block subsequent identifiable passes', () => {
  const { ref, views:[view], observe, kinds } = round([1])
  ref.lastPlayer.set(view,{ id:null, ball:{x:.5,r:.022}, time:0, strength:.3 })
  for (const [time,id,dx] of [[3000,1,0],[3600,1,0],[4200,2,.25]]) {
    view.pose([player(view,id,.5+dx)],time)
    observe(time,.7,dx+.045,true)
    ref.flush(time+500)
  }
  assert.deepEqual(kinds(),['unknown','repeat','count'])
})

test('a camera handoff can cost one point without silencing a run of clear passes', () => {
  const {ref,views:[front,side],observe,kinds} = round([1,1])
  side.pose([player(side,7)],100)
  observe(100,.7,.045,true,1)
  ref.flush(600)
  for (const [t,dx] of [[900,0],[1600,.3],[2250,.3],[3000,0]]) {
    front.pose([player(front,1),player(front,2,.8)],t)
    observe(t,.7,.045+dx,true)
    ref.flush(t+500)
  }
  assert.deepEqual(kinds(),['count','unknown','count','repeat','count'])
})

test('a phone can identify an unresolved pass before it becomes the next baseline', () => {
  const {ref,views:[front,side],observe,kinds} = round([1,1])
  front.pose([player(front,1)],100)
  observe(100,.7,.045,true)
  ref.flush(550)
  side.pose([player(side,3)],900)
  observe(900,.7,.045,true,1)
  ref.flush(1400)
  front.pose([player(front,1),player(front,2,.8)],940)
  observe(940,.7,.345,true)
  ref.flush(1450)
  assert.deepEqual(kinds(),['count','unknown','count'])
  assert.equal(ref.unresolved,null)
})

test('a third camera echo overlapping a merged kick is not a second point', () => {
  const {ref,views,observe,kinds} = round([1,1,1])
  ref.team = false
  for (const [i,t] of [[0,100],[1,170],[2,315]]) {
    views[i].pose([player(views[i])],t)
    observe(t,.7,.045,true,i)
  }
  ref.flush(900)
  assert.deepEqual(kinds(),['count'])
  observe(1050,.7,.045,true,2)
  ref.flush(1600)
  assert.deepEqual(kinds(),['count','count'])
})

test('check overlap with the latest impact even when all camera reports arrive before flush', () => {
  for (const last of [0,1,2]) {
    const {ref,views,observe,kinds} = round([1,1,1])
    ref.team = false
    for (const [i,t] of [[0,100],[1,275],[last,430]]) {
      views[i].pose([player(views[i])],t)
      observe(t,.7,.045,true,i)
    }
    ref.flush(1000)
    // Camera 0 can resolve both contacts, camera 1 sees only 155 ms
    // between them, and camera 2 has no independent second observation.
    assert.deepEqual(kinds(),last === 0 ? ['count','count'] : ['count'])
  }
})

test('a glancing header needs a measured head and no face sound', () => {
  for (const seen of [false,true]) {
    const {ref,views:[view],observe,kinds,events} = round([1])
    if (seen) view.pose([player(view)],275)
    for (const [t,x,y] of [[0,-.045,.098],[100,0,.151],[185,.009,.194],
        [275,0,.218],[335,-.026,.2],[535,-.14,.224]]) observe(t,y,x)
    ref.flush(900)
    assert.deepEqual(kinds(),seen ? ['count'] : [])
    if (seen) {
      assert.equal(events[0].part,'head')
      assert.equal(events[0].effect,null)
    }
  }
})

test('two shrinking low bounces agree unless another view sees a kick clear of support', () => {
  for (const saved of [false,true]) {
    const {ref,views,observe,kinds} = round(saved ? [1,1,1] : [1,1])
    for (const [i,view] of views.entries()) {
      const kick = i === 2
      view.floor.remember({x:.5,y:.86,r:.022,time:0})
      if (kick) {
        const person = player(view)
        person.landmarks[27].y = .778
        person.landmarks[31].y = .778
        view.pose([person],160)
      }
      for (const [j,dy] of [.198,.099,0,.033,kick ? .074 : .05].entries()) {
        const x = kick ? -.045 : i === 1 ? .05*Math.abs(j-2) : 0
        observe(j*80,(kick ? .778 : .86)-dy,x,j===2,i)
      }
    }
    ref.flush(660)
    assert.deepEqual(kinds(),saved ? ['count'] : ['floor'])
  }
})

test('a fresh fast top exit protects a header from a resting patch on another phone', () => {
  for (const t of [450,950]) {
    const {ref,views:[front,side],observe,kinds} = round([1,1])
    for (const [j,y] of [.36,.24,.135,.03].entries()) observe(80*j,y)
    assert.equal(front.exitedHigh(t),t === 450)
    ref.queue(side,{time:t,kind:'floor',resting:true})
    ref.flush(t+550)
    assert.deepEqual(kinds(),t === 450 ? [] : ['floor'])
  }
})

test('a rapidly growing ball plunging past the lens needs a sustained loss', () => {
  for (const approach of [true,false]) {
    const floor = new Floor()
    for (const [i,y] of [.07,.215,.625].entries()) {
      floor.observe({x:.68,y,r:approach ? [.074,.097,.137][i] : .074,confidence:.85},i*100)
    }
    assert.equal(floor.observe(null,400),null)
    const drop = floor.observe(null,810)
    if (approach) assert.deepEqual(drop,{time:200,lost:true,obscured:true})
    else assert.equal(drop,null)
  }
})

test('a far vertical bounce can finish above a foreground shoe without ending a measured kick', () => {
  for (const kick of [false,true]) {
    const {ref,views:[view],observe,kinds} = round([1])
    view.floor.remember({x:.5,y:.83,r:.022,time:0})
    if (kick) view.pose([player(view)],200)
    for (const [i,y] of [.42,.5,.68,.67,.61].entries()) observe(i*100,y,.045,i===2)
    ref.flush(770)
    assert.deepEqual(kinds(),[kick ? 'count' : 'floor'])
  }
})

test('a foreground ball covering a distant torso needs a second angle before overriding the same ID', () => {
  const {ref,views:[front,side]}=round([1,1])
  function touch(time,x,r,part) {
    return {time,id:1,ball:{x,r},radius:r,part,scale:.16,measured:true}
  }
  ref.lastPlayer.set(front,touch(100,.42,.032,'body'))
  ref.lastPlayer.set(side,touch(100,.8,.024,'player'))
  const current=new Map([[front,touch(800,.54,.017,'foot')]])
  assert.equal(ref.depthPass(current),false)
  current.set(side,touch(800,.27,.024,'foot'))
  assert.equal(ref.depthPass(current),true)
  current.get(front).radius=.03
  assert.equal(ref.depthPass(current),false)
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

test('a late roll-in quietly closes the old round and cannot restart it across a second view', () => {
  const {ref,observe,kinds,events} = round([1,1])
  ref.onEvent = event => {
    events.push(event)
    if (event.kind === 'floor') ref.reset('waiting',4000)
  }
  for (const [i,y] of [.31,.45,.56].entries()) observe(i*50,y)
  for (let i=0;i<10;i++) {
    observe(3000+i*50,.91,i*.025)
    ref.flush(3000+i*50)
  }
  ref.flush(3900)
  assert.deepEqual(kinds(),['floor'])
  assert.equal(events[0].silent,true)
  // The other view had no sight of the landing. Rolling toward and
  // away from it and making small hops must not unlock a new round.
  for (const [i,y] of [.92,.88,.85,.83,.84,.88,.92,.89,.86,.88,.92].entries()) {
    observe(6000+i*70,y,-.4+i*.06,false,1)
    ref.flush(6000+i*70)
  }
  assert.deepEqual(kinds(),['floor'])
  for (const [i,y] of [.9,.77,.65,.56,.52,.56,.61].entries()) observe(7400+i*70,y,0,false,1)
  assert.deepEqual(kinds(),['floor','toss'])
})

test('a real low pass above a supporting foot beats a weak rebound', () => {
  const {views:[view],path,kinds} = round()
  view.pose([player(view)],160)
  path([.42,.51,.62,.75,.80,.76,.68,.61,.58],.045,6)
  assert.deepEqual(kinds(),['count'])
})

test('a descending ball disappearing beside a lowered wrist is not a catch', () => {
  const {views:[view],path,kinds,ref} = round([1])
  const bystander = player(view)
  bystander.landmarks[16].y = .71
  bystander.landmarks[20].y = .74
  for (const time of [0,100,200,300,400]) view.pose([bystander],time)
  path([.43,.49,.59,.65,.74,null,null,null,null,null],.23)
  assert.deepEqual(kinds(),[])
  assert.equal(ref.detection.kind,'ignored')
  assert.ok(ref.detection.scores.hand > 0 && ref.detection.scores.hand < .5)
})

test('no foul on a virtual impact behind a hand or on a wrist from a non-impact camera', () => {
  for (const hidden of [true,false]) {
    const {ref,views,observe,kinds} = round([1,1])
    views[0].pose([player(views[0])],100)
    if (hidden) {
      ref.queue(views[0],{kind:'hit',bridge:true,time:100,point:{x:.73,y:.4,r:.022,time:100}})
    } else {
      for (const [t,y] of [[0,.22],[100,.4],[200,.5]]) observe(t,y,.23)
      views[1].pose([player(views[1])],100)
      observe(100,.7,.045,true,1)
    }
    ref.flush(600)
    assert.deepEqual(kinds(),['count'])
    assert.ok(ref.detection.scores.hand < .5)
  }
})

test('a projected pelvis, a forward knee and a side-on stance suppress the groin effect', () => {
  for (const caseName of ['depth','knee','side']) {
    const {ref,views:[view],observe,events} = round([1])
    const body = player(view)
    if (caseName === 'depth') {
      for (const p of body.landmarks) if (p) p.y = .53+(p.y-.53)*.46
    } else if (caseName === 'knee') body.landmarks[26].z = -.35
    else body.landmarks[23].x = .525
    view.pose([body],100)
    if (caseName === 'side') observe(100,.557,.03,true)
    else observe(100,caseName === 'depth' ? .542 : .557,0,true)
    ref.flush(500)
    assert.equal(events[0].kind,'count')
    assert.equal(events[0].effect,null)
    assert.equal(ref.detection.scores.groin,0)
  }
})

test('an overhead strike below the upper edge works on a tilted view with a nearby tall player', () => {
  const {ref,views:[view],observe,kinds} = round([1])
  const far = player(view)
  for (const p of far.landmarks) if (p) p.y = .49+(p.y-.31)*.72
  const tall = player(view,2,.15)
  for (const p of tall.landmarks) if (p) p.y = p.y-.12
  const reports = []
  ref.onDetection = report => reports.push(report)
  view.pose([far,tall],130)
  for (const [time,y] of [[0,.32],[65,.26],[130,.20],[195,.23],[260,.31]]) observe(time,y)
  ref.flush(680)
  assert.deepEqual(kinds(),['ceiling'])
  assert.equal(reports.length,1)
  assert.equal(reports[0].views,1)
  assert.ok(reports[0].scores.ceiling > .6)
  assert.ok(Object.values(reports[0].scores).every(v=>v>=0 && v<=1))
})

test('a smooth arc close to the image edge is reported without a ceiling sound', () => {
  const {ref,observe,kinds} = round()
  for (let t=0;t<=420;t+=35) observe(t,.045+.5*.00014*.022*(t-210)**2)
  ref.flush(810)
  assert.deepEqual(kinds(),[])
  assert.equal(ref.detection.kind,'ignored')
  assert.ok(ref.detection.scores.ceiling < .45)
})

test('a sparse descent can still land between sampled frames and before a duplicate endpoint', () => {
  const {ref,views:[view],observe,kinds,events} = round([1])
  view.floor.remember({x:.5,y:.93,r:.022,time:0})
  for (const [t,y] of [[0,.38],[100,.54],[200,.7],[350,.84],[400,.84],[600,null]]) observe(t,y)
  ref.flush(810)
  assert.deepEqual(kinds(),['floor'])
  assert.equal(events[0].silent,false)
})

test('a brief reappearance at support after a hidden fall requires confirmation', () => {
  for (const confirmed of [false,true]) {
    const {ref,views:[view],observe,kinds} = round([1])
    view.floor.remember({x:.5,y:.93,r:.022,time:0})
    for (const [t,y] of [[0,.3],[90,.35],[180,.43],[580,.92],[650,confirmed ? .93 : null],[850,null]]) observe(t,y)
    ref.flush(1100)
    assert.deepEqual(kinds(),confirmed ? ['floor'] : [])
  }
})

test('a high pass continuing downwards overrules a stationary floor lookalike', () => {
  for (const flying of [true,false]) {
    const {ref,views,observe,kinds} = round([1,1])
    views[1].floor.remember({x:.5,y:.78,r:.022,time:0})
    for (let t=0;t<=650;t+=50) {
      observe(t,Math.min(.78,.48+t*.0015),0,false,1)
      observe(t,.2+(flying ? t*.0005 : 0))
      ref.flush(t)
    }
    ref.flush(1000)
    assert.deepEqual(kinds(),flying ? [] : ['floor'])
  }
})

test('a foreground kick belongs to the raised leg even across a distant torso', () => {
  const {ref,views:[view],observe,kinds} = round([1])
  const kicker = player(view,1,.26)
  const behind = player(view,2,.5)
  for (const joint of behind.landmarks) if (joint) joint.y = .45+(joint.y-.45)*.55
  for (const i of [25,27,31]) {
    kicker.landmarks[i] = {x:i===25 ? .38 : .49,y:.51,visibility:1}
  }
  view.pose([kicker,behind],100)
  observe(100,.45,0,true)
  ref.flush(500)
  assert.equal(ref.lastPlayer.get(view).id,1)
  view.pose([player(view,1,.26),behind],700)
  observe(700,.7,-.195,true)
  ref.flush(1100)
  assert.deepEqual(kinds(),['count','repeat'])
})

test('overlapping players can be separated by a side view of the kicking leg', () => {
  const {ref,views:[front,side]} = round([1,1])
  const contact = (id,strength,extra) => ({id,part:'player',strength,...extra})
  ref.lastPlayer = new Map([[front,contact(1,.75)],[side,contact(2,.28)]])
  const same = contact(1,.27)
  const other = contact(3,.62,{visibleIds:[2,3],swing:true})
  assert.equal(ref.changed(new Map([[front,same],[side,other]])),true)
  assert.equal(ref.changed(new Map([[front,same]])),false)
})

test('a low, fast descent behind a desk needs a sustained loss, and a high loss stays live', () => {
  for (const end of [.78,.56]) {
    const {ref,observe,kinds} = round([1])
    for (const [t,y] of [[0,end-.18],[115,end-.10],[165,end],[390,null]]) observe(t,y)
    ref.flush(700)
    assert.deepEqual(kinds(),[])
    observe(810,null)
    ref.flush(900)
    assert.deepEqual(kinds(),end>.7 ? ['floor'] : [])
  }
})

test('a stationary target switching to a second tiny blue patch cannot start play', () => {
  const {ref,kinds} = round([9/16])
  ref.reset('waiting',0)
  const ys = [.60,.60,.60,.54,.54,.54,.60,.54,.54]
  ys.forEach((y,i) => {
    ref.observe(0,{x:y===.60 ? .2 : .29,y,r:.013,confidence:.85,hit:i===8,hitTime:600},100*i)
    ref.flush(100*i)
  })
  ref.flush(1300)
  assert.deepEqual(kinds(),[])
})
