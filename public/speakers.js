import { readSetting, writeSetting } from './settings.js'
// Both the game and Sound check feed this one output. Browsers with
// element-only speaker selection need a MediaStream bridge for Web Audio.
export class SpeakerOutput {
  id = ''

  get context() {
    if (!this.ctx) {
      this.ctx = new AudioContext()
      this.input = this.ctx.createGain()
      this.input.connect(this.ctx.destination)
    }
    return this.ctx
  }

  async route(id) {
    if (id === this.id) return
    const ctx = this.context
    if (ctx.setSinkId) {
      await ctx.setSinkId(id)
    } else if (id) {
      const stream = ctx.createMediaStreamDestination()
      const player = new Audio()
      player.srcObject = stream.stream
      try {
        await player.setSinkId(id)
        await player.play()
      } catch (error) {
        this.release(player)
        throw error
      }
      this.input.disconnect()
      this.input.connect(stream)
      this.release(this.player)
      this.player = player
    } else {
      this.input.disconnect()
      this.input.connect(ctx.destination)
      this.release(this.player)
      this.player = null
    }
    this.id = id
  }

  release(player) {
    if (!player) return
    player.pause()
    for (const track of player.srcObject.getTracks()) track.stop()
    player.srcObject = null
  }
}

export const speaker = new SpeakerOutput()

const key = 'speaker'
const el = id => document.getElementById(id)

function savedSpeaker() {
  try {
    const raw = readSetting(key) || ''
    // Older versions saved the browser's opaque device ID alone.
    const value = raw.startsWith('{') ? JSON.parse(raw) : {id:raw}
    if (typeof value.id === 'string' && value.id && value.id !== 'default') {
      return {id:value.id,label:typeof value.label === 'string' ? value.label : ''}
    }
  } catch {}
  return {id:'',label:''}
}

function findSpeaker(outputs,{id,label}) {
  const exact = outputs.find(d => d.deviceId === id)
  if (exact || !id || !label || id === 'communications') return exact
  // A browser can rotate a device ID. Don't guess between identical names
  // or replace a physical output with a moving system alias.
  const matches = outputs.filter(d => d.label === label && d.deviceId &&
    d.deviceId !== 'default' && d.deviceId !== 'communications')
  if (matches.length === 1) return matches[0]
}

export function setupSpeakers(notify, stopPreview) {
  const media = navigator.mediaDevices
  const select = el('speaker')
  const more = el('moreSpeakers')
  const note = el('speakerNote')
  const test = el('testSpeaker')
  const canRoute = window.AudioContext && (AudioContext.prototype.setSinkId ||
    (HTMLMediaElement.prototype.setSinkId && AudioContext.prototype.createMediaStreamDestination))
  if (!canRoute || !media?.enumerateDevices) {
    select.disabled = true
    note.textContent = 'Use your system sound settings to change the speaker in this browser.'
    return () => {}
  }

  let preferred = savedSpeaker()
  let busy = false, refreshPending = false

  function remember(id,label) {
    if (preferred.id === id && preferred.label === label) return
    preferred = {id,label}
    try { writeSetting(key,JSON.stringify(preferred)) }
    catch { notify('Browser storage unavailable. Speaker applies to this tab only.') }
  }

  function updateList(outputs) {
    const current = outputs.find(d => d.deviceId === 'default')
    const options = [new Option(current?.label ? 'System · ' + current.label : 'System default','')]
    for (const device of outputs) {
      if (!device.deviceId || device.deviceId === 'default') continue
      options.push(new Option(device.label || 'Speaker ' + options.length,device.deviceId))
    }
    const hasAlternatives = options.length > 1
    if (preferred.id && !options.some(o => o.value === preferred.id)) {
      const saved = new Option(preferred.label || 'Saved speaker',preferred.id)
      saved.disabled = preferred.id !== speaker.id
      options.push(saved)
    }
    select.replaceChildren(...options)
    select.value = preferred.id
    select.title = select.selectedOptions[0]?.text || ''
    more.hidden = !media.selectAudioOutput
    note.textContent = more.hidden && !hasAlternatives && !preferred.id
      ? 'Use your system sound settings to change the speaker in this browser.' : ''
    if (preferred.id !== speaker.id) {
      note.textContent = 'Saved speaker unavailable. Using the system default until it reconnects. ' + note.textContent
    }
  }

  // Serialise device changes. A USB or Bluetooth event can arrive while a
  // picker is open or a previous switch is still taking effect.
  async function refresh(action = 'scan') {
    if (busy) {
      refreshPending = true
      return
    }
    busy = true
    select.disabled = test.disabled = more.disabled = true
    let requested = action === 'switch' ? select.value : preferred.id
    let outputs, picked
    try {
      if (action === 'switch' || action === 'more') stopPreview()
      if (action === 'more') {
        // Supplying the current id can silently reselect it, bypassing the picker.
        picked = await media.selectAudioOutput()
        requested = picked.deviceId === 'default' ? '' : picked.deviceId
        action = 'switch'
      }
      outputs = (await media.enumerateDevices()).filter(d => d.kind === 'audiooutput')
      if (picked && !outputs.some(d => d.deviceId === picked.deviceId)) outputs.push(picked)
      const device = action === 'switch'
        ? outputs.find(d => d.deviceId === requested)
        : findSpeaker(outputs,preferred)
      const target = device?.deviceId || requested
      // Some browsers omit an authorized sink from enumerateDevices.
      // Try its saved ID on startup, even before labels become visible.
      try {
        if (action === 'devicechange' && target && !device && speaker.id === target) {
          await speaker.route('')
        }
        await speaker.route(target)
        remember(target,target && (device?.label || (target === preferred.id ? preferred.label : '')))
      } catch (error) {
        if (action === 'switch' || !preferred.id) throw error
        if (speaker.id) await speaker.route('')
        if (action === 'devicechange') notify('Speaker disconnected. Using the system default.')
      }
      updateList(outputs)
    } catch (error) {
      if (outputs) updateList(outputs)
      select.value = preferred.id
      if (error.name !== 'AbortError') {
        note.textContent = 'Could not change the speaker. Check the connection and browser permissions.'
      }
    } finally {
      busy = false
      select.disabled = test.disabled = more.disabled = false
      if (refreshPending) {
        refreshPending = false
        refresh('devicechange')
      }
    }
  }

  select.onchange = () => refresh('switch')
  more.onclick = () => refresh('more')
  media.addEventListener('devicechange',() => refresh('devicechange'))
  if (preferred.id) {
    refresh()
    // Audio element routing can require a first user gesture after reload.
    function retry() {
      document.removeEventListener('pointerdown',retry)
      document.removeEventListener('keydown',retry)
      if (preferred.id !== speaker.id) refresh()
    }
    document.addEventListener('pointerdown',retry)
    document.addEventListener('keydown',retry)
  }
  return () => refresh()
}
