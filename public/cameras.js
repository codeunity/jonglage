import { readSetting, writeSetting } from './settings.js'
import { FramingGuide, telemetry } from './framing.js'
import { Tracker } from './vision.js'
import { PoseTracker } from './pose.js'
import { Preview, previewInfo } from './preview.js'
import { RelayClock } from './relay-clock.js'
import { Visibility } from './visibility.js'

const el = id => document.getElementById(id)
function text(node, value) {
  if (node.textContent !== value) node.textContent = value
}
const tileList = el('views')
const defaultHelp = el('cameraHelp').textContent
const video = document.createElement('video')
video.muted = video.playsInline = video.autoplay = true
const tracker = new Tracker()
const clock = new RelayClock()
let frameId, lastVideoTime, socket, retry
let ref, recording, notify, pose
const dialog = el('largeView')
const largeCanvas = dialog.querySelector('canvas')
const viewHint = el('viewHint')
const defaultHint = viewHint.textContent
let selected
dialog.onclose = () => { selected = null }

function send(packet) {
  if (socket?.readyState === WebSocket.OPEN) socket.send(JSON.stringify(packet))
}
export function recordingStatus(active) {
  const laptop = ref.views.get('laptop')
  if (!active && laptop) laptop.recorded = null
  send({ type:'recording', active })
}

export function resetCameras() {
  tracker.reset(true)
  send({ type:'reset' })
}

function people(view, now) {
  const pose = view.poses.at(-1)
  return pose && now-pose.time < 600 ? pose.people : []
}

function previewHint(view) {
  text(viewHint,view.warning || view.guidance || defaultHint)
  viewHint.classList.toggle('warning',!!view.warning)
}

function warn(view, message) {
  if (ref.views.get(view.id) !== view || view.warning === message) return
  view.warning = message
  text(view.alert,message)
  view.alert.hidden = !message
  if (view === selected) previewHint(view)
  warningSummary()
}

function resetVisibility(view) {
  view.lastCheck = -Infinity
  view.overview = null
  view.visibility.reset()
  warn(view,'')
}

function warningSummary() {
  const affected = [...ref.views.values()].filter(view => view.warning)
  const summary = el('cameraWarning')
  summary.hidden = !affected.length
  if (!affected.length) return text(summary,'')
  const names = affected.map(view => view.name).join(', ')
  const message = affected.every(view => view.warning === affected[0].warning) ?
    affected[0].warning : 'Check these views for obstructions near the players.'
  text(summary,names + ' · ' + message)
}

export function clips() {
  const now = performance.now()
  return [...ref.views.values()].filter(v => now-v.imageAt < 1400).map(view => ({
    name:view.name, source:view.recorded ?? view.source, aspect:view.aspect, ball:view.ball,
    age:Number.isFinite(view.captured) ? Math.round(now-view.captured) : null
  }))
}

function draw(view, canvas, detailed) {
  const source = view.source
  const w = source.videoWidth ?? source.width, h = source.videoHeight ?? source.height
  if (!w || !h) return
  const scale = Math.min(1, (detailed ? 1280 : 560) / Math.max(w,h))
  const width = Math.round(w*scale), height = Math.round(h*scale)
  if (canvas.width !== width || canvas.height !== height) {
    canvas.width = width
    canvas.height = height
    if (detailed) dialog.style.setProperty('--camera-ratio', width/height)
  }
  const ctx = canvas.getContext('2d')
  ctx.drawImage(source,0,0,width,height)
  const size = Math.max(2, Math.max(width,height)/330)
  const ball = view.ball
  if (ball) {
    ctx.beginPath()
    ctx.arc(ball.x*width,ball.y*height,ball.r*width+size*1.6,0,Math.PI*2)
    ctx.lineWidth = size
    ctx.strokeStyle = '#ff760d'
    ctx.stroke()
  }
  if (!detailed) return
  for (const person of people(view, performance.now())) {
    const x = person.shoulders.x/view.aspect*width
    const y = (person.shoulders.y+.18*person.scale)*height
    if (ball && Math.hypot(x-ball.x*width,y-ball.y*height) < ball.r*width+size*9) continue
    ctx.beginPath()
    ctx.arc(x,y,size*6,0,Math.PI*2)
    ctx.fillStyle = '#10151ceb'
    ctx.fill()
    ctx.fillStyle = '#fff'
    ctx.textAlign = 'center'
    ctx.textBaseline = 'middle'
    ctx.font = 'bold ' + (size*6) + 'px Arial'
    ctx.fillText(person.id,x,y)
  }
}

function showPreview(view, now) {
  const waiting = now-view.imageAt > 1800
  if (waiting) text(el('waitingImage'),view.id === 'laptop' ? 'Waiting for laptop camera…' :
    now-view.frameTime < 1450 ? 'Tracking is live · Restoring phone picture…' : 'Waiting for phone frames · Keep the camera page open')
  if (largeCanvas.hidden !== waiting) {
    el('waitingImage').hidden = !waiting
    largeCanvas.hidden = waiting
  }
  if (!waiting) draw(view,largeCanvas,true)
}

function paint(view, now) {
  view.imageAt = now
  // Check clean camera pixels even while the scoreboard hides the previews.
  if (now-view.lastCheck >= 200) {
    view.lastCheck = now
    view.visibility.update(view.source,now,people(view,now))
  }
  if (!document.body.classList.contains('focus') && now-view.lastPaint > 60) {
    draw(view,view.canvas,false)
    view.lastPaint = now
  }
  if (view === selected) showPreview(view,now)
}

async function remotePreview(view, blob) {
  const now = performance.now()
  if (view.decoding && now-view.decoding.start < 850) return
  const job = view.decoding = {start:now}
  const origin=clock.origin(now)
  let image
  try {
    const info = await previewInfo(blob)
    image = await createImageBitmap(blob)
    if (view.decoding !== job || ref.views.get(view.id) !== view) return
    // JPEG and pose streams arrive independently after a rotation. Discard
    // older epochs, but don't wait for tracking to show the new picture.
    if (info && (info.epoch < view.epoch || info.epoch < view.imageEpoch)) return
    view.imageEpoch = info?.epoch
    const source = view.source
    if (image.width !== source.width || image.height !== source.height) {
      source.width = image.width
      source.height = image.height
    }
    source.getContext('2d').drawImage(image, 0, 0)
    view.ball = info?.ball
    view.captured = info ? info.capturedAt - origin : null
    paint(view, performance.now())
  } catch { /* A damaged JPEG can be discarded independently. */ }
  finally {
    image?.close()
    if (view.decoding === job) view.decoding = null
  }
}

function add(id, name) {
  if (ref.views.has(id)) remove(id)
  const view = ref.add(id)
  const tile = document.createElement('button')
  tile.className = 'tile'
  tile.innerHTML = `<span class="camFrame">
    <canvas></canvas><span class="camName"></span><span class="camState"></span>
    <span class="camZoom">Enlarge <i></i></span>
  </span><span class="warning" hidden></span>`
  tile.querySelector('.camName').textContent = name
  tile.querySelector('i').style.setProperty('--icon','url(/icons/maximize.svg)')
  tile.title = 'Enlarge ' + name + ' preview'
  tile.setAttribute('aria-haspopup','dialog')
  tile.onclick = () => {
    selected = view
    el('viewTitle').textContent = view.name
    previewHint(view)
    showPreview(view,performance.now())
    dialog.showModal()
  }
  tileList.append(tile)
  Object.assign(view, { id,name,tile,canvas:tile.querySelector('canvas'), state:'loading',
    guide:new FramingGuide(), guidance:'', warning:'', alert:tile.querySelector('.warning'), lastCheck:-Infinity,
    label:tile.querySelector('.camState'), imageAt:-Infinity, lastPaint:-Infinity })
  view.visibility = new Visibility(message => warn(view,message), (people,time) => {
    view.overview = {time,people}
    view.scene(people,time)
  })
  if (id === 'laptop') view.source = video
  else {
    view.source = document.createElement('canvas')
    view.preview = new Preview(blob => remotePreview(view,blob))
    view.preview.open(socket,id)
  }
  return view
}

function remove(id) {
  const view = ref.views.get(id)
  if (!view) return
  if (view === selected) dialog.close()
  view.visibility.stop()
  warn(view,'')
  view.preview?.close()
  view.tile.remove()
  ref.remove(id)
}

function geometry(view, width, height, epoch) {
  if (!view.resize(width,height,epoch)) return
  ref.invalidate(view)
  view.guide = new FramingGuide()
  view.guidance = ''
  view.stats = view.sample = null
  view.streamStarted = view.fpsSince = performance.now()
  view.frames = 0
  resetVisibility(view)
  if (view.imageEpoch == null || view.imageEpoch < epoch) {
    view.imageAt = -Infinity
    view.lastPaint = -Infinity
    view.canvas.width = 0
  }
  if (view === selected) showPreview(view,performance.now())
}

function nextFrame() {
  frameId = video.requestVideoFrameCallback ? video.requestVideoFrameCallback(frame) : requestAnimationFrame(frame)
}

function frame(now, metadata) {
  const view = ref.views.get('laptop')
  if (!view) return
  nextFrame()
  if (video.readyState < 2 || lastVideoTime === video.currentTime) return
  lastVideoTime = video.currentTime
  const captured = metadata?.captureTime > 0 && metadata.captureTime <= now ? metadata.captureTime : now
  if (now-captured > 550) return
  geometry(view,video.videoWidth,video.videoHeight,0)
  view.captured = captured
  view.ball = tracker.update(video,captured)
  // Keep the frame paired with its capture time. The video may have
  // advanced by the time the recorder composites all cameras.
  if (recording()) {
    view.recorded ??= document.createElement('canvas')
    if (view.recorded.width !== view.width || view.recorded.height !== view.height) {
      view.recorded.width = view.width
      view.recorded.height = view.height
    }
    view.recorded.getContext('2d').drawImage(video,0,0)
  }
  view.sample = view.ball
  view.guide.observe(view.sample,view.aspect,captured)
  view.frames++
  if (now-view.fpsSince >= 1000) {
    view.stats = telemetry(tracker,pose,view.frames*1000/(now-view.fpsSince))
    view.frames = 0
    view.fpsSince = now
  }
  ref.observe('laptop',view.ball,captured)
  pose.update(video,captured)
  paint(view,performance.now())
}

function stopCamera() {
  if (video.cancelVideoFrameCallback) video.cancelVideoFrameCallback(frameId)
  else cancelAnimationFrame(frameId)
  video.srcObject?.getTracks().forEach(track => track.stop())
  video.srcObject = null
  pose?.stop()
  tracker.reset()
  remove('laptop')
}

function rememberCamera(enabled) {
  try { writeSetting('laptop',enabled ? 'on' : 'off') } catch {}
}

el('camera').onclick = () => {
  if (!video.srcObject) return startCamera()
  rememberCamera(false)
  stopCamera()
}

async function restoreCamera() {
  // Avoid a new permission prompt on load and respect a deliberate stop.
  try {
    const permission = await navigator.permissions.query({name:'camera'})
    if (permission.state === 'granted' && readSetting('laptop') !== 'off') {
      startCamera()
    }
  } catch { /* Camera permission queries are unavailable in some browsers. */ }
}

async function startCamera() {
  const button = el('camera')
  if (button.disabled || video.srcObject) return
  button.disabled = true
  try {
    const stream = await navigator.mediaDevices.getUserMedia({video:{width:{ideal:1280},frameRate:{ideal:30}},audio:false})
    video.srcObject = stream
    stream.getVideoTracks()[0].onended = stopCamera
    await video.play()
    const view = add('laptop','Laptop')
    pose = new PoseTracker({
      parallel:true,
      onStatus(state) { view.state = state },
      onResult({time, players}) { view.pose(players,time) }
    })
    lastVideoTime = -1
    nextFrame()
    rememberCamera(true)
  } catch (error) {
    stopCamera()
    notify(error.name === 'NotAllowedError' ? 'Allow camera access in your browser’s site settings.' :
      'Camera unavailable. Close other camera apps or connect a phone.')
  } finally { button.disabled = false }
}

function packet(data) {
  const { id, type, epoch, width, height, capturedAt } = data
  if (type === 'peer') {
    if (data.connected) add(id,data.name)
    else remove(id)
    return
  }
  const view = ref.views.get(id)
  if (!view) return
  if (type === 'poseStatus') { view.state = data.state; return }
  if (type !== 'frame' && type !== 'pose') return
  const now=performance.now(), origin=clock.origin(now)
  const time = capturedAt-origin
  const lag = now-time
  if (epoch < view.epoch || lag > (type === 'pose' ? 800 : 500) || lag < -180) return
  geometry(view,width,height,epoch)
  if (type === 'pose') view.pose(data.players,time)
  else {
    if (time<=view.frameTime) return
    if (data.result?.hitTime != null) data.result.hitTime -= origin
    view.sample = data.result
    view.guide.observe(view.sample,view.aspect,time)
    if (data.stats) view.stats = data.stats
    ref.observe(id,data.result,time)
  }
}

async function connect() {
  clearTimeout(retry)
  try {
    const response = await fetch('/api/pair')
    const {url,qr,token} = await response.json()
    el('qr').hidden = !qr
    if (!qr) {
      el('network').textContent = 'No local network available. Connect to Wi-Fi and restart Jonglage.'
      return
    }
    el('qr').src = qr
    el('network').textContent = 'If your phone flags the local certificate, verify the address is ' + new URL(url).host + ' before continuing.'
    socket = new WebSocket('ws://' + location.host + '/ws?token=' + token)
    socket.onopen = () => { if (recording()) recordingStatus(true) }
    socket.onmessage = event => packet(JSON.parse(event.data))
    socket.onclose = event => {
      for (const id of ref.views.keys()) if (id !== 'laptop') remove(id)
      el('qr').hidden = true
      if (event.code === 4409) {
        el('network').textContent = 'Another tab controls the phones. Reload to take over.'
      } else {
        el('network').textContent = 'Reconnecting to the local server…'
        retry = setTimeout(connect,2000)
      }
    }
  } catch {
    el('qr').hidden = true
    el('network').textContent = 'Waiting for the local server…'
    retry = setTimeout(connect,3000)
  }
}

export function setupCameras(referee, isRecording, showMessage) {
  ref = referee
  recording = isRecording
  notify = showMessage
  return () => {
    connect()
    restoreCamera()
  }
}

export function status(now) {
  const list = [...ref.views.values()]
  const laptop = ref.views.has('laptop')
  const phones = list.length-Number(laptop)
  const active = list.filter(v => now-v.frameTime < 1450)
  let poseReady = false, tracking = false
  for (const view of list) {
    const current = people(view,now)
    const count = current.length
    const hint = view.guide.update(current,view.aspect,now)
    if (hint !== view.guidance) {
      view.guidance = hint
      if (view === selected) previewHint(view)
    }
    text(view.alert,view.warning || hint)
    view.alert.hidden = !view.warning && !hint
    const seen = now-view.seen < 350
    const live = active.includes(view)
    const delayed = now-(view.poses.at(-1)?.time ?? view.streamStarted) > 3000
    ref.trace?.health(view,now)
    if (live) view.preview?.check(now)
    view.tile.classList.toggle('seen', live && seen)
    text(view.label, !live ? 'Waiting for frames…' : now-view.imageAt > 1800 ? 'Tracking live · Restoring picture…' :
      view.state === 'error' ? 'Players unavailable' : view.state !== 'ready' ? 'Finding players…' :
      delayed ? 'Ball only · Player data delayed' :
      count + (count === 1 ? ' player' : ' players') + (seen ? ' · Ball in view' : ''))
    if (now-view.imageAt > 1800) {
      if (view.lastCheck !== -Infinity) resetVisibility(view)
      if (view === selected) showPreview(view,now)
    }
    const aria = view.tile.title + '. ' + view.label.textContent + (view.warning ? '. ' + view.warning : '')
    if (view.tile.getAttribute('aria-label') !== aria) view.tile.setAttribute('aria-label',aria)
    if (live && count) poseReady = true
    if (live && seen) tracking = true
  }
  tileList.hidden = !list.length
  tileList.classList.toggle('grid',list.length > 1)
  el('placeholder').hidden = !!list.length
  text(el('connected'), active.length + ' active')
  text(el('camera').querySelector('span'), laptop ? 'Stop laptop camera' : 'Enable laptop camera')
  el('camera').querySelector('i').style.setProperty('--icon',laptop ? 'url(/icons/video-off.svg)' : 'url(/icons/video.svg)')
  text(el('phoneStatus'), phones ? phones + ' connected · Scan again to add' : 'Cover another angle')
  text(el('paired'), phones ? list.filter(v => v.id !== 'laptop').map(v => v.name).join(' · ') + ' connected' : 'Waiting for a phone…')
  const advice = list.find(view => view.guidance)
  text(el('cameraHelp'), !list.length ? defaultHelp : advice ? 'Try a second view from the side, facing across the group. Keep the floor and high arcs in view.' : list.every(v => v.state === 'error') ?
    'Player detection unavailable. Use Solo for ball tracking or try another camera.' :
    'Open a view to check player numbers. The orange ring follows the blue ball.')
  return { active:active.length, tracking, poseReady }
}
