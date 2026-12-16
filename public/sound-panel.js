import { readSetting, writeSetting } from './settings.js'
import { GameSound, handCalls, groinCalls } from './sound.js'
import { voices } from './audio/voices.js'
import { setupSpeakers } from './speakers.js'

const el = id => document.getElementById(id)
const preferences = 'sounds.v2'
const wait = ms => new Promise(resolve => setTimeout(resolve,ms))

export function setupSoundPanel(game,notify) {
  const panel = el('soundPanel')
  const preview = new GameSound()
  const all = el('playAll')
  const status = el('playing')
  const samples = []
  const refreshSpeakers = setupSpeakers(notify,stop)
  let current, restoreAudio

  const choose = {
    voice: id => game.setVoice(id),
    hand: id => game.setHand(id)
  }

  try {
    const saved = JSON.parse(readSetting(preferences))
    if (saved) for (const group of Object.keys(choose)) choose[group](saved[group])
  } catch { /* The choices still work without browser storage. */ }

  function selected() {
    for (const {button,group,voice,effect} of samples) {
      if (choose[group]) button.setAttribute('aria-pressed',String((voice ?? effect) === game[group]))
    }
    status.textContent = [voices[game.voice].name,handCalls[game.hand]].join(' · ')
  }

  function stop() {
    if (!current) return false
    current = null
    preview.stop()
    game.setEnabled(restoreAudio)
    panel.querySelector('.playing')?.classList.remove('playing')
    all.querySelector('span').textContent = 'Play all'
    selected()
    return true
  }

  async function play(queue) {
    if (!current) restoreAudio = game.enabled
    game.setEnabled(false)
    preview.stop()
    const run = current = {}
    all.querySelector('span').textContent = 'Stop'
    let success = true
    for (const {button,voice,numbers,effect} of queue) {
      panel.querySelector('.playing')?.classList.remove('playing')
      button.classList.add('playing')
      if (voice) preview.setVoice(voice)
      preview.unlock()
      for (const value of numbers ?? [null]) {
        status.textContent = voice ? voices[voice].name + ' · ' + value : button.textContent
        success = await (voice ? preview.count(value) : preview.playSample(effect))
        if (run !== current) return
        if (!success) break
        await wait(voice ? 140 : 240)
        if (run !== current) return
      }
      if (!success) break
    }
    stop()
    if (!success) status.textContent = 'Could not play audio. Try again.'
  }

  function choice(group, name, tone, demo) {
    const button = document.createElement('button')
    button.type = 'button'
    button.append(document.createElement('i'),name)
    if (tone) {
      const label = document.createElement('small')
      label.textContent = tone
      button.append(label)
    }
    if (demo.voice) button.dataset.voice = demo.voice
    else button.dataset.sound = demo.effect
    el(group + 'Options').append(button)
    const sample = {button,group,...demo}
    samples.push(sample)
    button.onclick = () => {
      if (choose[group]) {
        choose[group](demo.voice ?? demo.effect)
        const {voice,hand} = game
        try { writeSetting(preferences,JSON.stringify({voice,hand})) } catch {}
        selected()
      }
      play([sample])
    }
  }

  for (const [voice,{name,tone}] of Object.entries(voices)) {
    choice('voice',name,tone,{voice,numbers:[1,2,3]})
  }
  for (const [effect,name] of Object.entries(handCalls)) {
    choice('hand',name,null,{effect})
  }
  for (const [effect,name] of Object.entries(groinCalls)) {
    choice('groin',name,null,{effect})
  }
  for (const button of panel.querySelectorAll('.soundGrid [data-sound]')) {
    const demo = {button,effect:button.dataset.sound}
    samples.push(demo)
    button.onclick = () => play([demo])
  }
  el('tryScore').onsubmit = event => {
    event.preventDefault()
    play([{button:el('playScore'),voice:game.voice,numbers:[el('sampleScore').valueAsNumber]}])
  }
  const test = el('testSpeaker')
  test.onclick = () => play([{button:test,voice:game.voice,numbers:[1,2,3]}])
  el('compareGroin').onclick = () => play(samples.filter(s => s.group === 'groin'))
  all.onclick = () => current ? stop() : play(samples)
  el('effects').onclick = () => {
    panel.showModal()
    panel.scrollTop = 0
    refreshSpeakers()
  }
  panel.onclose = stop
  selected()
  return stop
}
