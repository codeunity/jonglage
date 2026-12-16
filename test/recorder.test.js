import test from 'node:test'
import assert from 'node:assert/strict'
import { TrackingLog } from '../public/recorder.js'
import { Referee } from '../public/referee.js'

async function rows(log) {
  const text = await new Blob([...log.chunks,log.buffer]).text()
  return text.trim().split('\n').map(line => JSON.parse(line))
}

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
