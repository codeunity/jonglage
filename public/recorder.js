const width = 1280
const height = 720
const header = 64
const gap = 8
const fps = 20
const limit = 5 * 60 * 1000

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

function drawFrame(ctx, views, { score, clock, label, event }) {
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
  ctx.fillText(label, unitX + 252, header / 2, 340)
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

function download(chunks, mimeType) {
  const file = new Blob(chunks, { type: mimeType })
  const link = document.createElement('a')
  const stamp = new Date().toISOString().slice(0, 19).replaceAll(':', '-')
  link.download = 'jonglage-' + stamp + (mimeType.includes('mp4') ? '.mp4' : '.webm')
  link.href = URL.createObjectURL(file)
  link.click()
  setTimeout(() => URL.revokeObjectURL(link.href), 60000)
}

export class SessionRecorder {
  constructor({ getViews, getScore, onState, onError }) {
    Object.assign(this, { getViews, getScore, onState, onError })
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
    const ctx = canvas.getContext('2d', { alpha: false })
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
      const session = { recorder, stream }
      recorder.ondataavailable = ({ data }) => {
        if (data.size) chunks.push(data)
      }
      recorder.onerror = () => { session.failed = true }
      recorder.onstop = () => {
        this.release(session)
        this.session = null
        this.onState(false)
        if (!chunks.length) return this.onError('No video was recorded. Try recording again.')
        try {
          download(chunks, chunks[0].type || recorder.mimeType)
        } catch {
          return this.onError('This browser could not download the recording.')
        }
        if (session.failed) this.onError('Recording stopped early. Check the downloaded clip.')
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
      this.onState(true)
      draw()
    } catch {
      stream?.getTracks().forEach(track => track.stop())
      this.onError('Could not start recording. Try another browser.')
    }
  }

  release(session) {
    clearInterval(session.frames)
    clearTimeout(session.timeout)
    session.stream.getTracks().forEach(track => track.stop())
  }

  stop() {
    if (!this.session || this.session.recorder.state === 'inactive') return
    this.session.recorder.stop()
    this.release(this.session)
  }
}
