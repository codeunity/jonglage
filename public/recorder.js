import { minimumPairs } from './ball-geometry.js'
import { recordingZip } from './recording-zip.js'

const width = 1280
const height = 720
const header = 64
const gap = 8
const fps = 20
const limit = 15 * 60 * 1000

function drawView(ctx, { source, name, aspect, ball, age }, x, y, h) {
  const w = h * aspect
  ctx.drawImage(source, x, y, w, h)

  // Keep the action clear for reviewing missed touches. The only overlay
  // is the camera label, moved to the opposite corner if the ball is near.
  const label = age == null ? name : name + ' · ' + age + ' ms'
  const size = Math.max(12, Math.min(16, h / 24))
  ctx.font = '700 ' + size + 'px Mona, Arial, sans-serif'
  const labelWidth = Math.min(w - 16, ctx.measureText(label).width + 16)
  const labelHeight = size + 8
  const nearby = ball && (ball.x - ball.r) * w < labelWidth + 18 &&
    ball.y * h - ball.r * w < labelHeight + 18
  const top = nearby ? y + h - labelHeight - 8 : y + 8
  ctx.fillStyle = '#090e14bd'
  ctx.fillRect(x + 8, top, labelWidth, labelHeight)
  ctx.fillStyle = 'white'
  ctx.fillText(label, x + 16, top + labelHeight / 2, labelWidth - 16)
}

// Write the actual laptop calibration state into the recording, even
// when no tracking log is downloaded. Keep all diagnostics off the tiles.
const hints={waiting:'needs ball',brief:'keep moving',narrow:'vary path',
  geometry:'check angle',mismatch:'check view',confirming:'confirming',relearning:'relearning'}
export function calibrationCaption(frame,now) {
  const info=frame?.fusion
  if (!info?.sources || now-frame.t>950) return 'Waiting for camera data'
  if (info.sources===1) return 'One camera'
  const parts=[info.aligned+'/'+info.sources+' aligned']
  for (const {name,calibration:c} of info.cameras) {
    if (c) parts.push(name+' '+(c.offset>0 ? '+' : '')+c.offset+' ms')
  }
  for (const {name,state,pairs} of info.pending ?? []) {
    const floor=info.cameras.some(c=>c.name===name) ? ' floor only, ' : ' '
    parts.push(name+floor+(state==='collecting' ? pairs+'/'+minimumPairs : hints[state] ?? state))
  }
  if (frame.triangulated && !frame.ballEstimated) parts.push('Triangulated')
  else if (frame.delayedStereo) parts.push('Delayed stereo')
  return parts.join(' · ')
}

function drawFrame(ctx, views, { score, clock, label, event, frame }) {
  ctx.fillStyle = '#0c1116'
  ctx.fillRect(0, 0, width, height)
  ctx.textBaseline = 'middle'
  ctx.font = '700 38px Mona, Arial, sans-serif'
  ctx.fillStyle = '#ff760d'
  ctx.fillText(score, 20, header / 2, 134)
  const unitX = 32 + Math.min(ctx.measureText(score).width, 134)
  ctx.font = '700 20px Mona, Arial, sans-serif'
  ctx.fillStyle = '#fff'
  ctx.fillText('Touches', unitX, header / 2)
  ctx.fillText(clock, unitX + 132, header / 2, 100)
  ctx.fillStyle = '#c7cdd5'
  const stateX=unitX+252
  ctx.fillText(label, stateX, frame ? 21 : header/2, 340)
  if (frame) {
    ctx.font='700 14px Mona, Arial, sans-serif'
    ctx.fillText(calibrationCaption(frame,performance.now()), stateX, 46, width-492-stateX)
    ctx.font='700 20px Mona, Arial, sans-serif'
  }
  ctx.textAlign = 'right'
  ctx.fillStyle = '#ff9140'
  ctx.fillText(event, width - 20, header / 2, 460)
  ctx.textAlign = 'left'

  const ready = views.filter(({ source, aspect }) => source && Number.isFinite(aspect) && aspect > 0 &&
    (source.videoWidth ?? source.width) && (source.videoHeight ?? source.height) &&
    (source.readyState === undefined || source.readyState >= 2))
  if (!ready.length) {
    ctx.textAlign = 'center'
    ctx.fillStyle = '#c7cdd5'
    ctx.fillText('Waiting for a camera…', width / 2, height / 2)
    ctx.textAlign = 'left'
    return
  }

  // Fit each row by its combined aspect ratio so portrait phones can sit
  // alongside landscape cameras without cropping any of the action.
  const sumAspect = list => list.reduce((sum, view) => sum + view.aspect, 0)
  const rows = Math.min(ready.length, Math.max(1, Math.round(Math.sqrt(sumAspect(ready) * (height - header) / width))))
  const rowHeight = (height - header) / rows
  let first = 0
  for (let i = 0; i < rows; i++) {
    const count = Math.ceil((ready.length - first) / (rows - i))
    const row = ready.slice(first, first + count)
    first += count
    const aspect = sumAspect(row)
    const h = Math.min(rowHeight - gap, (width - (count + 1) * gap) / aspect)
    const y = header + i * rowHeight + (rowHeight - gap - h) / 2
    let x = (width - h * aspect - (count - 1) * gap) / 2
    for (const view of row) {
      drawView(ctx, view, x, y, h)
      x += view.aspect * h + gap
    }
  }
}

// Both entries and any separately downloaded log identify the same take.
const recordingStamp = () => new Date().toISOString().slice(0, 19).replaceAll(':', '-')

function download(chunks, mimeType, stamp, extension = mimeType.includes('mp4') ? '.mp4' : '.webm') {
  const file = new Blob(chunks, { type: mimeType })
  const link = document.createElement('a')
  link.download = 'jonglage-' + stamp + extension
  link.href = URL.createObjectURL(file)
  link.click()
  setTimeout(() => URL.revokeObjectURL(link.href), 60000)
}

// Preserve capture and arrival times on the laptop clock. Video previews
// have a different frame rate and can repeat while tracking stays live.
// Batch into blobs so a long recording need not retain thousands of poses
// as JS objects or stringify the entire session on the final video frame.
export class TrackingLog {
  chunks = []
  buffer = ''
  views = new Map()

  constructor(state,stamp = recordingStamp()) {
    this.stamp = stamp
    this.write('start',{ version:1,...state })
  }

  write(type,data) {
    this.buffer += JSON.stringify({ at:performance.now(),type,...data })+'\n'
    if (this.buffer.length >= 262144) {
      this.chunks.push(new Blob([this.buffer]))
      this.buffer = ''
    }
  }

  input(view,type,time,value) {
    // Only session-local numbers identify cameras in the file.
    let camera = this.views.get(view)
    if (!camera) {
      camera = { id:this.views.size }
      this.views.set(view,camera)
    }
    const { width,height,epoch } = view
    if (camera.width !== width || camera.height !== height || camera.epoch !== epoch) {
      Object.assign(camera,{ width,height,epoch })
      this.write('camera',{ camera:camera.id,name:view.name,width,height,epoch })
    }
    this.write(type,{ camera:camera.id,time,value })
  }

  health(view,time) {
    const camera = this.views.get(view)
    if (!camera || (camera.state === view.state && time-camera.reported < 1000)) return
    camera.state = view.state
    camera.reported = time
    const age = t => Number.isFinite(t) ? Math.max(0,Math.round(time-t)) : null
    const { fps,poseFps,poseMs } = view.stats ?? {}
    this.write('cameraStatus',{ camera:camera.id,time,state:view.state,
      frameAgeMs:age(view.frameTime),poseAgeMs:age(view.poses.at(-1)?.time),fps,poseFps,poseMs })
  }

  calibration(frame) {
    // Capture state changes immediately and refresh the fit details once
    // per second. No poses, camera connection IDs or pixels in these rows.
    const {t:time,fusion:{primary,sources,aligned,cameras,pending=[]}}=frame
    const state=[primary,sources,aligned,...cameras.map(c=>c.name+(c.calibration ? '*' : '')),
      ...pending.map(p=>p.name+'/'+p.state)].join('|')
    if (state!==this.lastState || time-this.lastCalibration>=1000) {
      this.lastState=state
      this.lastCalibration=time
      this.write('calibration',{time,primary,sources,aligned,cameras,pending})
    }
    if (frame.triangulated && !frame.ballEstimated) this.write('triangulation',{time,ball:frame.ball})
    for (const hit of frame.delayedStereo ?? []) this.write('stereoMatch',{...hit,received:time})
  }

  finish() {
    this.write('stop')
    this.views.clear()
  }

  blob() {
    return new Blob([...this.chunks,this.buffer],{type:'application/x-ndjson'})
  }

  download() {
    download([this.blob()],'application/x-ndjson',this.stamp,'.tracking.jsonl')
  }
}

export class SessionRecorder {
  saving = 0

  constructor({ getViews, getScore, getTracking, onState, onError }) {
    Object.assign(this, { getViews, getScore, getTracking, onState, onError })
  }

  get supported() {
    return typeof MediaRecorder !== 'undefined' && !!HTMLCanvasElement.prototype.captureStream
  }

  get active() {
    return !!this.session
  }

  start() {
    if (this.active) return
    if (!this.supported) return this.onError('Recording is unavailable in this browser.')
    const canvas = document.createElement('canvas')
    canvas.width = width
    canvas.height = height
    // The encoder reads the entire composite on every frame. Avoid waiting
    // for GPU readback while the pose workers are starting up.
    const ctx = canvas.getContext('2d', { alpha:false, willReadFrequently:true })
    const chunks = []
    let stream
    try {
      stream = canvas.captureStream(fps)
      // Prefer seekable H.264 MP4 for frame review. Other browsers can use
      // their default encoder. The canvas stream has no microphone track.
      const options = { videoBitsPerSecond: 3000000 }
      const mp4 = 'video/mp4;codecs=avc1.42E01F'
      if (MediaRecorder.isTypeSupported?.(mp4)) options.mimeType = mp4
      const recorder = new MediaRecorder(stream, options)
      const stamp = recordingStamp()
      const state = this.getTracking?.()
      // Bind the log to this encoder. Another recording can begin while
      // this one is still flushing its final chunks or building its ZIP.
      const session = { log:state ? new TrackingLog(state,stamp) : null }
      recorder.onstart = () => {
        session.ready = true
        if (session.drain) {
          clearTimeout(session.drain)
          session.drain = setTimeout(session.finalize,100)
        }
      }
      session.finalize = () => {
        if (recorder.state !== 'inactive') recorder.stop()
      }
      recorder.ondataavailable = ({ data }) => {
        if (data.size) chunks.push(data)
      }
      recorder.onerror = () => { session.failed = true }
      recorder.onstop = async () => {
        clearTimeout(session.drain)
        this.endCapture(session)
        stream.getTracks().forEach(track => track.stop())
        try {
          if (!chunks.length) {
            session.log?.download()
            return this.onError('No video was recorded. Try recording again.')
          }
          const type = chunks[0].type || recorder.mimeType
          if (session.log) {
            try {
              const archive = await recordingZip(stamp,new Blob(chunks,{type}),session.log.blob())
              download([archive],'application/zip',stamp,'.zip')
            } catch {
              download(chunks,type,stamp)
              return this.onError('Could not package the log. Video downloaded separately. Open Record to save the log.')
            }
          } else download(chunks,type,stamp)
          if (session.failed) this.onError('Recording stopped early. Check the downloaded clip.')
        } catch {
          this.onError('This browser could not download the recording.')
        } finally {
          this.saving--
        }
      }
      const draw = () => {
        try {
          drawFrame(ctx, this.getViews(), this.getScore())
        } catch {
          session.failed = true
          this.stop()
        }
      }
      recorder.start(1000)
      this.session = session
      session.frames = setInterval(draw, 1000 / fps)
      session.timeout = setTimeout(() => this.stop(), limit)
      this.onState(true,session.log)
      draw()
    } catch {
      stream?.getTracks().forEach(track => track.stop())
      this.onError('Could not start recording. Try another browser.')
    }
  }

  endCapture(session) {
    if (session !== this.session) return
    clearInterval(session.frames)
    clearTimeout(session.timeout)
    this.saving++
    this.session = null
    this.onState(false,session.log)
    session.log?.finish()
  }

  stop() {
    const session = this.session
    if (!session) return
    this.endCapture(session)
    // A cold encoder can still be starting when Stop is pressed. Freeze
    // the canvas and log immediately, then let queued frames finish encoding.
    if (session.ready) session.finalize()
    else session.drain = setTimeout(session.finalize,1800)
  }
}
