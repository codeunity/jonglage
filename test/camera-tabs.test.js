import test from 'node:test'
import assert from 'node:assert/strict'
import { cameraTabs } from '../public/camera-tabs.js'

test('a camera claim sends no device data and only releases hidden tabs', () => {
  const channels = [], messages = []
  class BroadcastChannel {
    constructor(name) {
      this.name = name
      channels.push(this)
    }
    postMessage(data) {
      messages.push(data)
      for (const other of channels) {
        if (other !== this && other.name === this.name) other.onmessage({data})
      }
    }
  }
  const previous = {BroadcastChannel, document:{hidden:false}}
  let stops = 0
  cameraTabs(() => stops++,previous)
  const claim = cameraTabs(() => assert.fail('sender should stay live'),
    {BroadcastChannel,document:{hidden:false}})
  assert.equal(messages.length,0)
  assert.equal(claim(),undefined)
  assert.equal(stops,0)
  previous.document.hidden = true
  channels[0].onmessage({data:'unexpected'})
  assert.equal(stops,0)
  claim()
  assert.equal(stops,1)
  previous.document.hidden = false
  claim()
  assert.equal(stops,1)
  assert.deepEqual(messages,[null,null,null])
})

test('unavailable or blocked cross-tab messaging cannot prevent camera startup', () => {
  for (const BroadcastChannel of [
    undefined,
    class { constructor() { throw Error('blocked') } },
    class { postMessage() { throw Error('closed') } }
  ]) {
    const claim = cameraTabs(() => assert.fail('no claim was received'),{BroadcastChannel})
    assert.equal(claim(),undefined)
  }
})
