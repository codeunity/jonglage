import test from 'node:test'
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import { createResetDetector, ResetStream } from '../public/reset-word.js'
import { GameSound } from '../public/sound.js'

test('local WASM recognizer handles silence, room noise and tones without an example',async()=>{
  await assert.rejects(createResetDetector(new Uint8Array()),/Incomplete/)
  const file=new URL('../public/voice/reset.task',import.meta.url)
  const detector=await createResetDetector(await readFile(file))
  const stream=new ResetStream(detector)
  const rate=48000
  let seed=4981
  try {
    for (let i=0;i<100;i++) {
      const samples=Float32Array.from({length:rate/20},(_,j)=>{
        seed=seed*16807%2147483647
        if (i<20) return 0
        const noise=(seed/1073741824-1)*.025
        return i<60 ? noise : noise+.25*Math.sin(2*Math.PI*880*j/rate)
      })
      assert.equal(stream.feed({samples,rate,end:(i+1)/20}),undefined)
    }
  } finally { detector.dispose() }
})

test('reset ignores similar words, debounces repetitions and restarts after missing audio',()=>{
  let resets=0
  const labels=['other','reset','reset','reset']
  const stream=new ResetStream({
    reset() { resets++ },
    processAudio() { return [{label:labels.shift(),timestamps:[5.2,5.6]}] }
  })
  const feed=end=>stream.feed({samples:new Float32Array(800),rate:16000,end})
  assert.equal(feed(.05),undefined)
  const first=feed(.1)
  assert.ok(Math.abs((first.end-first.start)-1)<1e-6)
  assert.equal(feed(.15),undefined)
  assert.equal(resets,0)
  assert.equal(feed(2.2).end,2.2)
  assert.equal(resets,1)
})

test('voice acknowledgement is a playable effect and obeys game mute',async()=>{
  const game=new GameSound()
  const heard=[]
  game.effects.play=sample=>heard.push(sample)
  game.effect('reset')
  game.setEnabled(false)
  game.effect('reset')
  assert.deepEqual(heard,['reset'])
  const file=new URL('../public/audio/reset.mp3',import.meta.url)
  assert.ok((await readFile(file)).length>0)
})
