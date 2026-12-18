import { readSetting, writeSetting } from './settings.js'
import { setupDecisions } from './decisions.js'
import { isReplayLink, setupLab } from './lab.js'
import { setupFusion } from './fusion.js'
import { Referee } from './referee.js'
import { BallLoss } from './ball-loss.js'
import { GameSound } from './sound.js'
import { setupSoundPanel } from './sound-panel.js'
import { SessionRecorder } from './recorder.js'
import { setupCameras, resetCameras, status, clips, recordingStatus } from './cameras.js'

const el = id => document.getElementById(id)
const ref = new Referee(onCall)
const loss = new BallLoss()
const sound = new GameSound()
const score = el('score')
let phase = 'waiting', total = 0, started = 0, elapsed = 0
let endedAt = -Infinity, eventUntil = 0, eventText = '', ending = ''
let wakeLock, countdown, toastTimeout, recordAt, autoHits = [], previousPlayer
let rounds = [], muted = false, connected = false
try {
  const saved = JSON.parse(readSetting('rounds') || '[]')
  if (Array.isArray(saved)) rounds = saved.filter(r => Number.isSafeInteger(r?.score) && r.score >= 0 && Number.isFinite(r.duration))
} catch { /* Scores remain available for this session. */ }
try { muted = readSetting('muted') === 'yes' } catch {}

function icon(element, name) {
  element.style.setProperty('--icon','url(/icons/' + name + '.svg)')
}
document.querySelectorAll('[data-icon]').forEach(item => icon(item,item.dataset.icon))
function tool(id, name, label) {
  const button = el(id)
  button.title = label
  button.setAttribute('aria-label',label)
  icon(button.querySelector('i'),name)
}

function time(ms) {
  const seconds = Math.max(0, Math.floor(ms/1000))
  return [Math.floor(seconds/60),seconds%60].map(n => String(n).padStart(2,'0')).join(':')
}

function notify(text) {
  clearTimeout(toastTimeout)
  el('toast').textContent = text
  el('toast').hidden = false
  toastTimeout = setTimeout(() => { el('toast').hidden = true },4600)
}

function history(save = false) {
  if (save) {
    try { writeSetting('rounds',JSON.stringify(rounds)) }
    catch { el('history').querySelector('summary').textContent = 'Round history · Session only' }
  }
  el('round').textContent = 'Round ' + (rounds.length+1)
  el('count').textContent = rounds.length
  el('best').textContent = rounds.length ? rounds.reduce((best,r) => Math.max(best,r.score),0) : '—'
  el('last').textContent = rounds.at(-1)?.score ?? '—'
  el('history').hidden = !rounds.length
  el('rows').replaceChildren()
  rounds.slice(-50).reverse().forEach((round,i) => {
    const row = document.createElement('div')
    row.className = 'row'
    for (const text of ['Round ' + (rounds.length-i),round.reason || '',time(round.duration),round.score + (round.score === 1 ? ' touch' : ' touches')]) {
      const field = document.createElement('span')
      field.textContent = text
      row.append(field)
    }
    el('rows').append(row)
  })
}

async function keepAwake() {
  const needed = () => !document.hidden && (recorder.active || phase === 'live' ||
    (connected && (phase === 'waiting' || phase === 'armed')))
  if (!needed()) {
    wakeLock?.release().catch(() => {})
    wakeLock = null
    return
  }
  if (!navigator.wakeLock || (wakeLock && !wakeLock.released)) return
  try {
    const lock = await navigator.wakeLock.request('screen')
    if (needed()) wakeLock = lock
    else await lock.release()
  } catch { /* Low power mode can disable wake locks. */ }
}
document.addEventListener('visibilitychange', keepAwake)

function showEvent(text, duration = 1750) {
  eventText = text
  eventUntil = performance.now()+duration
  el('call').textContent = text
}

function updateText(id, value) {
  if (el(id).textContent !== value) el(id).textContent = value
}

function savedCall() {
  return ending + ' · Saved ' + rounds.at(-1).score
}

function refresh() {
  const now = performance.now()
  const { active,tracking,poseReady } = status(now)
  if (connected !== Boolean(active)) {
    connected = Boolean(active)
    if (connected) sound.unlock()
    keepAwake()
  }
  el('enableAudio').hidden = !(connected && sound.blocked)
  if (phase === 'live') {
    if (loss.update(ref.views,now)) return resetRound('lost')
    elapsed = now-started
    updateText('clock', time(elapsed))
  }
  if (recorder.active) el('record').querySelector('span').textContent = 'Stop · ' + time(now-recordAt)
  if (el('recordPanel').open) {
    el('recordStart').disabled = !recorder.supported || !clips().length
    updateText('recordNote', !recorder.supported ? 'This browser cannot record. Try Chrome or Edge.' :
      el('recordStart').disabled ? 'Start a camera and wait for its live preview.' : '')
  }
  if (now >= eventUntil) {
    eventText = ''
    updateText('call', phase === 'armed' ? savedCall() :
      ref.team ? 'Only a different player can score next' : 'Every legal touch counts')
  }
  updateText('hint', phase === 'paused' ? (countdown ? 'Counting will resume automatically' : 'Counting paused') :
    phase === 'review' ? 'Correct the score before saving' :
    !active ? 'Connect a camera to count automatically or use + to keep score' :
    phase === 'armed' ? (now-endedAt < 500 ? 'Resetting…' : 'Lift or toss the ball to start again') :
    phase === 'live' && loss.remaining != null && loss.remaining <= 2000 ?
      'Ball motion lost · Reset in ' + Math.max(1,Math.ceil(loss.remaining/1000)) + ' s' :
    ref.team && !poseReady ? 'Waiting for players · Keep whole bodies in view' :
    phase === 'waiting' ? 'Lift or toss the ball · The next touch counts' :
    tracking ? 'Tracking the ball' : 'Ball out of view · Check for missed touches')
}

function paintScore() {
  ref.trace?.write('score',{ score:total,phase,team:ref.team })
  score.textContent = total
  score.className = total >= 1000 ? 'wide' : total >= 100 ? 'long' : ''
  el('subtract').disabled = total === 0
  el('add').disabled = phase === 'paused'
}

function adjust(delta, automatic = false) {
  if (phase === 'paused') return
  if (phase === 'waiting' || phase === 'armed') {
    if (delta <= 0) return
    started = performance.now()
    phase = 'live'
    reset('live',started)
    showPhase()
  }
  if (!automatic) {
    sound.unlock()
    autoHits = []
    showEvent('Score adjusted')
  }
  const before = total
  total = Math.max(0,total+delta)
  if (!automatic && total !== before) decision('correction',delta > 0 ? 'Added one touch' : 'Removed one touch')
  paintScore()
  if (delta <= 0) return sound.stopCount()
  if (!matchMedia('(prefers-reduced-motion: reduce)').matches) {
    score.animate([{transform:'scale(1.06)',color:'#ff8628'}, {transform:'scale(1)',color:'#fff'}],180)
  }
  sound.count(total)
}

function reset(state, earliest) {
  ref.reset(state,earliest)
  loss.reset(earliest)
  resetCameras()
  autoHits = []
}

function saveRound(reason) {
  rounds.push({score:total,duration:Math.round(Math.max(0,elapsed)),reason,team:ref.team})
  history(true)
  total = elapsed = 0
  el('clock').textContent = '00:00'
}

function endRound(kind, time, manual = false, silent = false) {
  if (phase !== 'live') return
  // A delayed second view may confirm that a just-scored rebound was the
  // drop itself. Preserve earlier kicks and all manual adjustments.
  if (!manual) total = Math.max(0,total-autoHits.filter(t => t >= time-140).length)
  endedAt = performance.now()
  elapsed = time-started
  // Record the corrected final score before saveRound clears it. The
  // lost-ball timer and the user's buttons don't have a camera report.
  if (kind === 'lost') decision(kind,'No ball motion for three seconds')
  else if (manual && kind !== 'retrieved') decision(kind,'Manual call')
  else decision(kind,ref.detection?.evidence,ref.detection)
  ref.trace?.write('roundEnd',{kind,time,score:total,manual:manual && ['floor','hand','reset'].includes(kind),silent})
  ending = { hand:'Hand touch',floor:'Floor',lost:'Ball out of view',retrieved:'Ball picked up',
    reset:'Round reset' }[kind]
  previousPlayer = ref.lastPlayer
  saveRound(ending)
  phase = 'armed'
  // The referee already waited for the rebound before confirming a drop.
  // Let it see the next lift immediately. Residual hops are held back by
  // the per-camera landing check.
  reset('waiting',endedAt)
  eventUntil = 0
  showPhase()
  if (kind === 'floor' || kind === 'hand') sound.endRound(kind,endedAt,rounds.at(-1).score,manual,silent)
  else sound.stopCount()
}

function resetRound(source) {
  if (phase !== 'live') return
  const now = performance.now()
  ref.trace?.write('roundReset',{ source,score:total,phase })
  // A reset is not a detected impact. Save the full score and preserve Undo.
  endRound(['lost','retrieved'].includes(source) ? source : 'reset',now,true,true)
}

function onCall({ kind, time, effect, part, silent }) {
  if (kind === 'toss') {
    decision(kind,ref.detection?.evidence,ref.detection)
    previousPlayer = null
    phase = 'live'
    started = time
    loss.reset(time,true)
    eventUntil = 0
    showPhase()
    return
  }
  if (phase !== 'live') return
  if (kind === 'retrieved') return resetRound('retrieved')
  if (kind === 'hand' || kind === 'floor') return endRound(kind,time,false,silent)
  if (kind === 'ceiling') {
    decision(kind,ref.detection?.evidence,ref.detection)
    showEvent('Ceiling!')
    sound.effect('ceiling')
    return
  }
  if (kind === 'count') {
    autoHits = autoHits.filter(t => time-t < 1600)
    autoHits.push(time)
    adjust(1,true)
  }
  decision(kind,ref.detection?.evidence,ref.detection)
  const label = kind === 'repeat' ? 'Same player · No point' : kind === 'unknown' ?
    'Player unclear · Check the score' : part === 'head' ? 'Header · +1' : 'Touch · +1'
  showEvent(effect ? (effect === 'face' ? 'Face!' : 'Ouch!') + ' · ' + label : label)
  if (effect) sound.effect(effect)
}

function nextPhase(resume = false) {
  sound.unlock()
  if (countdown) {
    clearInterval(countdown)
    countdown = null
    showPhase()
    return
  }
  eventUntil = 0
  const now = performance.now()
  if (phase === 'paused' || resume) {
    sound.stop()
    if (phase === 'armed') {
      const previous = rounds.pop()
      total = previous.score
      elapsed = previous.duration
      history(true)
      decision('undo','Restored previous round')
    } else decision('resume','Resumed play')
    started = now-(resume ? elapsed : 0)
    phase = resume ? 'live' : 'waiting'
    reset(phase,now)
    if (resume && previousPlayer) {
      ref.lastPlayer = new Map([...previousPlayer].filter(([view]) => ref.views.get(view.id) === view))
    }
    previousPlayer = null
  } else if (phase !== 'review') {
    if (phase === 'live') {
      elapsed = now-started
      el('clock').textContent = time(elapsed)
      previousPlayer = ref.lastPlayer
      phase = 'review'
      decision('review','Stopped to check the score')
    } else {
      phase = 'paused'
      decision('pause','Paused play')
    }
    reset('ready',now)
  } else {
    sound.stopCount()
    decision('finish','Saved round manually')
    saveRound('Manual')
    phase = 'waiting'
    reset('waiting',now)
  }
  showPhase()
}

function showPhase() {
  const [label,action,symbol] = {
    paused:['Paused','Resume','play'],
    waiting:['Waiting for ball','Pause','pause'],
    live:['Live','Finish round','square'],
    armed:['Ready for next round','Pause','pause'],
    review:['Round over','Save round','check']
  }[phase]
  el('state').textContent = label
  el('resume').hidden = phase !== 'review' && phase !== 'armed'
  el('resume').textContent = phase !== 'armed' ? 'Resume round' :
    ending === 'Floor' ? 'Undo drop' : ending === 'Hand touch' ? 'Undo hand call' : 'Undo reset'
  el('delay').hidden = phase !== 'paused'
  el('calls').hidden = phase !== 'live'
  el('team').disabled = el('solo').disabled = phase === 'live' || phase === 'review'
  el('action').querySelector('span').textContent = action
  icon(el('action').querySelector('i'),symbol)
  paintScore()
  refresh()
  keepAwake()
}

for (const mode of ['team','solo']) {
  el(mode).onclick = () => {
    ref.team = mode === 'team'
    decision('mode',ref.team ? 'Team scoring' : 'Solo scoring')
    ref.trace?.write('mode',{ team:ref.team })
    el('team').setAttribute('aria-pressed',String(ref.team))
    el('solo').setAttribute('aria-pressed',String(!ref.team))
    showEvent(ref.team ? 'Only a different player can score next' : 'Every legal touch counts')
  }
}
el('delay').onclick = () => {
  sound.unlock()
  const end = performance.now()+5000
  el('delay').hidden = true
  el('action').querySelector('span').textContent = 'Cancel'
  el('state').textContent = 'Starting in 5'
  countdown = setInterval(() => {
    const remaining = Math.ceil((end-performance.now())/1000)
    if (remaining > 0) {
      el('state').textContent = 'Starting in ' + remaining
      return
    }
    clearInterval(countdown)
    countdown = null
    nextPhase()
  },100)
}
el('action').onclick = () => nextPhase()
el('resume').onclick = () => nextPhase(true)
el('subtract').onclick = () => adjust(-1)
el('add').onclick = () => adjust(1)
el('floorCall').onclick = () => endRound('floor',performance.now(),true)
el('handCall').onclick = () => endRound('hand',performance.now(),true)
el('resetRound').onclick = () => resetRound('button')

function audioButton() {
  const action = muted ? 'Unmute' : 'Mute'
  tool('sound',muted ? 'volume-x' : 'volume-2',action + ' game sounds (M)')
  el('sound').querySelector('span').textContent = action
  el('sound').classList.toggle('muted',muted)
}
el('sound').onclick = () => {
  stopPreview()
  muted = !muted
  sound.setEnabled(!muted)
  audioButton()
  try { writeSetting('muted',muted ? 'yes' : 'no') }
  catch { notify('Browser storage unavailable. Mute applies to this tab only.') }
}

// Browsers may require the first interaction to unlock audio. Scoring
// already works with a previously allowed camera, even before that gesture.
el('enableAudio').onclick = () => sound.unlock()
for (const event of ['pointerdown','keydown','touchend']) {
  document.addEventListener(event,() => sound.unlock(),{passive:true})
}

const recorder = new SessionRecorder({
  getViews:clips,
  getTracking:() => el('includeTracking').checked ? {score:total,phase,team:ref.team} : null,
  getScore:() => ({ score:total, frame:ref.combined?.log.frames.at(-1), clock:time(elapsed), label:el('state').textContent,
    event:phase === 'armed' ? savedCall() : eventText }),
  onState(active, log) {
    recordingStatus(active)
    recordingState(active)
    const save = el('saveTracking')
    ref.trace = active ? log : null
    save.hidden = active || !log
    save.onclick = save.hidden ? null : () => log.download()
    recordAt = performance.now()
    el('record').classList.toggle('recording',active)
    if (!active && log) notify('Saving video and tracking log together…')
    tool('record',active ? 'circle-stop' : 'circle-dot',active ? 'Stop and download recording' : 'Record a session')
    el('record').querySelector('span').textContent = active ? 'Stop · 00:00' : 'Record'
    keepAwake()
  },
  onError:notify
})
el('record').onclick = () => {
  if (recorder.active) return recorder.stop()
  el('recordPanel').showModal()
  refresh()
}
el('recordStart').onclick = () => {
  el('recordPanel').close()
  recorder.start()
}
window.addEventListener('beforeunload',event => {
  if (!recorder.active && !recorder.saving) return
  event.preventDefault()
  event.returnValue = true
})

el('expand').onclick = async () => {
  if (document.fullscreenElement) return document.exitFullscreen()
  if (document.body.classList.contains('focus')) return setFocus(false)
  setFocus(true)
  try { await document.documentElement.requestFullscreen() }
  catch { /* Keep the scoreboard layout if native fullscreen is unavailable. */ }
}
function setFocus(on) {
  document.body.classList.toggle('focus',on)
  tool('expand',on ? 'minimize' : 'maximize',on ? 'Exit fullscreen' : 'Fullscreen scoreboard')
}
document.onfullscreenchange = () => setFocus(Boolean(document.fullscreenElement))
document.onkeydown = event => {
  if (event.altKey || event.ctrlKey || event.metaKey) return
  if (event.code === 'KeyM' && event.target.tagName !== 'SELECT') {
    if (!event.repeat) el('sound').click()
    if (el('soundPanel').open) el('playing').textContent = muted ? 'Game muted' : 'Game sounds on'
    return
  }
  if (document.querySelector('dialog[open]')) return
  if (event.key === 'Escape') setFocus(false)
  if (event.code === 'Space') {
    if (event.target.matches('button:focus-visible,summary:focus-visible')) return
    event.preventDefault()
    if (!event.repeat && !(phase === 'armed' && performance.now()-endedAt < 800)) nextPhase()
  } else if (event.key === '+' || event.key === '=') adjust(1)
  else if (event.key === '-') adjust(-1)
  else if (!event.repeat && event.code === 'KeyF') el('floorCall').click()
  else if (!event.repeat && event.code === 'KeyH') el('handCall').click()
  else if (!event.repeat && event.code === 'KeyR') resetRound('keyboard')
}
el('help').onclick = () => el('guide').showModal()
el('pair').onclick = () => el('pairing').showModal()
document.querySelectorAll('.close').forEach(button => button.onclick = () => button.closest('dialog').close())
sound.enabled = !muted
const stopPreview = setupSoundPanel(sound,notify)
audioButton()
ref.reset('waiting',performance.now())
setupFusion(ref)
const recordingState=setupLab(ref)
const decision = setupDecisions(ref,() => total,notify)
const connect = setupCameras(ref,() => recorder.active,notify)
// A direct review link should not take over live phones or start a camera.
if (isReplayLink(location.hash)) {
  el('lab').addEventListener('close',() => {
    window.history.replaceState(null,'',location.pathname+location.search)
    connect()
  },{once:true})
  el('openLab').click()
} else connect()
history()
showPhase()
setInterval(refresh,250)
setInterval(() => ref.flush(performance.now()),30)
