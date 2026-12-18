import test from 'node:test'
import assert from 'node:assert/strict'
import { Floor } from '../public/floor.js'

function descent() {
  const floor = new Floor()
  const send = (time,x,y,r=.02) => floor.observe({x,y,r,confidence:.85},time,1)
  send(0,.5,.3)
  send(100,.5,.39)
  send(200,.5,.5)
  return {floor,send}
}

test('an unrelated stationary target after a gap cannot inherit a descent or end a rally',()=>{
  const floor=new Floor()
  floor.airborne=true
  floor.landings=[{x:.5,y:.90,r:.046,time:0}]
  const sample=(time,y,r)=>floor.observe({x:.5,y,r,confidence:.9},time,9/16)
  for (let t=0;t<=200;t+=50) sample(t,.515,.018)
  for (let i=0;i<18;i++) assert.equal(sample(435+i*50,Math.min(.86+i*.015,.90),.046),null)
  assert.equal(floor.samples[0].time,435)
})

test('a roll after a long occlusion ends the round at its measured landing', () => {
  const {send} = descent()
  assert.equal(send(1500,.34,.88,.024),null)
  assert.equal(send(1600,.32,.955,.025),null)
  assert.deepEqual(send(1800,.27,.95,.016),{time:1600,resting:true,hidden:true})
  assert.equal(send(1900,.24,.95,.016),null)
})

test('a kick after a long occlusion is still in play', () => {
  const {send} = descent()
  send(1500,.34,.88,.024)
  send(1600,.32,.955,.025)
  assert.equal(send(1800,.27,.7,.016),null)
})

test('a hidden drop can settle after a small hop near known ground', () => {
  for (const hop of [true,false]) {
    const {floor,send} = descent()
    floor.landings = [{x:.56,r:.02,y:.96,time:180}]
    send(650,.54,hop ? .95 : .865)
    send(800,.55,.912)
    send(950,.58,.95)
    send(1050,.58,.944)
    const result = send(1100,.581,.941)
    assert.deepEqual(result,hop ? {time:950,resting:true,hidden:true} : null)
  }
})
