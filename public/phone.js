import { readSetting, writeSetting } from './settings.js'
import { FramingGuide, telemetry } from './framing.js'
import { Tracker } from './vision.js'
import { Preview, previewFrame } from './preview.js'
import { TrackingLink } from './tracking-wire.js'
import { cameraFrames, PhoneWorkload } from './phone-frames.js'
import { PhoneClock } from './phone-clock.js'
import { PoseTracker } from './pose.js'
import { Visibility } from './visibility.js'

const video = document.querySelector('video')
const view = document.querySelector('#preview')
const toggle = document.querySelector('#toggle')
const rotate = document.querySelector('#rotate')
const dim = document.querySelector('#dim')
const guard = document.querySelector('#guard')
const guardState = document.querySelector('#guardState')
const guardWake = document.querySelector('#guardWake')
const guardRecording = document.querySelector('#guardRecording')
const unlock = document.querySelector('#unlock')
const connection = document.querySelector('#connection')
const cameraName = document.querySelector('#cameraName')
const tip = document.querySelector('#tip')
const warning = document.querySelector('#viewWarning')
const marker = document.querySelector('#marker')
const tracking = document.querySelector('#tracking')
const players = document.querySelector('#players')
const diagnostics = document.querySelector('#diagnostics')
const recording = document.querySelector('#recording')
const status = document.querySelector('#status')
const placeholder = document.querySelector('#placeholder')
const tracker = new Tracker(201)
const preview = new Preview()
const PREVIEW_EDGE = 800
const upright = document.createElement('canvas')
const rotated = upright.getContext('2d')
let token = location.hash.slice(1)
const defaultTip = tip.textContent

// An opaque device id lets the server distinguish a reconnect from a new
// angle. Keep the pairing token out of persistent storage.
function cameraId() {
  const id = Array.from(crypto.getRandomValues(new Uint8Array(16)),
    byte => byte.toString(16).padStart(2, '0')).join('')
  try {
    const saved = readSetting('camera')
    if (/^[a-f0-9]{32}$/.test(saved)) return saved
    writeSetting('camera', id)
  } catch {
    // Private browsing may limit storage. Reconnects in this tab still work.
  }
  return id
}

const id = cameraId()
const paired = document.querySelector('#paired')
const forget = document.querySelector('#forget')
const unpair = document.querySelector('#unpair')
const keepPaired = document.querySelector('#keepPaired')
const confirmForget = document.querySelector('#confirmForget')
const unpairError = document.querySelector('#unpairError')

function deviceRequest({ invite, remove } = {}) {
  // The page defaults to no-referrer. Allow the same-origin POST to carry
  // the Origin checked by Rust. URL fragments never enter the Referer.
  return fetch('/api/device?id=' + id + (remove ? '&forget=1' : ''), {
    method:'POST', credentials:'same-origin', referrerPolicy:'same-origin',
    headers:invite ? { Authorization:'Bearer ' + invite } : {}
  })
}

// Prove that the browser actually kept the HttpOnly cookie before dropping
// the invitation. A private tab can still use its original one-time URL.
async function pairDevice() {
  try {
    if (readSetting('camera') !== id) return false
    if (token) await deviceRequest({ invite:token })
    if ((await deviceRequest()).status !== 204) return false
    if (location.hash || location.search) history.replaceState(null, '', location.pathname)
    token = ''
    paired.hidden = false
    return true
  } catch {
    return false
  }
}

forget.onclick = () => {
  unpairError.hidden = true
  unpair.showModal()
}

confirmForget.onclick = async () => {
  if (!unpair.open || confirmForget.disabled) return
  confirmForget.disabled = true
  keepPaired.disabled = true
  try {
    const response = await deviceRequest({ remove:true })
    if (response.status !== 204) throw Error()
    unpair.close()
    stop('Scan the code on the laptop to pair again.')
    paired.hidden = toggle.disabled = true
  } catch {
    unpairError.hidden = false
  } finally {
    confirmForget.disabled = false
    keepPaired.disabled = false
  }
}
let stream, socket, reconnectTimer, wakeLock, cancelFrames, watchdog
let peerConnected = false
const trackingLink = new TrackingLink()
let frameAt = 0
let frameCount = 0
let fpsStart = 0
let clockTimer, clock = new PhoneClock()
let lastReplyAt = 0
let epoch = 0
let epochStart = 0
let turns = 0
let width = 0, height = 0
let bounds
let encoding, previewCanvas, lastPreview = 0, litePreview = false
let nextPreview = 0
let lightPreviewUntil = 0
let poseStatus = { type: 'poseStatus', state: 'loading', detail: '' }
let guide = new FramingGuide(), stats
let visibility, latestPose
let workload = new PhoneWorkload()

function warn(message) {
  if (warning.textContent === message) return
  warning.textContent = message
  warning.hidden = !message
  tip.hidden = !!message
}

function send(message) {
  if (socket?.readyState === WebSocket.OPEN) socket.send(JSON.stringify(message))
}

function sendFrame(type, capturedAt, data, capture) {
  if (!peerConnected || socket?.readyState !== WebSocket.OPEN) return false
  return trackingLink.send(socket,{ type,epoch,width,height,capturedAt,...data },capture)
}

const pose = new PoseTracker({
  onResult({ time, players: people }) {
    const capturedAt = clock.lookup(time)
    if (!peerConnected || capturedAt == null || time < epochStart) return
    latestPose = { time, people }
    sendFrame('pose', capturedAt, { players: people })
    const hint = guide.update(people,width/height,time)
    const count = people.length === 1 ? '1 player in view' : people.length + ' players in view'
    const label = hint || count
    if (players.textContent !== label) players.textContent = label
  },
  onStatus(state, detail) {
    poseStatus = { type: 'poseStatus', state, detail }
    send(poseStatus)
    players.textContent = {
      loading: 'Starting player detection',
      ready: 'Looking for players',
      error: 'Player detection unavailable · restart camera to retry',
      stopped: 'Player detection paused'
    }[state]
  }
})

function setConnection(message, connected = false) {
  peerConnected = connected
  recording.hidden = true
  connection.classList.toggle('online', connected)
  connection.textContent = message
  updateGuard()
}

function resetMotion(keepTarget = false) {
  tracker.reset(keepTarget)
  marker.hidden = true
  tracking.textContent = 'Looking for the ball'
}

function resetView() {
  epoch++
  clock.clearFrames()
  epochStart = fpsStart = performance.now()
  frameCount = nextPreview = lastPreview = 0
  if (encoding) previewCanvas = null
  encoding = null
  guide = new FramingGuide()
  stats = null
  latestPose = null
  workload = new PhoneWorkload()
  visibility?.reset()
  warn('')
  resetMotion()
  if (pose.state === 'error') pose.stop()
  else pose.reset()
  if (poseStatus.state === 'ready') players.textContent = 'Looking for players'
}

// Take three quick startup measurements, then space the probes out so one
// busy spell cannot affect an entire burst.
function syncClock(probe = 0) {
  send({ type: 'clock', sentAt: performance.now() })
  clockTimer = setTimeout(() => syncClock(probe + 1), probe < 2 ? 140 : 1600)
}

function disconnect() {
  clearTimeout(reconnectTimer)
  clearTimeout(clockTimer)
  trackingLink.close()
  preview.close()
  encoding = previewCanvas = null
  socket?.close()
  socket = null
  setConnection('Camera paused')
}

function connect() {
  clearTimeout(reconnectTimer)
  if (!stream || socket || document.hidden) return
  setConnection('Connecting to laptop…')
  const url = new URL('/ws', location.href)
  url.protocol = 'wss:'
  if (token) url.searchParams.set('token', token)
  url.searchParams.set('id', id)
  const client = new WebSocket(url)
  socket = client
  lastReplyAt = performance.now()
  clock = new PhoneClock()
  client.onopen = () => {
    if (client !== socket) return
    syncClock()
    send(poseStatus)
  }
  client.onmessage = event => {
    if (client !== socket) return
    const now = performance.now()
    const message = JSON.parse(event.data)
    trackingLink.handle(message)
    if (message.type === 'clock') {
      lastReplyAt = now
      if (clock.reply(message, now)) resetView()
    }
    if (message.type === 'peer') {
      cameraName.textContent = message.name
      setConnection(message.connected ? 'Connected to laptop' : 'Waiting for laptop…', message.connected)
      if (peerConnected) preview.open(client, id)
      else preview.close()
      resetView()
    }
    if (message.type === 'reset') resetMotion(true)
    if (message.type === 'recording') {
      recording.hidden = !message.active
      updateGuard()
      nextPreview = 0
    }
  }
  client.onclose = event => {
    if (client !== socket) return
    socket = null
    clearTimeout(clockTimer)
    trackingLink.close()
    preview.close()
    if (event.code === 4401) {
      if (unpair.open) unpair.close()
      paired.hidden = toggle.disabled = true
      stop('This link expired. Scan the current code on your laptop.')
    } else if (event.code === 4409) {
      stop('This camera is connected in another tab.')
    } else if (event.code === 4400) {
      stop('Tracking data could not be read. Reload this page and try again.')
    } else {
      setConnection('Reconnecting to laptop…')
      reconnectTimer = setTimeout(connect, 1800)
    }
  }
}

// Camera pixels are normally delivered upright, including in landscape.
// The Rotate button corrects devices that leave the view sideways.
// Keep the preview, tracking, pose and laptop in the same orientation.
function layout() {
  if (!width || !height) return
  const scale = Math.min(view.clientWidth / width, view.clientHeight / height)
  bounds = {
    width: width * scale, height: height * scale,
    left: (view.clientWidth - width * scale) / 2,
    top: (view.clientHeight - height * scale) / 2
  }
  video.style.width = video.videoWidth * scale + 'px'
  video.style.height = video.videoHeight * scale + 'px'
  video.style.transform = 'translate(-50%, -50%) rotate(' + (turns * 90) + 'deg)'
}

function updateGeometry(force = false) {
  if (!stream || !video.videoWidth || !video.videoHeight) return
  const w = turns % 2 ? video.videoHeight : video.videoWidth
  const h = turns % 2 ? video.videoWidth : video.videoHeight
  if (!force && w === width && h === height) return
  width = w
  height = h
  if (turns) {
    // Neither tracker nor the outgoing preview needs a full-resolution copy.
    const scale = Math.min(1, PREVIEW_EDGE / Math.max(width, height))
    upright.width = Math.round(width * scale)
    upright.height = Math.round(height * scale)
    rotated.translate(upright.width / 2, upright.height / 2)
    rotated.scale(upright.width / width, upright.height / height)
    rotated.rotate(turns * Math.PI / 2)
  }
  layout()
  resetView()
  updateDiagnostics()
}

function source(frame) {
  if (!turns) return frame
  rotated.drawImage(frame, -video.videoWidth / 2, -video.videoHeight / 2)
  return upright
}

rotate.addEventListener('click', () => {
  turns = (turns + 1) % 4
  updateGeometry(true)
})

function updateDiagnostics(fps) {
  const orientation = width >= height ? 'Landscape' : 'Portrait'
  diagnostics.textContent = orientation + ' · ' + width + '×' + height + (fps ? ' · ' + fps + ' fps' : '')
}

// Under sustained camera load, browsers can defer toBlob indefinitely.
// A smaller synchronous JPEG keeps the picture moving on those devices.
async function jpegBytes(canvas, fallback) {
  if (fallback) {
    const data = canvas.toDataURL('image/jpeg',.48)
    const raw = atob(data.slice(data.indexOf(',')+1))
    const bytes = new Uint8Array(raw.length)
    for (let i=0; i<raw.length; i++) bytes[i] = raw.charCodeAt(i)
    return bytes
  }
  const blob = await new Promise(resolve => canvas.toBlob(resolve,'image/jpeg',.58))
  return blob && new Uint8Array(await blob.arrayBuffer())
}

async function sharePreview(input, result, now, capturedAt, startedPose) {
  preview.check(now)
  const channel = preview.socket
  if (!workload.previewDue(now,nextPreview,startedPose) || channel?.readyState !== WebSocket.OPEN) return
  if (channel.bufferedAmount > 4096 || socket.bufferedAmount > 2048) {
    lightPreviewUntil = now + 5000
    return
  }
  if (encoding) {
    if (encoding.channel === channel && now-encoding.start < 420) return
    // A replacement socket invalidates the job. A missed deadline switches
    // this session to small frames, without periodically stalling again.
    if (encoding.channel === channel) litePreview = true
    previewCanvas = null
  }
  const job = encoding = {start:now,channel}
  const fallback = litePreview
  const { lite, fps } = workload.preview(now,!recording.hidden,fallback || now < lightPreviewUntil)
  const interval = 1000 / fps
  nextPreview = Math.max(now + interval / 2, nextPreview + interval)
  try {
    // The tracker already has an upright 480px image from this exposure.
    // toBlob snapshots it before the tracker draws the next frame.
    let canvas = tracker.canvas
    if (!lite) {
      const edge = recording.hidden ? 640 : PREVIEW_EDGE
      const scale = Math.min(1, edge / Math.max(width,height))
      const w = Math.round(width*scale), h = Math.round(height*scale)
      canvas = previewCanvas ??= document.createElement('canvas')
      if (canvas.width !== w || canvas.height !== h) {
        canvas.width = w
        canvas.height = h
      }
      canvas.getContext('2d').drawImage(input,0,0,w,h)
    }
    const bytes = await jpegBytes(canvas,fallback)
    if (encoding !== job || channel !== preview.socket || channel.readyState !== WebSocket.OPEN) return
    if (!bytes || bytes[0] !== 255 || bytes[1] !== 216 || bytes.length+26 > 192*1024 ||
        performance.now()-now > 420) {
      litePreview = true
      return
    }
    if (channel.bufferedAmount > 4096 || socket?.bufferedAmount > 2048) {
      lightPreviewUntil = performance.now() + 5000
      return
    }
    channel.send(previewFrame(bytes,epoch,capturedAt,result))
    lastPreview = preview.activity = performance.now()
  } catch {
    if (encoding === job) {
      litePreview = true
      previewCanvas = null
    }
  } finally {
    if (encoding === job) encoding = null
  }
}

function processFrame(frame, now, capture) {
  if (!stream || document.hidden) return
  updateGeometry()
  const captured = capture.time
  if (!bounds || captured < epochStart) return
  frameAt = now
  const input = source(frame)
  const result = tracker.update(input, captured)
  workload.observe(now, tracker.frameMs, pose)
  const capturedAt = peerConnected ? clock.capture(captured) : undefined
  let startedPose = false
  if (capturedAt != null) {
    if (result?.hitTime != null) result.hitTime = clock.lookup(result.hitTime) ?? null
    if (sendFrame('frame', capturedAt, { result, stats }, capture)) stats = undefined
    // The light scan is 416 px at most. Reuse this exposure's upright
    // 480 px ball image to avoid a second full camera read under load.
    startedPose = pose.update(pose.reducedLoad ? tracker.canvas : input, captured, performance.now()-captured) === true
    sharePreview(input, result, frameAt, capturedAt, startedPose)
  }
  guide.observe(result,width/height,captured)
  // Give player detection priority over advisory obstruction checks.
  if (workload.checkDue(now, startedPose || encoding?.start === now)) {
    // Both detectors use the same upright 480px image. Reuse the ball
    // canvas instead of reading and scaling the camera a second time.
    visibility.update(tracker.canvas, now, latestPose && now - latestPose.time < 600 ? latestPose.people : [])
  }
  frameCount++
  if (frameAt - fpsStart >= 1000) {
    stats = telemetry(tracker,pose,frameCount * 1000 / (frameAt - fpsStart))
    updateDiagnostics(Math.round(stats.fps))
    if (peerConnected) {
      diagnostics.textContent += trackingLink.datagrams ? ' · QUIC' : ' · WebSocket'
      const { lite } = workload.preview(now,!recording.hidden,litePreview || now < lightPreviewUntil)
      diagnostics.textContent += !lastPreview || now-lastPreview>1800 ? ' · Preview retrying' :
        lite ? ' · Preview lite' : ' · Preview live'
    }
    if (peerConnected && pose.reducedLoad && pose.state === 'ready') {
      diagnostics.textContent += ' · Lighter player scans'
      if (pose.lateResults >= 3) players.textContent = 'Player detection too slow'
    }
    fpsStart = frameAt
    frameCount = 0
  }
  if (guard.open) return
  if (!result) {
    if (!marker.hidden) tracking.textContent = 'Looking for the ball'
    marker.hidden = true
    return
  }
  if (marker.hidden) tracking.textContent = 'Tracking ball'
  marker.hidden = false
  marker.style.left = bounds.left + result.x * bounds.width + 'px'
  marker.style.top = bounds.top + result.y * bounds.height + 'px'
  marker.style.width = Math.max(24, 2 * result.r * bounds.width + 10) + 'px'
}

// The camera page has to stay visible. A modal prevents taps on the
// underlying controls while the live video remains mounted and playing.
let unlockTimer, requestingWake = false, retryWakeAt = 0

function updateGuard() {
  if (!guard.open) return
  const fresh = !document.hidden && performance.now()-frameAt < 2000
  guardState.classList.toggle('live',peerConnected && fresh)
  guardState.textContent = cameraName.textContent+' · '+(!fresh ? 'Camera paused' :
    peerConnected ? 'Camera live' : connection.textContent)
  guardRecording.hidden = recording.hidden
  const awake = wakeLock && !wakeLock.released
  guardWake.classList.toggle('warning',!awake && !requestingWake)
  guardWake.textContent = awake ? 'Screen wake lock active' : requestingWake ?
    'Requesting screen wake lock…' : 'Auto-lock may pause tracking. The phone declined or lacks screen wake lock.'
}

function resetUnlock() {
  clearTimeout(unlockTimer)
  unlockTimer = null
  unlock.textContent = 'Unlock controls'
  unlock.classList.remove('confirm')
}
dim.onclick = () => {
  if (!stream || guard.open) return
  resetUnlock()
  guard.showModal()
  keepAwake()
  updateGuard()
}
unlock.onclick = () => {
  if (unlockTimer != null) return guard.close()
  unlock.textContent = 'Tap again to unlock'
  unlock.classList.add('confirm')
  unlockTimer = setTimeout(resetUnlock,3000)
}
guard.onclose = resetUnlock

async function keepAwake() {
  if (!navigator.wakeLock || document.hidden || !stream || requestingWake ||
      (wakeLock && !wakeLock.released)) return
  requestingWake = true
  retryWakeAt = performance.now()+30000
  try {
    const lock = await navigator.wakeLock.request('screen')
    if (!stream || document.hidden) await lock.release()
    else {
      wakeLock = lock
      lock.addEventListener('release',() => {
        if (wakeLock !== lock) return
        wakeLock = null
        updateGuard()
      },{once:true})
    }
  } catch {
    // The device may reject the request during low power mode.
  } finally {
    requestingWake = false
    updateGuard()
  }
}

function pause() {
  resetUnlock()
  clearInterval(watchdog)
  cancelFrames?.()
  cancelFrames = null
  visibility?.stop()
  visibility = null
  warn('')
  disconnect()
  wakeLock?.release().catch(() => {})
  wakeLock = null
  updateGuard()
}

function resume() {
  if (!stream || document.hidden) return
  clearInterval(watchdog)
  cancelFrames?.()
  frameAt = performance.now()
  visibility ??= new Visibility(warn)
  updateGeometry(true)
  cancelFrames = cameraFrames(video,stream.getVideoTracks()[0],processFrame)
  connect()
  keepAwake()
  watchdog = setInterval(() => {
    if (document.hidden) return
    if (!wakeLock && performance.now() >= retryWakeAt) keepAwake()
    updateGuard()
    // A Wi-Fi handover can leave a WebSocket apparently open for minutes.
    // Replace the stale socket without reopening the camera.
    if (socket && performance.now() - lastReplyAt > 12000) {
      disconnect()
      connect()
    }
    if (performance.now() - frameAt < 2000) return
    if (performance.now() - frameAt > 8000) return stop('Camera paused. Start again to resume.')
    diagnostics.textContent = 'Camera paused · retrying…'
    resetView()
    cancelFrames()
    cancelFrames = cameraFrames(video,stream.getVideoTracks()[0],processFrame)
    video.play().catch(() => {})
  }, 2000)
}

function stop(message = defaultTip) {
  if (guard.open) guard.close()
  dim.hidden = true
  pause()
  pose.stop()
  stream?.getTracks().forEach(track => track.stop())
  stream = null
  video.srcObject = null
  litePreview = false
  turns = width = height = 0
  bounds = null
  placeholder.hidden = false
  status.hidden = diagnostics.hidden = rotate.hidden = true
  resetMotion()
  setConnection('Camera off')
  toggle.textContent = 'Start camera'
  toggle.classList.remove('running')
  tip.textContent = message
}

async function start() {
  toggle.disabled = true
  setConnection('Opening camera…')
  try {
    stream = await navigator.mediaDevices.getUserMedia({
      audio: false,
      video: { facingMode: { ideal: 'environment' }, width: { ideal: 1280 }, height: { ideal: 720 } }
    })
    video.srcObject = stream
    await video.play()
    stream.getVideoTracks()[0].onended = () => stop('Camera interrupted. Start again to resume.')
    placeholder.hidden = true
    status.hidden = diagnostics.hidden = rotate.hidden = dim.hidden = false
    toggle.textContent = 'Stop camera'
    toggle.classList.add('running')
    tip.textContent = 'Sideways? Tap Rotate until everyone is upright. Keep heads and feet in view.'
    resume()
  } catch (error) {
    stop(error.name === 'NotAllowedError'
      ? 'Allow camera access in your browser settings, then try again.'
      : 'Could not open the camera. Close other camera apps and try again.')
  } finally {
    toggle.disabled = false
  }
}

toggle.addEventListener('click', () => stream ? stop() : start())
window.addEventListener('pagehide', () => stop())
video.addEventListener('resize', () => updateGeometry())
new ResizeObserver(layout).observe(view)
function reorient() {
  turns = 0
  updateGeometry(true)
}
if (screen.orientation?.addEventListener) screen.orientation.addEventListener('change', reorient)
else window.addEventListener('orientationchange', reorient)

document.addEventListener('visibilitychange', () => {
  if (!stream || toggle.disabled) return
  if (document.hidden) return pause()
  video.play().then(resume).catch(() => stop('Camera paused. Start again to resume.'))
})

toggle.disabled = true
if ((await pairDevice() || token) && navigator.mediaDevices?.getUserMedia) {
  toggle.disabled = false
} else {
  tip.textContent = token || !paired.hidden
    ? 'Open the secure pairing link in Safari or Chrome to enable camera access.'
    : 'Scan the pairing code on your laptop to connect this phone.'
}
