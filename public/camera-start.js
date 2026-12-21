function release(stream) {
  for (const track of stream.getTracks()) track.stop()
}

function failure(status,title,message) {
  return Object.assign(new Error(message),{status,title})
}

function cameraError(error,playing) {
  if (playing) {
    return failure('playback','Preview could not start',error?.name === 'NotAllowedError'
      ? 'Video playback was blocked. Keep this page open and tap Start camera again.'
      : 'The camera preview could not start. Close other camera apps and try again.')
  }
  switch (error?.name) {
    case 'NotAllowedError':
    case 'SecurityError':
      return failure('permission','Camera permission blocked',
        'Allow camera access in the site controls beside the address and in Android Settings → Apps → Chrome → Permissions.')
    case 'NotFoundError':
    case 'OverconstrainedError':
      return failure('unavailable','No camera found','No camera was found. Check that the camera is enabled on this phone.')
    case 'NotReadableError':
    case 'AbortError':
      return failure('busy','Camera unavailable','The camera is busy. Close other camera apps and try again.')
    default:
      return failure('start_failed','Could not open camera','Open this page in Chrome or Safari and try again.')
  }
}

function timeout(permission) {
  if (permission === 'granted') return failure('access_timeout','Camera allowed, but no response',
    'Check Android’s Camera access switch and the browser’s camera permission. Reload to try the default camera settings.')
  if (permission === 'prompt') return failure('permission','Waiting for permission timed out',
    'No permission prompt? Open this link in Chrome, tap the site controls beside the address and allow Camera.')
  return failure('access_timeout','Camera access timed out',
    'Check the permission prompt. Open this link in your browser and check its camera permission.')
}

// getUserMedia has no abort signal. Settle the UI immediately on cancellation
// and stop any camera granted later, even after another attempt has started.
export class CameraStart {
  #cancel

  constructor(video,devices = navigator.mediaDevices,permissions = globalThis.navigator?.permissions) {
    this.video = video
    this.devices = devices
    this.permissions = permissions
  }

  cancel() { this.#cancel?.() }

  open(progress = () => {},simple = false) { return this.#start(null,progress,simple) }

  // The caller still owns an existing stream during a visibility change.
  resume(stream) { return this.#start(stream) }

  #start(existing,progress,simple) {
    this.cancel()
    const {video,devices,permissions} = this
    return new Promise((resolve,reject) => {
      let stream = existing, timer, hint, permission, explain
      const clearAccess = () => {
        clearTimeout(timer)
        clearTimeout(hint)
        permission?.removeEventListener?.('change',explain)
      }
      const finish = (result,error) => {
        if (this.#cancel !== cancel) return
        this.#cancel = null
        clearAccess()
        video.removeEventListener?.('playing',playing)
        if (!result && stream && !existing) {
          release(stream)
          if (video.srcObject === stream) video.srcObject = null
        }
        if (error) reject(error)
        else resolve(result)
      }
      const cancel = this.#cancel = () => finish(null)
      const fail = error => finish(null,error)
      const ended = () => fail(failure('ended','Camera interrupted','Tap Start camera again.'))
      const playing = () => {
        if (video.srcObject === stream && video.readyState >= 2 && !video.paused) finish(stream)
      }
      const start = async () => {
        if (!existing) {
          if (!devices?.getUserMedia) return fail(failure('unavailable','Camera access unavailable',
            'Open the secure camera link in Chrome or Safari.'))
          // Ask during the tap. Permission queries are advisory and must
          // never delay opening or start a second request behind a prompt.
          const options = {facingMode:{ideal:'environment'}}
          if (!simple) Object.assign(options,{width:{ideal:1280},height:{ideal:720}})
          const request = devices.getUserMedia({audio:false,video:options})
          const waiting = () => this.#cancel === cancel && !stream
          explain = () => {
            if (!waiting()) return
            if (permission?.state === 'denied') return fail(cameraError({name:'NotAllowedError'}))
            progress(permission?.state ?? 'waiting')
          }
          try {
            permissions?.query({name:'camera'}).then(result => {
              if (!waiting()) return
              permission = result
              permission.addEventListener?.('change',explain)
              explain()
            }).catch(() => {})
          } catch { /* Camera permission queries aren't supported everywhere. */ }
          hint = setTimeout(explain,3000)
          timer = setTimeout(() => fail(Object.assign(timeout(permission?.state),{timedOut:true})),20000)
          stream = await request
          if (this.#cancel !== cancel) return release(stream)
          clearAccess()
          progress('preview')
        }
        const track = stream.getVideoTracks()[0]
        if (!track || track.readyState === 'ended') return ended()
        video.muted = video.playsInline = video.autoplay = true
        if (video.srcObject !== stream) video.srcObject = stream
        video.addEventListener?.('playing',playing)
        timer = setTimeout(() => fail(failure('preview_timeout','Camera preview timed out',
          'Camera preview timed out. Keep this page open and try again.')),6000)
        await video.play()
        if (track.readyState === 'ended') return ended()
        finish(stream)
      }
      start().catch(error => fail(cameraError(error,!!stream)))
    })
  }
}
