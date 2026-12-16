import { voices } from './audio/voices.js'
import { speaker } from './speakers.js'

export const handCalls = {
  hand: 'Hand! Alter!!',
  'hand-short': 'Hand!',
  'hand-frechheit': 'Eine Frechheit!'
}
export const groinCalls = {
  'groin-omg': 'Oh my God!',
  'groin-aah': 'Aaargh!',
  'groin-oof': 'Oof!',
  'groin-ui': 'Uiuiuiui!'
}
const groinSamples = Object.keys(groinCalls)
const effects = ['floor','ceiling','face', ...Object.keys(handCalls), ...groinSamples]
const samples = new Map()
let context

// The first 100 clips are whole words. Use "ein" before tausend and
// "eine" before feminine scale nouns, keeping "eins" for a final one.
export function spokenClips(value) {
  if (!Number.isSafeInteger(value) || value < 0) return []
  if (value < 100) return [value]
  const clips = []
  for (let scale = 0; value; scale++) {
    const group = value % 1000
    value = Math.floor(value/1000)
    if (!group) continue
    if (scale === 1) clips.unshift(109)
    if (scale >= 2) clips.unshift(112 + 2*(scale-2) + Number(group !== 1))
    const units = group % 100
    if (units === 1 && scale) clips.unshift(scale === 1 ? 110 : 111)
    else if (units) clips.unshift(units)
    if (group >= 100) clips.unshift(99 + Math.floor(group/100))
  }
  return clips
}

function load(name) {
  if (!samples.has(name)) {
    const sample = fetch('/audio/' + name + '.mp3')
      .then(response => {
        if (!response.ok) throw new Error('Missing audio')
        return response.arrayBuffer()
      })
      .then(data => context.decodeAudioData(data))
      .catch(() => { samples.delete(name); return null })
    samples.set(name,sample)
  }
  return samples.get(name)
}

// Each channel has one current request, including while its MP3 decodes.
// Superseded scores never play late or build up a queue of spoken numbers.
class Channel {
  stop() {
    this.current?.cancel()
    this.current = null
  }

  async play(name, volume, clips, cues) {
    if (!context) return false
    this.stop()
    const request = this.current = { cancel() {} }
    const buffer = await load(name)
    if (request !== this.current) return false
    if (!buffer || context.state !== 'running') {
      this.current = null
      return false
    }
    const gain = context.createGain()
    gain.gain.value = volume
    gain.connect(speaker.input)
    const sources = []
    let when = context.currentTime
    for (const index of clips) {
      const source = context.createBufferSource()
      source.buffer = buffer
      source.connect(gain)
      const offset = cues ? cues[index]/1000 : 0
      const duration = cues ? (cues[index+1]-cues[index])/1000 : buffer.duration
      source.start(when,offset,duration)
      sources.push(source)
      when += duration
    }
    request.finished = new Promise(resolve => {
      request.cancel = () => {
        const now = context.currentTime
        gain.gain.setValueAtTime(volume,now)
        gain.gain.linearRampToValueAtTime(0,now+.012)
        for (const source of sources) source.stop(now+.013)
        resolve(false)
      }
      sources.at(-1).onended = () => {
        gain.disconnect()
        if (request === this.current) {
          this.current = null
          resolve(true)
        }
      }
    })
    return request.finished
  }
}

// Game and sound check share decoded samples, with independent playback.
export class GameSound {
  enabled = true
  voice = 'recorded'
  hand = 'hand-frechheit'
  countId = 0
  numbers = new Channel()
  effects = new Channel()

  get blocked() { return this.enabled && context?.state === 'suspended' }

  unlock() {
    if (!this.enabled || !window.AudioContext) return
    if (!context) {
      context = speaker.context
      for (const effect of effects) load(effect)
    }
    if (context.state !== 'running') context.resume().catch(() => {})
    load('count-' + this.voice)
  }

  setVoice(id) {
    if (!Object.hasOwn(voices,id) || this.voice === id) return
    this.stopCount()
    this.voice = id
    if (context && this.enabled) load('count-' + id)
  }

  setHand(id) {
    if (Object.hasOwn(handCalls,id)) this.hand = id
  }

  setEnabled(on) {
    this.enabled = on
    if (on) this.unlock()
    else this.stop()
  }

  stopCount() {
    this.countId++
    this.numbers.stop()
  }

  stop() {
    this.stopCount()
    this.effects.stop()
  }

  async count(value) {
    const clips = spokenClips(value)
    if (!this.enabled || !clips.length) return false
    // Finish the word already audible. If touches outpace speech, only
    // announce the latest score next, never a backlog of old numbers.
    const id = ++this.countId
    const playing = this.numbers.current?.finished
    if (playing) await playing
    if (id !== this.countId) return false
    return this.numbers.play('count-' + this.voice,.94,clips,voices[this.voice].cues)
  }

  effect(kind) {
    if (kind === 'floor' || kind === 'hand') this.stopCount()
    if (kind === 'hand') return this.playSample(this.hand)
    if (kind === 'groin') {
      const index = Math.floor(Math.random() * groinSamples.length)
      return this.playSample(groinSamples[index])
    }
    return this.playSample(kind)
  }

  // Sound check addresses individual clips, independently of live selections.
  playSample(sample) {
    if (!this.enabled || !effects.includes(sample)) return false
    return this.effects.play(sample,this.numbers.current ? .8 : 1,[0])
  }
}
