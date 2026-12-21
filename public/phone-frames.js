// A processor can deliver a camera frame before the video compositor.
// Its timestamp is in microseconds on a media clock with an unknown origin.
// Never anchor that clock to arrival time, which would erase camera delay.
const validTime = (time,now) => Number.isFinite(time) && time > 0 && time <= now
const sameTime = (a,b) => Math.abs(a-b) <= 1

// Shed only auxiliary work. At 30 fps a detector using over half the
// frame budget leaves little time for canvas copies, JPEG and UI work.
export class PhoneWorkload {
  #limitedUntil = -Infinity
  #lastCheck = -Infinity

  observe(now,frameMs,pose) {
    if (frameMs >= 18 || pose.ms >= 210 || pose.lateResults || pose.reducedLoad || pose.limited) {
      this.#limitedUntil = now + 3000
    }
  }

  preview(now,recording,congested) {
    const limited = now < this.#limitedUntil
    // Keep recording detail unless the actual preview connection is busy.
    const lite = congested || (limited && !recording)
    return {lite, fps:lite ? 5 : recording && !limited ? 14 : 8}
  }

  previewDue(now,next,startedPose) {
    // Let a pose read have this frame when a phone is struggling. Keep
    // the original cadence and bound the deferral even at low camera FPS.
    return now >= next && (!startedPose || now >= this.#limitedUntil || now-next >= 50)
  }

  checkDue(now,startedRead) {
    // Separate the two extra reads. Keep enough samples for a three-frame
    // obstruction warning within ViewCheck's 3.2-second history.
    const interval = now < this.#limitedUntil ? 1200 : 520
    const elapsed = now - this.#lastCheck
    if (elapsed < interval || (startedRead && elapsed < interval + 150)) return false
    this.#lastCheck = now
    return true
  }
}

// Some browsers expose captureTime only on requestVideoFrameCallback.
// During startup, match a few tiny pixel samples from both views of the same
// track. Keep just the samples, never a queue of live camera buffers.
class CaptureClock {
  recent = []
  matches = []
  samples = 0
  misses = 0

  sample(frame) {
    if (!this.ctx) {
      const canvas = document.createElement('canvas')
      canvas.width = 16
      canvas.height = 9
      this.ctx = canvas.getContext('2d',{willReadFrequently:true})
      this.ctx.imageSmoothingEnabled = false
    }
    this.ctx.drawImage(frame,0,0,16,9)
    return this.ctx.getImageData(0,0,16,9).data
  }

  read(frame) {
    const time = frame.timestamp / 1000
    // Bound startup work even when the display stops issuing callbacks.
    if (this.offset == null && ++this.samples > 24) return NaN
    const pixels = this.offset == null ? this.sample(frame) : null
    this.recent.push({time,pixels})
    if (this.recent.length > 8) this.recent.shift()
    if (this.offset != null) return time + this.offset
  }

  check(video,{mediaTime,captureTime}) {
    if (this.offset != null) {
      // Check the mapping against real capture times even after startup.
      if (this.recent.some(f => sameTime(f.time + this.offset,captureTime))) this.misses = 0
      else this.misses++
      return this.misses < 3
    }
    if (++this.misses > 16) return false
    const shown = new VideoFrame(video)
    try {
      // The element may already be displaying the next camera frame.
      if (!sameTime(shown.timestamp / 1000,mediaTime * 1000)) return true
      const pixels = this.sample(shown)
      const same = f => pixels.every((value,i) => value === f.pixels[i])
      const candidates = this.recent.filter(same)
      if (candidates.length !== 1 || this.matches.some(same)) return true
      const offset = captureTime - candidates[0].time
      if (this.matches.some(m => !sameTime(m.offset,offset))) return false
      this.matches.push({offset,pixels})
      if (this.matches.length === 3) {
        this.offset = this.matches[0].offset
        this.misses = 0
        this.ctx = null
        this.matches = []
      }
      return true
    } finally {
      shown.close()
    }
  }
}

// Whichever path sees a capture first runs the synchronous pixel reads.
// The display callback also covers missed reads, unsupported devices and
// stalled processors. A capture must never advance the tracker twice.
export function cameraFrames(video,track,process) {
  let stopped = false, callback, reader, clock
  let lastVideoTime = -1, lastCapture = -Infinity, lastDirectAt
  function deliver(input,now,time,captureTimeAvailable) {
    if (time <= lastCapture + 1 || now-time > 500) return
    process(input,now,{time,captureTimeAvailable})
    lastCapture = time
    if (input !== video) lastDirectAt = now
  }

  function closeReader() {
    reader?.cancel().catch(() => {})
    reader = clock = null
  }

  async function readTrack() {
    try {
      const processor = new MediaStreamTrackProcessor({track,maxBufferSize:1})
      reader = processor.readable.getReader()
      while (reader) {
        const {value:frame,done} = await reader.read()
        if (done) break
        try {
          if (!reader || stopped) break
          if (frame.displayWidth !== video.videoWidth || frame.displayHeight !== video.videoHeight) continue
          const now = performance.now()
          let time = frame.metadata?.().captureTime
          if (time == null) {
            clock ??= new CaptureClock()
            time = clock.read(frame)
            if (time == null) continue
          }
          if (!validTime(time,now)) break
          deliver(frame,now,time,true)
        } finally {
          frame.close()
        }
      }
    } catch {
      // A processor or drawing a VideoFrame can be unsupported at runtime.
    } finally {
      closeReader()
    }
  }

  function schedule() {
    callback = video.requestVideoFrameCallback
      ? video.requestVideoFrameCallback(display)
      : requestAnimationFrame(display)
  }

  function display(callbackTime,metadata) {
    if (stopped) return
    schedule()
    if (video.readyState < 2 || (!metadata && lastVideoTime === video.currentTime)) return
    lastVideoTime = video.currentTime
    const now = performance.now()
    const measured = validTime(metadata?.captureTime,now)
    if (!measured && reader && lastDirectAt != null) {
      // Don't restamp an already processed image with the callback time.
      const recent = now-lastDirectAt < 150
      if (clock || !recent) closeReader()
      if (recent) return
    }
    if (clock) {
      try {
        if (!measured || !clock.check(video,metadata)) closeReader()
      } catch {
        closeReader()
      }
    }
    deliver(video,now,measured ? metadata.captureTime : Math.min(callbackTime,now),measured)
  }

  schedule()
  if (typeof MediaStreamTrackProcessor === 'function' && video.requestVideoFrameCallback) readTrack()
  return () => {
    stopped = true
    closeReader()
    if (video.cancelVideoFrameCallback) video.cancelVideoFrameCallback(callback)
    else cancelAnimationFrame(callback)
  }
}
