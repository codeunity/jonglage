import test from 'node:test'
import assert from 'node:assert/strict'
import { SpeakerOutput, setupSpeakers, speaker } from '../public/speakers.js'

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

function speakerPanel(t,stored,devices) {
  const values = new Map([['jonglage.speaker',stored]])
  const outputs = devices.map(([deviceId,label]) => ({kind:'audiooutput',deviceId,label}))
  const media = new EventTarget()
  media.enumerateDevices = async () => [...outputs]
  const select = {
    replaceChildren(...options) { this.options = options },
    get selectedOptions() { return this.options.filter(o => o.value === this.value) }
  }
  const elements = {speaker:select,moreSpeakers:{},speakerNote:{},testSpeaker:{}}
  const document = new EventTarget()
  document.getElementById = id => elements[id]
  class AudioContext { setSinkId() {} }
  class Option { constructor(text,value) { this.text = text; this.value = value } }
  const localStorage = {getItem:k => values.get(k),setItem:(k,v) => values.set(k,v)}
  const globals = {document,Option,localStorage,AudioContext,window:{AudioContext},navigator:{mediaDevices:media}}
  for (const [name,value] of Object.entries(globals)) {
    const previous = Object.getOwnPropertyDescriptor(globalThis,name)
    Object.defineProperty(globalThis,name,{value,configurable:true})
    t.after(() => {
      if (previous) Object.defineProperty(globalThis,name,previous)
      else delete globalThis[name]
    })
  }
  const previous = speaker.id
  t.after(() => { speaker.id = previous })
  t.mock.method(speaker,'route',async function (id) {
    if (id && !outputs.some(d => d.deviceId === id)) throw new Error('Unplugged')
    this.id = id
  })
  const scan = setupSpeakers(() => {},() => {})
  return {scan,outputs,media,select,note:elements.speakerNote,more:elements.moreSpeakers,
    saved:() => JSON.parse(values.get('jonglage.speaker'))}
}

test('a saved speaker survives disconnection, reconnects by unique label and can be cleared', async t => {
  const {outputs,media,select,note,saved,scan} = speakerPanel(t,'old',[['old','Desk speakers']])
  await new Promise(setImmediate)
  assert.equal(speaker.id,'old')
  assert.deepEqual(saved(),{id:'old',label:'Desk speakers'})
  outputs.length = 0
  media.dispatchEvent(new Event('devicechange'))
  await new Promise(setImmediate)
  assert.equal(speaker.id,'')
  assert.match(note.textContent,/until it reconnects/)
  assert.equal(select.value,'old')
  assert.equal(saved().id,'old')
  for (const deviceId of ['default','communications','one','two']) {
    outputs.push({kind:'audiooutput',deviceId,label:'Desk speakers'})
  }
  await scan()
  assert.equal(speaker.id,'')
  outputs.pop()
  await scan()
  assert.equal(speaker.id,'one')
  assert.equal(saved().id,'one')
  select.value = ''
  await select.onchange()
  await scan()
  assert.equal(speaker.id,'')
  assert.equal(saved().id,'')
})

test('a speaker selected in the picker can remain hidden from device enumeration', async t => {
  const {scan,media,select,more,saved} = speakerPanel(t,'',[])
  media.selectAudioOutput = async () => ({kind:'audiooutput',deviceId:'chosen',label:'Headphones'})
  speaker.route.mock.mockImplementation(async function (id) { this.id = id })
  await more.onclick()
  await scan()
  assert.equal(speaker.id,'chosen')
  assert.equal(select.selectedOptions[0].text,'Headphones')
  assert.deepEqual(saved(),{id:'chosen',label:'Headphones'})
})
