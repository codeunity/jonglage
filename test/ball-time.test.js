import test from 'node:test'
import assert from 'node:assert/strict'
import { timeOffset } from '../public/ball-time.js'

// Two pinhole views of one trajectory. The phone is higher, tilted down,
// perpendicular to the laptop and has a slower, irregular capture clock.
function samples(phone,offset=0,speed=1) {
  const rows=[]
  const dt=phone ? 97 : 43
  for (let i=0;i*dt<9800;i++) {
    if (i%19===1 || (phone && i%5===3)) continue
    const t=i*dt+(phone ? 13 : 0)+3*Math.sin(.11*i)
    const s=t*speed/1000
    const h=.96+.53*Math.cos(s*8.01)+.17*Math.sin(s*15.3)+.29*Math.sin(s*4.137)
    const u=.96*Math.sin(s*1.21),v=.72*Math.cos(s*1.49)
    const distance=phone ? 4.8-u : 3.2+v
    const x=(phone ? -v : u)/distance
    const pitch=phone ? .43 : -.1
    const y=Math.tan(Math.atan((h-(phone ? 2.45 : .73))/distance)+pitch)+.003*Math.sin(i*2.7)
    const row={t:t-offset+2*Math.sin(i*.97),x,y,z:distance,c:.8}
    if (phone && i%23===8) row.y+=.16
    rows.push(row)
    if (phone && i%3===0) rows.push({...row,t:row.t+40})
  }
  return rows
}

test('clock offset is added to the second capture time despite different rates and repeated images',()=>{
  const a=samples(false)
  for (const lag of [-276,-121,0,78,213]) {
    const b=samples(true,lag)
    const before=structuredClone(b)
    const fit=timeOffset(a,b),reverse=timeOffset(b,a)
    assert.ok(fit && Math.abs(fit.offset-lag)<15,JSON.stringify(fit))
    assert.ok(fit.quality>.7 && fit.quality<=1)
    assert.ok(reverse && Math.abs(fit.offset+reverse.offset)<3)
    assert.deepEqual(b,before)
  }
})

test('timing cannot lock to a brief pass, unrelated flights, or a gap in both views',()=>{
  const a=samples(false),b=samples(true)
  assert.equal(timeOffset(a,[]),null)
  assert.equal(timeOffset(a,b.filter(p=>p.t<1700)),null)
  assert.equal(timeOffset(a,samples(true,0,1.43)),null)
  assert.equal(timeOffset(a,b.map(p=>({...p,t:p.t+30000}))),null)
  assert.equal(timeOffset(a,b.map(p=>({...p,c:.22}))),null)
  assert.equal(timeOffset(a,b.map(p=>({...p,y:.34}))),null)
  assert.equal(timeOffset(a,b.map(p=>({...p,t:100}))),null)
  assert.equal(timeOffset(a,samples(true,365)),null)
})

test('repeating identical bounces with several equally plausible delays are ambiguous',()=>{
  const a=Array.from({length:200},(_,i)=>({t:i*25,x:0,y:.08*Math.sin(i*Math.PI/6),z:4,c:.8}))
  assert.equal(timeOffset(a,a.map(p=>({...p,t:p.t+50}))),null)
})
