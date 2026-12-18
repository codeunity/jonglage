import { countCues } from './audio/counts.js'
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
const reactionCountVolume = .52
const effects = ['floor','ceiling','face', ...Object.keys(handCalls), ...groinSamples]
const samples = new Map()
let context

// 0–99 are whole words, 100–108 are the hundreds, then "tausend" and "ein".
export function spokenClips(value) {
  if (!Number.isSafeInteger(value) || value < 0) return []
  // The recorded speaker has no words for millions or higher scales.
  if (value >= 1_000_000) return Array.from(String(value),Number)
  if (value < 100) return [value]
  const clips = []
  function group(n, beforeThousand) {
    if (n >= 100) clips.push(99 + Math.floor(n/100))
    const units = n % 100
    if (units) clips.push(beforeThousand && units === 1 ? 110 : units)
  }
  if (value >= 1000) {
    group(Math.floor(value/1000),true)
    clips.push(109)
  }
  group(value % 1000,false)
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

  soften(volume) {
    const request = this.current
    if (!request || !(request.volume > volume)) return
    request.volume = volume
    request.gain?.setTargetAtTime(volume,context.currentTime,.015)
  }

  async play(name, volume, clips, cues) {
    if (!context) return false
    this.stop()
    const request = this.current = { name,volume,cancel() {} }
    const buffer = await load(name)
    if (request !== this.current) return false
    if (!buffer || context.state !== 'running') {
      this.current = null
      return false
    }
    const gain = context.createGain()
    request.gain = gain.gain
    gain.gain.value = request.volume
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
        gain.gain.setValueAtTime(request.volume,now)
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
  hand = 'hand-frechheit'
  groin = 'random'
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
    load('count-recorded')
  }

  setHand(id) {
    if (Object.hasOwn(handCalls,id)) this.hand = id
  }

  setGroin(id) {
    if (id === 'random' || Object.hasOwn(groinCalls,id)) this.groin = id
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
    const volume = groinSamples.includes(this.effects.current?.name) ? reactionCountVolume : .94
    return this.numbers.play('count-recorded',volume,clips,countCues)
  }

  lastFloorSound = -Infinity

  // Reset speech even when a short failed launch or a late roll-in
  // would otherwise repeat the same floor sound.
  endRound(kind,now,score,manual=false,silent=false) {
    this.stopCount()
    if (!this.enabled || silent) return false
    if (kind === 'floor') {
      // The reaction and floor clip share one output channel. If a drop
      // immediately follows a hit, let the rarer call finish first.
      const current = this.effects.current?.name
      if (!manual && (groinSamples.includes(current) || Object.hasOwn(handCalls,current))) return false
      if (!manual && now-this.lastFloorSound < (score ? 5000 : 15000)) return false
      this.lastFloorSound = now
    }
    return this.playSample(kind === 'hand' ? this.hand : kind)
  }

  effect(kind) {
    if (kind === 'floor' || kind === 'hand') this.stopCount()
    if (kind === 'hand') return this.playSample(this.hand)
    if (kind === 'groin') {
      if (this.groin !== 'random') return this.playSample(this.groin)
      const index = Math.floor(Math.random() * groinSamples.length)
      return this.playSample(groinSamples[index])
    }
    return this.playSample(kind)
  }

  // Sound check addresses individual clips, independently of live selections.
  playSample(sample) {
    if (!this.enabled || !effects.includes(sample)) return false
    // A legal contact can score and trigger a reaction in the same tick.
    // Keep the word audible but give the short reaction the foreground.
    if (groinSamples.includes(sample)) {
      this.numbers.soften(reactionCountVolume)
      return this.effects.play(sample,1,[0])
    }
    return this.effects.play(sample,this.numbers.current ? .8 : 1,[0])
  }
}
