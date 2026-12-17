import test from 'node:test'
import assert from 'node:assert/strict'
import { calibrate } from '../public/calibrate.js'
import { atTime, intersectRays } from '../public/ball-geometry.js'
import { BallCalibration, CalibrationWorker, projectPhone, readRays, stereoDepth } from '../public/calibration.js'
import { CombinedRoom } from '../public/fusion.js'
import { Room, Timeline } from '../public/space.js'

// Generate independent pinhole camera images. Hidden ground truth includes
// a higher phone, a downward pitch, roll, and a different effective lens.
const reference=[0,0,0,0,0,0,1]
const phone=[3,1.42,3.1,1.36,-.31,-.14,.91]
function position(t) {
  return [1.25*Math.sin(t/705)+.14*Math.sin(t/127),
    .55+.72*Math.cos(t/216+Math.sin(t/620)*.82)+.23*Math.sin(t/531),
    3.7+.8*Math.cos(t/483)]
}
function exposure(t,camera) {
  const [tx,ty,tz,yaw,pitch,roll,focal]=camera
  const [x,y,z]=position(t)
  const right=(x-tx)*Math.cos(yaw)+(z-tz)*Math.sin(yaw)
  const ahead=(z-tz)*Math.cos(yaw)-(x-tx)*Math.sin(yaw)
  const up=(y-ty)*Math.cos(pitch)-ahead*Math.sin(pitch)
  const d=((y-ty)*Math.sin(pitch)+ahead*Math.cos(pitch))/focal
  return {t,x:(right*Math.cos(roll)+up*Math.sin(roll))/d,
    y:(up*Math.cos(roll)-right*Math.sin(roll))/d,z:d,c:.92}
}
function flight(camera,offset=0) {
  return Array.from({length:270},(_,i)=>({...exposure(i*50,camera),t:i*50-offset}))
}
const a=flight(reference),b=flight(phone,95)

test('ball-only calibration recovers pose, lens ratio and time, then triangulates a new sighting',()=>{
  const f=calibrate(a,b)
  assert.ok(f && Math.abs(f.offset-95)<6)
  assert.ok(f.support>.95 && f.error<.02)
  for (const [i,v] of f.pose.entries()) assert.ok(Math.abs(v-phone[i])<.04)
  const x=exposure(16321,reference),y=exposure(16321,phone)
  // Triangulation does not use either apparent radius for the crossing.
  const hit=intersectRays(f,{...x,z:x.z*1.3},{...y,z:y.z*.6})
  assert.ok(hit.miss<.02 && Math.abs(hit.z-x.z)<.03)
})

test('occasional false detections and radius jitter cannot dominate both rays',()=>{
  const noisy=(list,phase)=>list.map((p,i)=>({...p,z:p.z*(1+.14*Math.sin((i+phase)*1.164))}))
  const other=noisy(b,10)
  for (let i=4;i<other.length;i+=10) { other[i].y+=.36;other[i].x-=.21 }
  const fit=calibrate(noisy(a,0),other)
  assert.ok(fit && Math.abs(fit.offset-95)<20)
  assert.ok(fit.error<.1 && Math.abs(fit.pose[3]-phone[3])<.14)
})

test('a tilted phone alone can place its own measurement in the reference room',()=>{
  const fit=calibrate(a,b),ray=exposure(16570,phone),room=new Room(1)
  const [x,y,z]=position(ray.t)
  const point=projectPhone(fit,{ray,ball:[0,0,ray.z,.91]},room)
  assert.ok(Math.hypot(point.position[0]-x,point.position[1]-room.cameraHeight-y,point.position[2]-z)<.05)
  assert.ok(Math.abs(point.height-room.cameraHeight-phone[1])<.03)
  assert.ok(!point.triangulated)
})

test('static, brief, collinear, nearly parallel and unrelated views fail closed',()=>{
  assert.equal(calibrate(a,b.slice(0,20)),null)
  assert.equal(calibrate(a,b.map(r=>({...r,x:0}))),null)
  assert.equal(calibrate(a,b.map(r=>({...b[0],t:r.t}))),null)
  assert.equal(calibrate(a,flight([.2,0,0,.01,0,0,1])),null)
  assert.equal(calibrate(a,b.map(r=>({...exposure(1.7*r.t,phone),t:r.t}))),null)
  assert.equal(atTime([a[0],a[9]],200),undefined)
})

test('only independent detector sightings train the rig and the history expires',()=>{
  const room=new Room(1)
  const marker={x:.38,y:.77,r:.018,confidence:.85}
  const cam={rays:[],readAt:-Infinity,log:new Timeline()}
  for (let t=0;t<400;t+=50) {
    cam.log.add(room.step(t,null,t<100 ? marker : t===100 ? {...marker,x:.41} :
      t===150 ? {...marker,x:.43,confidence:.4} : null))
  }
  readRays(cam,400)
  readRays(cam,410)
  assert.deepEqual(cam.rays.map(r=>r.t),[0,100])
  assert.ok(cam.rays[0].y<0)
  assert.equal(cam.log.frames[0].ball[1],.082)
  readRays(cam,27000)
  assert.equal(cam.rays.length,0)
})

test('a late solver response cannot bring back a moved camera',()=>{
  const tracker=new BallCalibration(),fit=calibrate(a,b)
  let answer
  tracker.update(a,b,13500,{submit(x,y,done){answer=done}})
  tracker.reset(13600)
  answer(fit)
  assert.equal(tracker.pending,null)
  assert.equal(tracker.fit,null)
})

test('sustained disagreement retires a fit, then a different camera can recalibrate',()=>{
  const tracker=new BallCalibration(),worker=new CalibrationWorker()
  const x=[],y=[]
  const other=[-3.1,.38,3.8,-Math.PI/2,-.08,.04,1]
  for (let i=0;i<500;i++) {
    const t=i*50
    x.push(exposure(t,reference))
    y.push(exposure(t,i<240 ? phone : other))
    tracker.update(x,y,t,worker)
    if (i===239) assert.ok(tracker.fit && tracker.fit.pose[0]>2)
    if (i===275) assert.equal(tracker.fit,null)
  }
  assert.ok(tracker.fit && tracker.fit.pose[0]<-2.8)
})

test('triangulated range preserves the current bearing, backs off on conflict and expires',()=>{
  const frame={t:140,ray:a[1],sight:[0,1,0],ball:[.3,1.2,3,.86]}
  const view=(z,time)=>({calibration:{hit:{time,z,x:a[1],sine:1,miss:.01}}})
  const good=view(3.65,130)
  const point=stereoDepth([good],frame)
  assert.ok(point.triangulated && point.ball[2]>3.5)
  assert.ok(Math.abs(point.ball[0]/point.ball[2]-.1)<1e-8)
  assert.equal(stereoDepth([good,view(2.4,130)],frame),undefined)
  assert.equal(stereoDepth([good],{...frame,t:300}),undefined)
  assert.deepEqual(frame.ball,[.3,1.2,3,.86])
})

test('combined room calibrates independent phone views without players and drops a rotated phone',()=>{
  const room=new CombinedRoom()
  const views=new Map(['laptop','A','B'].map(id=>[id,{id,name:id,epoch:0,log:new Timeline(),room:new Room(1.78)}]))
  const cams=[reference,phone,[-3.1,.38,3.8,-Math.PI/2,-.08,.04,1]]
  let frame,n=0
  for (let t=0;t<=15000;t+=50) {
    if (t===15000) {
      views.get('A').epoch++
      views.get('A').log=new Timeline()
    }
    let i=0
    for (const view of views.values()) {
      const {x,y,z,c}=exposure(t,cams[i++])
      const {aspect,focal}=view.room
      view.log.add(view.room.step(t,null,{x:.5+focal*x/aspect,y:.5-focal*y,r:.082*focal/(aspect*z),confidence:c}))
    }
    frame=room.capture(views,t)
    if (frame.triangulated) n++
    if (t===14950) assert.equal(frame.fusion.cameras.filter(c=>c.calibration).length,2)
  }
  assert.ok(n>100)
  assert.deepEqual(frame.fusion.cameras.filter(c=>c.calibration).map(c=>c.name),['B'])
})
