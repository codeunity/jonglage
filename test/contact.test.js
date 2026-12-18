import test from 'node:test'
import assert from 'node:assert/strict'
import { bodies, nearestContact, playerInReach, differentPlayer, activeKick, outsideReach } from '../public/contact.js'
import { Referee } from '../public/referee.js'

const maroon = [114,48,53]
const gray = [110,110,110]
const one = (contact, camera = 'laptop') => new Map([[camera, contact]])

function player(id, x = .4, shirt = maroon) {
  const landmarks = Array(33).fill(null)
  landmarks[11] = { x, y:.25, visibility:1 }
  landmarks[23] = { x, y:.5, visibility:1 }
  return { id, shirt, landmarks }
}

function touch(time, ...players) {
  const people = bodies(players, 2, time-45)
  const x = players[0].landmarks[11].x
  return nearestContact(people, { x, y:.375, r:.01, time }, 2)
}

function standing(aspect) {
  const person = player(1,.5)
  for (const side of [0,1]) {
    const sign = side ? 1 : -1
    for (const [i,dx,y] of [[11,.075,.25],[15,.045,.375],[19,.024,.375],
                           [23,.045,.5],[25,.055,.7],[27,.055,.9]]) {
      person.landmarks[i+side] = { x:.5 + sign*dx/aspect, y, visibility:.95 }
    }
  }
  return person
}

test('a high kick with an obscured toe needs two views, a rising thigh and a planted leg', () => {
  const pose = (time,x,y) => {
    const person = standing(1)
    person.landmarks[25] = {x,y,visibility:1}
    return {time,people:bodies([person],1,time)}
  }
  const ball = {x:.91,y:.48,r:.03,time:250}
  const old = pose(0,.57,.67), kick = pose(200,.70,.5)
  const inferred = activeKick([old,kick],ball,1,true)
  assert.equal(inferred.id,1)
  assert.equal(inferred.part,'player')
  assert.equal(activeKick([old,kick],ball,1),undefined)
  assert.equal(activeKick([pose(0,.7,.5),kick],ball,1,true),undefined)
  old.people[0].points[28].x -= .2
  assert.equal(activeKick([old,kick],ball,1,true),undefined)
})

test('a low sweeping foot can identify a player without inferring contact from a held step', () => {
  const ball = {x:.85,y:.64,r:.03,time:250}
  const pose = (time,x,y,id=1) => {
    const person = standing(1)
    person.id = id
    person.landmarks[31] = {x,y,visibility:1}
    return {time,people:bodies([person],1,time)}
  }
  const old = pose(0,.57,.91), kick = pose(200,.84,.73)
  assert.equal(activeKick([old,kick],ball,1).id,1)
  assert.equal(activeKick([pose(0,.84,.73),kick],ball,1),undefined)
  assert.equal(activeKick([old,kick],{...ball,time:500},1),undefined)
  assert.equal(activeKick([old,kick,pose(0,.57,.91,2),pose(200,.84,.73,2)],ball,1),null)
  kick.people[0].points[28] = null
  assert.equal(activeKick([old,kick],ball,1),undefined)
})

test('a loose projected match can only be ruled out with the whole player on both sides of the kick', () => {
  const poses = [0,100,200].map(time=>{
    const person = standing(1)
    for (const i of [31,32]) person.landmarks[i] = {x:.55,y:.93,visibility:1}
    return {time,people:bodies([person],1,time)}
  })
  const ball = {time:100,x:.84,y:.5,r:.03}, player = poses[1].people[0]
  assert.ok(outsideReach(poses,ball,1,player))
  assert.equal(outsideReach(poses.slice(1),ball,1,player),false)
  assert.equal(outsideReach(poses,{...ball,x:.6},1,player),false)
  poses[2].people[0].points[28] = null
  assert.equal(outsideReach(poses,ball,1,player),false)
})

test('a sideways skeleton on crossing shoes cannot produce a head contact', () => {
  const person = standing(1)
  const k = person.landmarks
  for (const i of [11,12]) Object.assign(k[i],{x:.68,y:.5})
  for (const i of [25,26]) k[i].y = .43
  k[27].y = .29
  assert.equal(bodies([person],1,100).length,0)
  k[28].y = .86
  k[26].y = .7
  assert.equal(bodies([person],1,100).length,1)
})

test('a sustained two-handed catch survives an exact chest overlap in either orientation', () => {
  for (const aspect of [9/16,16/9]) {
    const events = []
    const ref = new Referee(event => events.push(event))
    const view = ref.add(0)
    view.resize(aspect*900,900,1)
    ref.reset('live',0)
    for (const t of [0,125,250,375]) view.pose([standing(aspect)],t)
    for (const [i,y] of [.16,.24,.31,.375,.375,.375,.375,.375,.375,.375].entries()) {
      ref.observe(0,{ x:.5,y,r:.025/aspect,confidence:.95 },i*40)
      ref.flush(i*40)
    }
    ref.flush(800)
    assert.deepEqual(events.map(e => e.kind),['hand'])
  }
})

test('one visible hand, an extended fingertip or wrists on one side cannot override the chest', () => {
  for (const reason of ['hidden','gap','same side']) {
    const person = standing(1)
    const k = person.landmarks
    if (reason === 'hidden') k[19].visibility = .2
    if (reason === 'gap') k[19].x = .47
    if (reason === 'same side') {
      k[15].x = .51
      k[19].x = .52
    }
    const c = nearestContact(bodies([person],1,100),{ x:.5,y:.375,r:.025,time:100 },1)
    assert.equal(c.part,'body',reason)
  }
})

test('a centered groin impact tolerates a 60 ms pose delay, a raised knee still rules it out', () => {
  for (const raised of [false,true]) {
    const events = []
    const ref = new Referee(event => events.push(event))
    const view = ref.add(0)
    view.resize(900,900,1)
    ref.reset('live',0)
    const person = standing(1)
    if (raised) person.landmarks[25].y = .54
    view.pose([person],40)
    ref.observe(0,{ x:.5,y:.535,r:.025,confidence:.95,hit:true },100)
    ref.flush(500)
    assert.deepEqual(events.map(e => e.effect),[raised ? null : 'groin'])
  }
})

test('a hip-height hold distinguishes a catch, a pickup and a stationary ball after Undo', () => {
  for (const action of ['hand','retrieved','undo']) {
    const events = []
    const ref = new Referee(event => events.push(event))
    const view = ref.add(0)
    view.resize(900,900,1)
    ref.reset('live',0)
    const ball = { x:.66,y:.465,r:.025,confidence:.95 }
    if (action === 'hand') {
      ref.observe(0,{ ...ball,y:.14 },0)
      ref.observe(0,{ ...ball,y:.22 },100)
    } else if (action === 'retrieved') {
      ref.observe(0,{ ...ball,y:.72 },0)
      ref.observe(0,{ ...ball,y:.63 },100)
    }
    // At first the player conceals the ball. By the time the wrist is
    // visible the ball has already stopped moving in this view.
    for (let t = 850; t <= 1450; t += 100) {
      const person = standing(1)
      person.landmarks[16] = { x:.65,y:.47,visibility:.99 }
      person.landmarks[20] = { x:.665,y:.47,visibility:.99 }
      view.pose([person],t)
      ref.observe(0,ball,t)
      ref.flush(t)
    }
    ref.flush(1850)
    assert.deepEqual(events.map(e => [e.kind,e.silent]),action === 'undo' ? [] : [[action,action === 'retrieved']])
    assert.equal(ref.phase,action === 'undo' ? 'live' : 'waiting')
  }
})

test('a frozen pose, changing player or grounded target cannot establish a hold', () => {
  for (const reason of ['frozen','different','floor']) {
    const ref = new Referee(() => {})
    const view = ref.add(0)
    view.resize(900,900,1)
    ref.reset('live',0)
    const ball = { x:.5,y:.375,r:.025,confidence:.95 }
    if (reason === 'floor') view.floor.remember({ ...ball,time:0 })
    for (let t = 0; t <= 500; t += 100) {
      const person = standing(1)
      if (reason === 'different') person.id = t
      if (reason !== 'frozen' || !t) view.pose([person],t)
      ref.observe(0,ball,t)
    }
    assert.equal(view.possession(500),null,reason)
    assert.equal(ref.pending.length,0,reason)
  }
})

test('a passing torso overlap in a second view cannot veto a groin hit, a competing impact can', () => {
  for (const competing of [false,true]) {
    const events = []
    const ref = new Referee(event => events.push(event))
    const direct = ref.add(0), other = ref.add(1)
    for (const view of [direct,other]) view.resize(900,900,1)
    ref.reset('live',0)
    const ball = { x:.5,r:.025,confidence:.95 }
    ref.observe(1,{ ...ball,y:.235 },0)
    direct.pose([standing(1)],100)
    other.pose([standing(1)],100)
    ref.observe(0,{ ...ball,y:.53,hit:true },100)
    ref.observe(1,{ ...ball,y:.32,hit:competing },100)
    assert.equal(other.contact(100,true).part,'body')
    assert.ok(other.movingAt(100))
    ref.flush(650)
    assert.deepEqual(events.map(e => e.effect),[competing ? null : 'groin'])
  }
})

test('direct and inferred contacts keep separate ball and pose timestamps', () => {
  const people = bodies([player(1)], 2, 200)
  const ball = { x:.4, y:.375, r:.01, time:350 }
  // The merged snapshot is newer than the individual visible in it.
  const snapshots = [{ time:330, people }]
  for (const c of [nearestContact(people,ball,2), playerInReach(snapshots,ball,2)]) {
    assert.deepEqual(c.hips, { x:.8, y:.5 })
    assert.equal(c.scale, .25)
    assert.equal(c.time, 350)
    assert.equal(c.poseTime, 200)
  }
  assert.equal(playerInReach(snapshots,{ ...ball,time:850 },2), null)
})

test('a short occlusion and ID replacement do not score another touch', () => {
  const before = one(touch(100, player(1)))
  const after = one(touch(1550, player(7,.45,[120,56,51])))
  assert.equal(differentPlayer(before,after), false)
  assert.equal(differentPlayer(before,one(touch(1550,player(7,.45,gray)))), true)
  assert.equal(differentPlayer(before,one(touch(1550,player(7,.75)))), true)
  assert.equal(differentPlayer(before,one(touch(4500,player(7)))), true)
})

test('players observed together keep their identities in matching shirts', () => {
  const before = one(touch(100, player(1), player(2,.7)))
  const after = one(touch(1050, player(2,.44)))
  assert.equal(differentPlayer(before,after), true)
})

test('distinct shirts in disjoint views can confirm a pass despite identical local IDs', () => {
  const before = one(touch(100,player(1)))
  const after = one(touch(720,player(1,.4,gray)), 'phone')
  assert.equal(differentPlayer(before,after), true)
})

test('exposure changes and unreliable shirt samples cannot confirm a pass', () => {
  const before = one(touch(100,player(1)))
  for (const shirt of [[251,106,117], [4,15,34], null]) {
    const after = one(touch(720,player(3,.7,shirt)), 'phone')
    assert.equal(differentPlayer(before,after), null)
  }
})
