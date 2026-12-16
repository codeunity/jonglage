import test from 'node:test'
import assert from 'node:assert/strict'
import { statSync } from 'node:fs'
import { GameSound, handCalls, groinCalls, spokenClips } from '../public/sound.js'
import { voices } from '../public/audio/voices.js'

test('German scores keep whole tens, hundreds and the correct form of eins', () => {
  for (let n = 0; n < 100; n++) assert.deepEqual(spokenClips(n),[n])
  assert.deepEqual(spokenClips(100),[100])
  assert.deepEqual(spokenClips(101),[100,1])
  assert.deepEqual(spokenClips(999),[108,99])
  assert.deepEqual(spokenClips(1001),[110,109,1])
  assert.deepEqual(spokenClips(101000),[100,110,109])
  assert.deepEqual(spokenClips(1000001),[111,112,1])
  assert.deepEqual(spokenClips(2000000),[2,113])
  for (const n of [-1,1.3,NaN,Number.MAX_SAFE_INTEGER+1]) assert.deepEqual(spokenClips(n),[])
})

test('all counting voices provide a full set of ordered clips', () => {
  const maxClip = Math.max(...spokenClips(Number.MAX_SAFE_INTEGER))
  assert.ok(Object.hasOwn(voices,new GameSound().voice))
  for (const [voice,{cues}] of Object.entries(voices)) {
    assert.equal(cues.length,maxClip+2)
    assert.equal(cues[0],0)
    assert.ok(cues.slice(1).every((time,i) => time > cues[i]))
    assert.ok(statSync(new URL('../public/audio/count-' + voice + '.mp3',import.meta.url)).size > 0)
  }
})

test('unknown selections keep the recorded count and chosen reactions', () => {
  const game = new GameSound()
  game.setVoice('stadium')
  game.setHand('missing')
  assert.equal(game.voice,'recorded')
  assert.equal(game.hand,'hand-frechheit')
})

test('live calls use the selection, sound check plays each clip independently', () => {
  const game = new GameSound()
  game.effects.play = name => name
  assert.equal(game.effect('hand'),'hand-frechheit')
  for (const id of [...Object.keys(handCalls),...Object.keys(groinCalls)]) {
    assert.equal(game.playSample(id),id)
    assert.ok(statSync(new URL('../public/audio/' + id + '.mp3',import.meta.url)).size > 0)
  }
  assert.equal(game.effect('hand'),'hand-frechheit')
  game.setHand('hand-short')
  assert.equal(game.effect('hand'),'hand-short')
  assert.equal(game.voice,'recorded')
})

test('each groin hit draws from four equal ranges and previews never reroll', t => {
  const game = new GameSound()
  game.effects.play = name => name
  const clips = ['groin-omg','groin-aah','groin-oof','groin-ui']
  assert.deepEqual(Object.keys(groinCalls),clips)
  const draws = [0,.2499,.25,.4999,.5,.7499,.75,.9999]
  t.mock.method(Math,'random',() => draws.shift())
  for (const id of clips) {
    assert.equal(game.effect('groin'),id)
    assert.equal(game.playSample('groin-ui'),'groin-ui')
    assert.equal(game.effect('groin'),id)
  }
  assert.equal(draws.length,0)
})

test('a fast run finishes the audible word, discards old scores and cancels speech on a foul', async () => {
  const game = new GameSound()
  const calls = []
  let finish
  const finished = new Promise(resolve => { finish = resolve })
  game.numbers.current = { finished, cancel() {} }
  game.numbers.play = (name,volume,clips) => calls.push(clips)
  // Use the scheduling logic without touching the browser audio device.
  const second = game.count(2)
  const third = game.count(3)
  assert.deepEqual(calls,[])
  finish(true)
  await Promise.all([second,third])
  assert.deepEqual(calls,[[3]])
  const fourth = game.count(4)
  game.effect('hand')
  await fourth
  assert.deepEqual(calls,[[3]])
})
