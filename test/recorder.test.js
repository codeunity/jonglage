import test from 'node:test'
import assert from 'node:assert/strict'
import { calibrationCaption, TrackingLog, SessionRecorder } from '../public/recorder.js'
import { Referee } from '../public/referee.js'

async function rows(log) {
  const text = await new Blob([...log.chunks,log.buffer]).text()
  return text.trim().split('\n').map(line => JSON.parse(line))
}

function fixture(t,getTracking) {
  const states=[], downloads=[], completions=[], logs=[]
  let clip=0
  const ctx={fillText(){},fillRect(){},measureText:()=>({width:45})}
  class Canvas {
    captureStream() { return {getTracks:()=>[]} }
    getContext() { return ctx }
  }
  class Encoder {
    start() { this.state='recording'; this.onstart() }
    stop() {
      this.state='inactive'
      this.ondataavailable({data:new Blob(['clip'+(++clip)],{type:'video/webm'})})
      completions.push(this.onstop())
    }
  }
  for (const [name,value] of Object.entries({
    MediaRecorder:Encoder,HTMLCanvasElement:Canvas,
    document:{createElement:tag=>tag==='canvas' ? new Canvas() : {click(){downloads.push(this)}}}
  })) {
    const old=Object.getOwnPropertyDescriptor(globalThis,name)
    Object.defineProperty(globalThis,name,{value,configurable:true})
    t.after(()=>old ? Object.defineProperty(globalThis,name,old) : delete globalThis[name])
  }
  t.mock.method(URL,'createObjectURL',blob=>blob)
  t.mock.method(URL,'revokeObjectURL',()=>{})
  t.mock.timers.enable({apis:['setTimeout','setInterval']})
  const recorder=new SessionRecorder({getViews:()=>[],getScore:()=>({score:0}),getTracking,
    onState(active,log) {
      states.push(active)
      if (active) logs.push(log)
    },onError:assert.fail})
  return {recorder,states,downloads,completions,logs}
}

test('recording continues past five minutes, stops at fifteen and can end early',t=>{
  const {recorder,states,downloads}=fixture(t,()=>null)
  recorder.start()
  t.mock.timers.tick(899999)
  assert.equal(recorder.active,true)
  t.mock.timers.tick(1)
  assert.equal(recorder.active,false)
  recorder.start()
  t.mock.timers.tick(1000)
  recorder.stop()
  t.mock.timers.tick(900000)
  assert.deepEqual(states,[true,false,true,false])
  assert.equal(downloads.length,2)
  assert.ok(downloads.every(d=>d.download.endsWith('.webm')))
})

test('each stop downloads one archive even if the next take starts before packaging finishes',async t=>{
  let take=0
  const {recorder,states,downloads,completions,logs}=fixture(t,()=>({take:++take}))
  recorder.start()
  logs[0].write('score',{score:11})
  recorder.stop()
  recorder.start()
  logs[1].write('score',{score:22})
  t.mock.timers.tick(900000)
  assert.equal(recorder.saving,2)
  await Promise.all(completions)
  assert.equal(recorder.saving,0)
  assert.deepEqual(states,[true,false,true,false])
  assert.equal(downloads.length,2)
  for (const {download,href} of downloads) {
    assert.match(download,/\.zip$/)
    assert.equal(href.type,'application/zip')
    const text=await href.text()
    const [,id]=text.match(/clip([12])/)
    assert.ok(text.includes('"take":'+id))
    assert.ok(text.includes('"score":'+id+id))
    for (const type of ['start','score','stop']) assert.equal(text.split('"type":"'+type+'"').length,2)
  }
})

test('camera health distinguishes a stalled tracker from fresh empty poses and omits device identifiers',async()=>{
  const log=new TrackingLog({})
  const view={name:'Phone 2',width:720,height:1280,epoch:1,poses:[],frameTime:80,state:'ready',
    stats:{fps:29,poseFps:1,poseMs:680,deviceId:'private'}}
  log.input(view,'ball',80,null)
  log.health(view,100)
  log.health(view,300)
  view.poses.push({time:1000,people:[]})
  log.health(view,1100)
  view.state='loading'
  log.health(view,1120)
  const health=(await rows(log)).filter(r=>r.type==='cameraStatus')
  assert.deepEqual(health.map(h=>h.poseAgeMs),[null,100,120])
  assert.equal(health[0].frameAgeMs,20)
  assert.equal(health[0].poseMs,680)
  assert.ok(!JSON.stringify(health).includes('private'))
})

test('video and local log retain actual camera fit states and exposure times',async()=>{
  const log=new TrackingLog({})
  const fit={samples:32,offset:99,error:.06,support:.91}
  const cameras=[{name:'Laptop'},{name:'Phone 1',calibration:fit}]
  const pending=[{name:'Phone 2',state:'collecting',pairs:10}]
  const fusion={primary:'Laptop',sources:3,aligned:2,cameras,pending}
  const frame={t:100,fusion}
  assert.equal(calibrationCaption(frame,120),'2/3 aligned · Phone 1 +99 ms · Phone 2 10/24')
  assert.equal(calibrationCaption(frame,1150),'Waiting for camera data')
  log.calibration(frame)
  log.calibration({...frame,t:150})
  const delayedStereo=[{name:'Phone 1',time:101,target:100,depth:3.1,weight:.72}]
  log.calibration({...frame,t:240,delayedStereo})
  log.calibration({...frame,t:1100,triangulated:true,ball:[0,1,3,.9]})
  pending[0].state='mismatch'
  assert.match(calibrationCaption(frame,120),/check view/)
  log.calibration({...frame,t:1200})
  log.finish()
  const records=await rows(log)
  assert.deepEqual(records.map(r=>r.type),
    ['start','calibration','stereoMatch','calibration','triangulation','calibration','stop'])
  assert.deepEqual(records[1].cameras[1].calibration,fit)
  assert.equal(records[1].pending[0].state,'collecting')
  assert.equal(records[2].time,101)
  assert.equal(records[2].received,240)
  assert.equal(records[5].pending[0].state,'mismatch')
})

test('recorded inputs retain capture times and the original decision across camera rotation',async () => {
  const ref = new Referee(() => {})
  const view = ref.add('connection-id')
  view.name = 'Phone 1'
  view.resize(1280,720,1)
  ref.team = false
  ref.reset('live',0)
  const log = ref.trace = new TrackingLog({team:false})
  const ball = {x:.44,y:.5,r:.018,confidence:.95,hit:true}
  ref.observe('connection-id',ball,100)
  ball.x = .99
  view.pose([],80)
  ref.flush(650)
  view.resize(720,1280,2)
  ref.observe('connection-id',null,700)
  log.finish()
  const records = await rows(log)
  assert.deepEqual(records.map(r => r.type),['start','camera','ball','pose','decision','camera','ball','stop'])
  assert.equal(records[2].time,100)
  assert.equal(records[2].value.x,.44)
  assert.equal(records[3].time,80)
  assert.equal(records[4].kind,'count')
  assert.equal(records[4].time,100)
  assert.equal(records[1].camera,records[5].camera)
  assert.equal(records[5].width,720)
  assert.equal(records[6].value,null)
  assert.ok(records.every((r,i) => !i || r.at >= records[i-1].at))
  assert.ok(!JSON.stringify(records).includes('connection-id'))
  assert.equal(log.views.size,0)
})

test('the tracking log preserves order and complete lines across batch boundaries',async () => {
  const log = new TrackingLog({team:true})
  const camera = {name:'Laptop',width:1280,height:720,epoch:0}
  for (let i=0;i<3500;i++) log.input(camera,'ball',i,{x:.1,y:.3,r:.025})
  log.finish()
  assert.ok(log.chunks.length > 0)
  const samples = (await rows(log)).filter(r => r.type === 'ball')
  assert.equal(samples.length,3500)
  assert.ok(samples.every((r,i) => r.time === i))
})
