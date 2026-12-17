import test from 'node:test'
import assert from 'node:assert/strict'
import { isReplayLink, replayFiles, replayTarget } from '../public/lab.js'

const camera=end=>({frames:[{t:end}],events:[]})
const files=replayFiles({
  ...camera(10000),combined:camera(9800),angles:[camera(9900)],
  archive:[camera(72000),{...camera(64000),combined:camera(64100)},camera(35000)]
})

test('direct review links prefer the combined angle and preserve the original archive order',()=>{
  assert.deepEqual(replayTarget(files,'#replay'),{id:'file/combined',at:null})
  const views=['file/combined','file/archive1','file/archive2/combined','file/archive3']
  views.forEach((id,index)=>{
    const hash='#replay/'+(index+1)
    assert.ok(isReplayLink(hash))
    assert.deepEqual(replayTarget(files,hash),{id,at:null})
  })
})

test('a time link seeks to milliseconds within the chosen recording, including zero and the end',()=>{
  assert.deepEqual(replayTarget(files,'#replay/3/54.321'),{id:'file/archive2/combined',at:54321})
  assert.equal(replayTarget(files,'#replay/2/0').at,0)
  assert.equal(replayTarget(files,'#replay/3/110').at,64100)
  assert.equal(replayTarget(files,'#replay/4/1.2349').at,1235)
})

test('broken links stay in camera-free review mode and never shift a session number',()=>{
  for (const hash of ['#replay/0','#replay/not-a-number','#replay/5','#replay/2/-5','#replay/1/1e9']) {
    assert.ok(isReplayLink(hash))
    assert.equal(replayTarget(files,hash),null)
  }
  const gap=replayFiles({...camera(5000),archive:[null,camera(9000)]})
  assert.equal(replayTarget(gap,'#replay/2'),null)
  assert.equal(replayTarget(gap,'#replay/3').id,'file/archive2')
  assert.equal(isReplayLink('#check'),false)
  assert.equal(isReplayLink('#replaying'),false)
  assert.equal(isReplayLink(''),false)
})
