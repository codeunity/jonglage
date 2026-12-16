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
const micExplanation = 'Your browser needs microphone permission to list speakers. The mic closes immediately. Nothing is recorded.'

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

  let preferred = ''
  try { preferred = readSetting(key) || '' } catch {}
  let busy = false, refreshPending = false

  function updateList(outputs) {
    const current = outputs.find(d => d.deviceId === 'default')
    const options = [new Option(current?.label ? 'System · ' + current.label : 'System default','')]
    for (const device of outputs) {
      if (!device.deviceId || device.deviceId === 'default') continue
      options.push(new Option(device.label || 'Speaker ' + options.length,device.deviceId))
    }
    select.replaceChildren(...options)
    select.value = speaker.id
    select.title = select.selectedOptions[0]?.text || ''
    more.hidden = !media.selectAudioOutput && (options.length > 1 || !media.getUserMedia)
    more.textContent = media.selectAudioOutput ? 'Choose speaker…' : 'Show speakers'
    note.textContent = !more.hidden && !media.selectAudioOutput ? micExplanation : ''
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
    let requested = action === 'switch' ? select.value : preferred
    let outputs, picked
    try {
      if (action !== 'scan') stopPreview()
      if (action === 'more') {
        if (media.selectAudioOutput) {
          // Supplying the current id can silently reselect it, bypassing the picker.
          picked = await media.selectAudioOutput()
          requested = picked.deviceId === 'default' ? '' : picked.deviceId
          action = 'switch'
        } else {
          // Explicit button only. Never open an input on load or on rescan.
          const stream = await media.getUserMedia({ audio:true, video:false })
          for (const track of stream.getTracks()) track.stop()
        }
      }
      outputs = (await media.enumerateDevices()).filter(d => d.kind === 'audiooutput')
      if (picked && !outputs.some(d => d.deviceId === picked.deviceId)) outputs.push(picked)
      const available = !requested || outputs.some(d => d.deviceId === requested)
      const wasConnected = Boolean(speaker.id)
      await speaker.route(available ? requested : '')
      if (action === 'switch' && available) {
        preferred = requested
        try { writeSetting(key,preferred) } catch {}
      }
      updateList(outputs)
      if (!available) {
        note.textContent = 'Speaker unavailable. Using the system default. ' + note.textContent
        if (wasConnected) notify('Speaker disconnected. Using the system default.')
      } else if (action === 'more' && select.options.length === 1) {
        note.textContent = 'Only the system default is available. Connect another speaker to see it here.'
      }
    } catch (error) {
      if (outputs) updateList(outputs)
      select.value = speaker.id
      if (error.name === 'NotAllowedError' && action === 'more' && !media.selectAudioOutput) {
        note.textContent = 'Speaker access blocked. Allow microphone access for this site to list speakers.'
      } else if (error.name !== 'AbortError') {
        note.textContent = 'Could not change the speaker. Check the connection and browser permissions.'
      }
    } finally {
      busy = false
      select.disabled = test.disabled = more.disabled = false
      if (refreshPending) {
        refreshPending = false
        refresh()
      }
    }
  }

  select.onchange = () => refresh('switch')
  more.onclick = () => refresh('more')
  media.addEventListener('devicechange',() => refresh())
  if (preferred) refresh()
  return () => refresh()
}
