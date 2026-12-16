import test from 'node:test'
import assert from 'node:assert/strict'
import { bodies, nearestContact, playerInReach, differentPlayer } from '../public/contact.js'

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
