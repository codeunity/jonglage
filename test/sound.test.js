import test from 'node:test'
import assert from 'node:assert/strict'
import { readdirSync, statSync } from 'node:fs'
import { GameSound, handCalls, groinCalls, spokenClips } from '../public/sound.js'
import { setupSoundPanel } from '../public/sound-panel.js'
import { countCues } from '../public/audio/counts.js'

test('German scores keep whole tens, hundreds and the correct form of eins', () => {
  for (let n = 0; n < 100; n++) assert.deepEqual(spokenClips(n),[n])
  assert.deepEqual(spokenClips(100),[100])
  assert.deepEqual(spokenClips(101),[100,1])
  assert.deepEqual(spokenClips(999),[108,99])
  assert.deepEqual(spokenClips(1001),[110,109,1])
  assert.deepEqual(spokenClips(101000),[100,110,109])
  assert.deepEqual(spokenClips(999999),[108,99,109,108,99])
  assert.deepEqual(spokenClips(1000001),[1,0,0,0,0,0,1])
  assert.deepEqual(spokenClips(2000000),[2,0,0,0,0,0,0])
  for (const n of [-1,1.3,NaN,Number.MAX_SAFE_INTEGER+1]) assert.deepEqual(spokenClips(n),[])
})

test('only the recorded German voice is installed and used for scores', async () => {
  const files = readdirSync(new URL('../public/audio/',import.meta.url))
  assert.deepEqual(files.filter(name => name.startsWith('count-')),['count-recorded.mp3'])
  assert.equal(countCues.length,112)
  assert.equal(countCues[0],0)
  assert.ok(countCues.slice(1).every((time,i) => time > countCues[i]))
  const game = new GameSound()
  game.numbers.play = (name,volume,clips,cues) => ({name,clips,cues})
  assert.deepEqual(await game.count(21),{name:'count-recorded',clips:[21],cues:countCues})
  game.setHand('missing')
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

test('hand and groin choices survive reload, including a switch back to random', t => {
  const values = new Map([['jonglage.sounds.v2','{"hand":"hand-short"}']])
  const localStorage = {getItem:k => values.get(k),setItem:(k,v) => values.set(k,v)}
  function button() {
    return {
      dataset:{},classList:{add() {}},children:[],
      append(child) { this.children.push(child) },
      setAttribute(key,value) { this[key] = value },
      querySelector:selector => selector === 'span' ? {} : null,
      querySelectorAll:() => []
    }
  }
  const elements = {}
  const document = {createElement:button,getElementById:id => elements[id] ??= button()}
  for (const [name,value] of Object.entries({localStorage,document,window:{}})) {
    const previous = Object.getOwnPropertyDescriptor(globalThis,name)
    Object.defineProperty(globalThis,name,{value,configurable:true})
    t.after(() => {
      if (previous) Object.defineProperty(globalThis,name,previous)
      else delete globalThis[name]
    })
  }
  const game = new GameSound()
  const stop = setupSoundPanel(game,assert.fail)
  assert.equal(game.hand,'hand-short')
  assert.equal(game.groin,'random')
  elements.handOptions.children[0].onclick()
  elements.groinOptions.children[2].onclick()
  stop()
  assert.equal(elements.randomGroin['aria-pressed'],'false')
  assert.equal(elements.groinOptions.children[2]['aria-pressed'],'true')
  const next = new GameSound()
  setupSoundPanel(next,assert.fail)
  next.effects.play = key => key
  assert.equal(next.effect('hand'),'hand')
  assert.equal(next.effect('groin'),'groin-oof')
  elements.randomGroin.onclick()
  assert.equal(elements.randomGroin['aria-pressed'],'true')
  assert.deepEqual(JSON.parse(values.get('jonglage.sounds.v2')),{hand:'hand',groin:'random'})
})

test('late landings cancel counting and frequent drops do not spam the floor sample', () => {
  const game = new GameSound()
  const heard = []
  game.effects.play = name => heard.push(name)
  game.endRound('floor',1000,3)
  game.endRound('floor',4200,2)
  game.endRound('floor',12500,0)
  assert.deepEqual(heard,['floor'])
  let stopped=false
  game.numbers.current={cancel(){stopped=true}}
  game.endRound('floor',18000,4,false,true)
  assert.ok(stopped)
  assert.deepEqual(heard,['floor'])
  game.endRound('floor',19200,1)
  game.endRound('hand',20100,0)
  game.endRound('floor',21500,0,true)
  assert.deepEqual(heard,['floor','floor','hand-frechheit','floor'])
})

test('a scored groin hit keeps an audible count behind the reaction, even while decoding', async () => {
  const game = new GameSound()
  game.numbers.current = {volume:.94,cancel() {}}
  game.effects.play = (name,volume) => game.effects.current = {name,volume}
  const reaction = game.effect('groin')
  assert.ok(Object.hasOwn(groinCalls,reaction.name))
  assert.equal(reaction.volume,1)
  assert.equal(game.numbers.current.volume,.52)
  game.numbers.play = (name,volume) => volume
  assert.equal(await game.count(7),.52)
  game.effects.current = null
  assert.equal(await game.count(8),.94)
})

test('an immediate drop ends speech without cutting off a groin or hand reaction', () => {
  for (const name of [...Object.keys(groinCalls),...Object.keys(handCalls)]) {
    const game = new GameSound()
    game.effects.current = {name}
    game.effects.play = sample => sample
    let stopped = false
    game.numbers.current = {cancel() {stopped = true}}
    assert.equal(game.endRound('floor',800,2),false)
    assert.ok(stopped)
    assert.equal(game.effects.current.name,name)
    game.effects.current = null
    assert.equal(game.endRound('floor',2600,1),'floor')
    game.effects.current = {name}
    assert.equal(game.endRound('floor',3100,1,true),'floor')
  }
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
