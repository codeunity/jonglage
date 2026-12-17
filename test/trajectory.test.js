import test from 'node:test'
import assert from 'node:assert/strict'
import { Flight, SharedFlight } from '../public/trajectory.js'

const fit={tx:0,tz:0,scale:1,cos:1,sin:0,quality:1}
const fix=(time,x,y=1,z=3)=>({fit,primary:true,time,ball:[x,y,z,.9]})

test('predict only from two timely observations, stop before a bounce or extended loss',()=>{
  const f=new Flight()
  f.measure([0,1,3,.8],100)
  assert.equal(f.predict(130),null)
  f.measure([.2,1.3,3,.8],200)
  const p=f.predict(300)
  assert.deepEqual(p,[.4,1.502,3,0])
  assert.deepEqual(f.predict(300),p)
  assert.equal(f.predict(381),null)
  f.measure([0,.5,3,.8],700)
  f.measure([0,.09,3,.8],800)
  assert.equal(f.predict(900),null)
})

test('repeated packets cannot extend a projection or become new measured points',()=>{
  const f=new SharedFlight()
  f.sample([fix(0,0)],0)
  const next=fix(100,.22)
  f.sample([next],100)
  const predicted=f.sample([next],150)
  assert.ok(predicted.ballEstimated)
  assert.ok(predicted.ball[0]>.2)
  assert.equal(f.time,100)
  assert.equal(f.sample([next],300).ball,null)
})

test('a mismatched phone cannot pull the ball from a continuous laptop arc to a sock',()=>{
  const f=new SharedFlight()
  f.sample([fix(0,0)],0)
  f.sample([fix(100,.25)],100)
  const sock={...fix(135,2,.08,6),primary:false}
  assert.ok(f.sample([sock],150).ballEstimated)
  const measured=f.sample([sock,fix(200,.48)],200)
  assert.ok(!measured.ballEstimated)
  assert.ok(Math.abs(measured.ball[0]-.48)<.1)
  assert.equal(measured.ball[1],1)
})

test('a distant sighting beyond the room needs a supported bearing and is labelled estimated',()=>{
  const f=new SharedFlight()
  const far={...fix(100,0,1,9),primary:false,fit:{...fit,tz:8,cos:-1}}
  assert.equal(f.sample([far],100).ball,null)
  const k=[]
  k[23]=[0,.85,3]
  const frame=f.sample([{...far,time:150}],150,[{k}])
  assert.ok(frame.ballEstimated)
  assert.deepEqual(frame.ball,[0,1,3,0])
  assert.equal(f.time,undefined)
})

test('simultaneous observations constrain depth but an old packet cannot shift it',()=>{
  const phone={...fix(200,0,1,3),primary:false,fit:{...fit,cos:0,sin:-1,tx:-3,tz:3}}
  const both=new SharedFlight().sample([phone,fix(200,0,1,3.8)],200)
  assert.ok(both.ball[2]>3 && both.ball[2]<3.5)
  const stale=new SharedFlight().sample([phone,fix(420,0,1,3.8)],420)
  assert.equal(stale.ball[2],3.8)
})

test('two supported bearings can bridge a short loss without becoming a measured flight',()=>{
  const f=new SharedFlight()
  const k=[]
  k[23]=[0,.85,3]
  const sighting=(t,y)=>({...fix(t,0,y,9),primary:false,fit:{...fit,tz:8,cos:-1}})
  f.sample([sighting(100,2)],100,[{k}])
  f.sample([sighting(200,2.1)],200,[{k}])
  const next=f.sample([],270)
  assert.equal(next.ball[3],0)
  assert.ok(next.ballEstimated)
  assert.equal(f.time,undefined)
  assert.equal(f.sample([],390).ball,null)
  assert.equal(f.sample([fix(400,0)],400).ball[3],.9)
  assert.equal(f.sample([],540).ball,null)
})
