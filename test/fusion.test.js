import test from 'node:test'
import assert from 'node:assert/strict'
import { setupFusion } from '../public/fusion.js'
import { Timeline } from '../public/space.js'

// Each camera sees the room from a different direction, with its own
// unrelated local IDs. The phone on the left looks along positive X.
const rotate = ([x,y,z],i) => i===1 ? [3-z,y,4+x] : i===2 ? [z-3,y,4-x] : [x,y,z]
function person(i,id,x,z,t) {
  const k=[]
  for (const [j,y] of [[11,1.4],[23,.9]]) {
    k[j]=rotate([x-.14,y,z],i)
    k[j+1]=rotate([x+.14,y,z],i)
  }
  return {id,k,seenAt:t}
}

function setup(n=3) {
  const devices=Array.from({length:n},(_,i)=>({
    name:i ? 'Phone '+i : 'Laptop',id:i ? String(i) : 'laptop',epoch:0,log:new Timeline()
  }))
  const ref={views:new Map(devices.map(v=>[v.id,v]))}
  const room=setupFusion(ref)
  function show(t,groups=[],ball=null) {
    for (const [i,v] of devices.entries()) {
      if (groups[i]===null) continue
      const players=(groups[i] ?? []).map(args=>person(i,...args,t))
      const b=typeof ball==='function' ? ball(i) : ball
      v.log.add({t,players,anchored:true,ball:b && [...rotate(b,i),.9]})
    }
    return ref.captureCombined(t)
  }
  function calibrate() {
    for (let i=0;i<60;i++) show(100*i,[],[1.4*Math.sin(i*.22),1+Math.sin(i*.3)*.65,3+Math.cos(i*.22)])
    assert.equal(room.log.frames.at(-1).fusion.aligned,n)
  }
  return {ref,room,devices,show,calibrate}
}

test('one player on both phones fills a laptop blind spot exactly once',()=>{
  const {ref,devices,show,calibrate}=setup()
  calibrate()
  let frame
  for (let t=6000;t<=6900;t+=100) frame=show(t,[
    [[1,-1.2,2],[2,1.2,2],[3,-1.1,4.2]],
    [[1,1.3,4.4],[5,-1.2,2]],
    [[8,1.3,4.4]]
  ])
  assert.equal(frame.players.length,4)
  assert.equal(frame.fusion.estimated,0)
  assert.equal(frame.fusion.cameras.length,3)
  const id=(i,n)=>ref.resolvePlayer(devices[i],n,6900)?.id
  assert.ok(id(1,1))
  assert.equal(id(1,1),id(2,8))
  assert.equal(id(0,1),id(1,5))
  assert.notEqual(id(1,1),id(0,1))
  const fourth=frame.players.find(p=>p.id===id(1,1))
  assert.equal(fourth.views,2)
  assert.ok(Math.abs(fourth.k[23][2]-4.4)<.02)
  frame=show(7000,[[[4,1.3,4.4]],[],[]])
  assert.equal(frame.players.length,4)
  assert.equal(frame.players.find(p=>p.id===fourth.id).views,3)
})

test('stale poses fade then expire and cannot establish a measured touch',()=>{
  const {ref,room,devices,show,calibrate}=setup(2)
  calibrate()
  let last
  for (let t=6000;t<7600;t+=100) last=show(t,[[],[[8,.3,3]]])
  const id=last.players[0].id
  const held=show(8200)
  assert.equal(held.fusion.estimated,1)
  assert.equal(held.players[0].id,id)
  assert.equal(ref.resolvePlayer(devices[1],8,8200),null)
  assert.equal(room.capture(ref.views,8200),undefined)
  assert.equal(show(9600).players.length,0)
  assert.equal(show(9700,[[[10,.32,3]]]).players[0].id,id)
})

test('only an ongoing foreground overlap can extend a faded player, never a scoring link',()=>{
  for (const occluded of [true,false]) {
    const {ref,devices,show,calibrate}=setup(2)
    calibrate()
    let frame
    for (let t=6000;t<=8300;t+=100) {
      frame=show(t,[[[1,0,2],[2,occluded ? .1 : 1.4,4]],[]])
    }
    assert.equal(frame.players.length,2)
    for (let t=8400;t<=11200;t+=100) frame=show(t,[[[1,0,2]],[]])
    assert.equal(frame.players.length,occluded ? 2 : 1)
    assert.equal(frame.fusion.estimated,occluded ? 1 : 0)
    assert.equal(ref.resolvePlayer(devices[0],2,11200),null)
    for (let t=11300;t<=12000;t+=100) frame=show(t,[[[1,0,2]],[]])
    assert.equal(frame.players.length,1)
  }
})

test('a rotation, disconnect or reference change cannot leave usable stale links',()=>{
  const {ref,devices,show,calibrate}=setup(2)
  calibrate()
  let first
  for(let t=6000;t<=6700;t+=100) first=show(t,[[[1,0,3]],[[2,0,3]]])
  assert.ok(ref.resolvePlayer(devices[1],2,6600))
  devices[1].epoch++
  devices[1].log=new Timeline()
  assert.equal(show(6800,[[[1,0,3]],[[2,-1,3]]]).fusion.aligned,1)
  assert.equal(ref.resolvePlayer(devices[1],2,6600),null)
  ref.views.delete('laptop')
  let last
  for(let t=6900;t<=7300;t+=100) last=show(t,[null,[[1,0,3]]])
  assert.equal(last.fusion.primary,'Phone 1')
  assert.equal(last.fusion.sources,1)
  assert.notEqual(last.players[0].id,first.players[0].id)
  assert.equal(ref.resolvePlayer(devices[0],1,6600),null)
})

test('unregistered cameras and repeated stationary phone patches cannot add a phantom ball',()=>{
  const {show,calibrate}=setup(2)
  assert.equal(show(-100,[[],[[1,0,3]]],i=>i ? [1,1,2] : null).fusion.aligned,1)
  calibrate()
  let frame
  for (let t=6000;t<=6500;t+=100) frame=show(t,[],i=>i ? [.7,.1,3] : null)
  assert.equal(frame.ball,null)
  frame=show(6600,[],i=>i ? [.5,.55,3] : null)
  assert.deepEqual(frame.ball,[.5,.55,3,.9])
})

test('two people seen together remain separate even wearing the same colours',()=>{
  const {show,calibrate}=setup(2)
  calibrate()
  let frame
  for(let t=6000;t<=7000;t+=100) {
    const dx=Math.max(.31,1-(t-6000)/700)
    frame=show(t,[[[1,-dx,3],[2,dx,3]],[[2,-dx,3],[1,dx,3]]])
  }
  assert.equal(frame.players.length,2)
  assert.ok(frame.players.every(p=>p.views===2))
})

test('correct remote hip bias during a handoff without certifying a distant scoring match',()=>{
  const {ref,devices,show,calibrate}=setup(2)
  calibrate()
  let frame
  for (let t=6000;t<=8600;t+=100) frame=show(t,[[[1,0,3]],[[7,.86,3]]])
  assert.equal(frame.players.length,1)
  const id=frame.players[0].id
  assert.equal(ref.resolvePlayer(devices[1],7,8600),null)
  for (let t=8700;t<=9600;t+=100) frame=show(t,[[],[[7,.86,3]]])
  assert.equal(frame.players.length,1)
  assert.equal(frame.players[0].id,id)
  const {k}=frame.players[0]
  assert.ok(Math.abs((k[23][0]+k[24][0])/2)<.15)
  assert.equal(ref.resolvePlayer(devices[1],7,9600),null)
})

test('a short range disagreement cannot split a stable track into two players',()=>{
  const {show,calibrate}=setup(2)
  calibrate()
  let frame
  for (let t=6000;t<=7600;t+=100) frame=show(t,[[[1,0,3]],[[2,0,3]]])
  const id=frame.players[0].id
  for (const [i,x] of [.5,1,1.45,1.6,1.65,1.6,1.55,1.5,1,.5,0].entries()) {
    frame=show(7700+i*100,[[[1,0,3]],[[2,x,3]]])
    assert.deepEqual(frame.players.map(p=>p.id),[id])
  }
})

test('one hidden teammate keeps their ID while a nearby teammate remains visible',()=>{
  const {show}=setup(1)
  let frame
  for (let t=0;t<=1000;t+=100) frame=show(t,[[[1,-.31,3],[2,.31,3]]])
  const ids=frame.players.map(p=>p.id)
  assert.equal(ids.length,2)
  for (let t=1100;t<=1600;t+=100) frame=show(t,[[[1,-.31,3]]])
  assert.deepEqual(frame.players.map(p=>p.id),ids)
  assert.equal(frame.players[1].faded,true)
  frame=show(1700,[[[1,-.31,3],[2,.31,3]]])
  assert.deepEqual(frame.players.map(p=>p.id),ids)
  assert.ok(frame.players.every(p=>!p.faded))
})
