import { readSetting, writeSetting } from './settings.js'
import { GameSound, handCalls, groinCalls } from './sound.js'
import { setupSpeakers } from './speakers.js'

const el = id => document.getElementById(id)
const preferences = 'sounds.v2'
const wait = ms => new Promise(resolve => setTimeout(resolve,ms))

export function setupSoundPanel(game,notify) {
  const panel = el('soundPanel')
  const preview = new GameSound()
  const all = el('playAll')
  const random = el('randomGroin')
  const status = el('playing')
  const samples = []
  const refreshSpeakers = setupSpeakers(notify,stop)
  let current, restoreAudio

  const test = {button:el('testSpeaker'),numbers:[1,2,3]}
  samples.push(test)

  try {
    const saved = JSON.parse(readSetting(preferences))
    game.setHand(saved?.hand)
    game.setGroin(saved?.groin)
  } catch { /* The choices still work without browser storage. */ }

  function choose(group,effect) {
    if (group === 'hand') game.setHand(effect)
    if (group === 'groin') game.setGroin(effect)
    selected()
    try { writeSetting(preferences,JSON.stringify({hand:game.hand,groin:game.groin})) }
    catch { notify('Browser storage unavailable. Sounds apply to this tab only.') }
  }

  function selected() {
    for (const {button,group,effect} of samples) {
      if (group) button.setAttribute('aria-pressed',String(effect === game[group]))
    }
    random.setAttribute('aria-pressed',String(game.groin === 'random'))
    status.textContent = handCalls[game.hand] + ' · ' + (groinCalls[game.groin] ?? 'Random')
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
    for (const {button,numbers,effect} of queue) {
      panel.querySelector('.playing')?.classList.remove('playing')
      button.classList.add('playing')
      preview.unlock()
      for (const value of numbers ?? [null]) {
        status.textContent = numbers ? 'German count · ' + value : button.textContent
        success = await (numbers ? preview.count(value) : preview.playSample(effect))
        if (run !== current) return
        if (!success) break
        await wait(numbers ? 140 : 240)
        if (run !== current) return
      }
      if (!success) break
    }
    stop()
    if (!success) status.textContent = 'Could not play audio. Try again.'
  }

  function addCalls(group,calls) {
    for (const [effect,name] of Object.entries(calls)) {
      const button = document.createElement('button')
      button.type = 'button'
      button.append(document.createElement('i'),name)
      button.dataset.sound = effect
      el(group + 'Options').append(button)
      const sample = {button,group,effect}
      samples.push(sample)
      button.onclick = () => {
        choose(group,effect)
        play([sample])
      }
    }
  }

  addCalls('hand',handCalls)
  addCalls('groin',groinCalls)
  for (const button of panel.querySelectorAll('.soundGrid [data-sound]')) {
    const demo = {button,effect:button.dataset.sound}
    samples.push(demo)
    button.onclick = () => play([demo])
  }
  el('tryScore').onsubmit = event => {
    event.preventDefault()
    play([{button:el('playScore'),numbers:[el('sampleScore').valueAsNumber]}])
  }
  test.button.onclick = () => play([test])
  random.onclick = () => {
    stop()
    choose('groin','random')
  }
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
