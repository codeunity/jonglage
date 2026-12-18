import test from 'node:test'
import assert from 'node:assert/strict'
import { combinedOrbit, Stage } from '../public/scene.js'

// Two players line up with the original orbit, one metre apart in depth.
const player=(x,z)=>({k:{23:[x,.9,z]}})
const frames=[{fusion:{},players:[
  player(0,3.45),player(Math.sin(.32),3.45+Math.cos(.32)),
  player(-1,2.2),player(1,2)
]}]

test('combined replay opens at an angle that separates overlapping teammates',()=>{
  const yaw=combinedOrbit(frames)
  const horizontalSeparation=Math.abs(Math.sin(.32-yaw))
  assert.ok(horizontalSeparation>.5)
  assert.ok(Number.isFinite(combinedOrbit([])))
  assert.equal(combinedOrbit([{players:[]},...frames]),yaw)
})

test('the starting angle stays fixed across playback, manual rotation and Top',()=>{
  // A zero-size canvas exercises the real orbit selection without drawing.
  const stage=Object.assign(Object.create(Stage.prototype),{canvas:{clientWidth:0,clientHeight:0}})
  stage.home()
  stage.draw(frames,0)
  const initial=stage.yaw
  assert.equal(initial,combinedOrbit(frames))
  const changed=[{fusion:{},players:[player(-1,3),player(1,3)]}]
  stage.draw(changed,0)
  assert.equal(stage.yaw,initial)
  stage.yaw=-.73
  stage.draw(frames,0)
  assert.equal(stage.yaw,-.73)
  stage.home(true)
  stage.draw(frames,0)
  assert.equal(stage.tilt,1.53)
  stage.home()
  stage.draw([{players:[]}],0)
  assert.equal(stage.yaw,.32)
})
