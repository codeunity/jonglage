import test from 'node:test'
import assert from 'node:assert/strict'
import { Athlete } from '../public/athlete.js'
import { playerMetrics } from '../tools/players.mjs'

function joints(x=0,z=3) {
  const k=[]
  for (const [i,y] of [[11,1.42],[23,.91],[25,.49],[27,.08]]) {
    k[i]=[x-.13,y,z]
    k[i+1]=[x+.13,y,z]
  }
  return k
}

test('a change of camera can reverse handedness without moving the kick to the opposite leg',()=>{
  const actor=new Athlete()
  actor.update(joints(),0)
  const k=joints()
  for (const i of [11,23,25,27]) [k[i],k[i+1]]=[k[i+1],k[i]]
  k[26]=[-.2,.83,2.61]
  k[28]=[-.25,.78,2.18]
  const kick=actor.update(k,80)
  assert.ok(kick[11][0]<kick[12][0])
  assert.ok(kick[27][1]>.73 && kick[27][2]<2.31)
  assert.ok(kick[28][1]<.14)
  assert.equal(actor.update(joints(),30),kick)
  assert.equal(actor.update(joints(),80),kick)
  const gone=joints()
  gone[27]=null
  assert.equal(actor.update(gone,160)[27],null)
  assert.deepEqual(actor.update(joints(2),500),joints(2))
})

test('steady stance jitters less without losing a sustained step across the room',()=>{
  const actor=new Athlete(), measured=[], displayed=[]
  for (let i=0;i<36;i++) {
    const t=i*75, x=i<20 ? 0 : (i-20)*.1
    const k=joints(x,3+(i%2 ? .05 : -.05))
    k[25][1]+=i%2 ? .04 : -.04
    measured.push({t,players:[{id:1,k}]})
    displayed.push({t,players:[{id:1,k:actor.update(k.slice(),t)}]})
  }
  const a=playerMetrics(measured),b=playerMetrics(displayed)
  assert.ok(b.pelvisJitterP95Cm<.65*a.pelvisJitterP95Cm)
  assert.ok(b.limbVariationP95Cm<.5*a.limbVariationP95Cm)
  assert.ok(displayed.at(-1).players[0].k[23][0]>1.28)
})

test('the metric excludes holds, cuts and faded poses from motion differences',()=>{
  const f=(t,x,extra={})=>({t,players:[{id:1,k:joints(x),seenAt:t,...extra}]})
  const frames=[f(0,0),f(40,5,{seenAt:0}),f(80,.2),f(100,3,{faded:true}),f(120,.3),
    {...f(150,4),cut:true},f(230,4),f(280,4)]
  const report=playerMetrics(frames)
  assert.equal(report.pelvisJitterP95Cm,0)
  assert.equal(report.freshPlayersMean,.875)
  assert.equal(report.playerIds,1)
  assert.equal(report.anklesSeenPct,100)
  assert.ok(Object.values(playerMetrics([])).every(n=>n===0))
})
