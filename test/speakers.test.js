import test from 'node:test'
import assert from 'node:assert/strict'
import { SpeakerOutput } from '../public/speakers.js'

test('a failed output switch retains the last working speaker', async () => {
  const output = new SpeakerOutput()
  const requests = []
  output.ctx = {
    async setSinkId(id) {
      requests.push(id)
      if (id === 'gone') throw new Error('Disconnected')
    }
  }
  await output.route('desk')
  await output.route('desk')
  await assert.rejects(output.route('gone'),/Disconnected/)
  assert.equal(output.id,'desk')
  await output.route('')
  assert.deepEqual(requests,['desk','gone',''])
  assert.equal(output.id,'')
})

test('element-only routing releases failed streams and restores the default connection', async t => {
  const connected = new Set(['default'])
  const stopped = []
  const output = new SpeakerOutput()
  output.ctx = {
    destination:'default',
    createMediaStreamDestination() {
      const track = { stop() { stopped.push(track) } }
      return {stream:{getTracks:() => [track]}}
    }
  }
  output.input = {
    connect(destination) { connected.add(destination) },
    disconnect() { connected.clear() }
  }
  const original = globalThis.Audio
  t.after(() => {
    if (original) globalThis.Audio = original
    else delete globalThis.Audio
  })
  globalThis.Audio = class {
    async setSinkId(id) { this.sinkId = id }
    async play() {
      if (this.sinkId === 'blocked') throw new Error('Denied')
    }
    pause() { this.paused = true }
  }
  await output.route('headset')
  const working = output.player
  await assert.rejects(output.route('blocked'),/Denied/)
  assert.equal(output.player,working)
  assert.equal(output.id,'headset')
  assert.equal(connected.size,1)
  assert.equal([...connected][0].stream,working.srcObject)
  assert.equal(stopped.length,1)
  await output.route('')
  assert.ok(working.paused)
  assert.equal(working.srcObject,null)
  assert.equal(new Set(stopped).size,2)
  assert.deepEqual([...connected],['default'])
})
