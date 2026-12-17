import test from 'node:test'
import assert from 'node:assert/strict'
import { RelayClock } from '../public/relay-clock.js'

test('phone observations use the present wall clock and share one anchor across sockets',()=>{
  const utc=1_800_000_000_000
  const anchor=utc+174
  let probes=0,now=4000
  const clock=new RelayClock(()=>{probes++;return now+anchor})
  const capturedAt=now+anchor-65
  assert.equal(capturedAt-clock.origin(now),3935)
  for (const delay of [5,60,130,320]) {
    assert.equal(capturedAt-clock.origin(now+delay),3935)
  }
  assert.equal(probes,1)
  assert.equal(capturedAt-120-clock.origin(now+320),3815)
})

test('timer jitter or one bad reading cannot shift a camera but a persistent clock step can',()=>{
  let now,skew,base=1_800_000_000_000
  const clock=new RelayClock(()=>base+now+skew)
  const anchors=[0,-1,1,71,0,-1,110,110,111,109,0,0].map((s,i)=>{
    now=i*1100
    skew=s
    return clock.origin(now)-base
  })
  assert.deepEqual(anchors,[0,0,0,0,0,0,0,110,110,110,110,0])
})
