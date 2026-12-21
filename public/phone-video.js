// Keep the full 480 px ball search. On slower phones converting a 720p
// camera image to canvas pixels alone can exhaust a 30 fps frame budget.
// Prefer a smaller source with the same framing on the existing track.
function smallerSource(track) {
  const {width, height, frameRate} = track.getSettings()
  const edge = Math.max(width,height)
  if (!(edge >= 1024 && Math.min(width,height) > 0)) return
  const aspect = width / height
  const size = n => ({min:Math.round(n*800/edge), ideal:Math.round(n*864/edge), max:n})
  const current = track.getConstraints()
  return {
    ...current,
    width:size(width), height:size(height),
    // Allow rounding to whole pixels without asking for a new crop.
    aspectRatio:{min:aspect*.997, ideal:aspect, max:aspect*1.003},
    frameRate:{ideal:Math.max(30,frameRate || 0)}
  }
}

// One instance per camera stream. A resize also resets pose and motion
// history, so never oscillate between capture sizes when the load changes.
export class PhoneVideo {
  reuseDetector = false
  #tried = false
  #frames = 0
  #slow = 0
  #copies = 0

  observe(track,tracker) {
    if (this.reuseDetector || !track || track.readyState !== 'live') return
    if (tracker.lastFrameMs >= 22) {
      this.#slow++
      if (tracker.readbackMs >= 14) this.#copies++
    }
    if (++this.#frames < 24) return
    const overloaded = this.#slow >= 16
    const resize = this.#copies >= 16 && !this.#tried
    this.#frames = this.#slow = this.#copies = 0
    if (!overloaded) return
    if (resize && track.applyConstraints) {
      // Avoid interrupting a kick with a camera reconfiguration.
      if (tracker.last && !tracker.last.stationary) return
      this.#tried = true
      try {
        const request = smallerSource(track)
        if (request) {
          track.applyConstraints(request).catch(() => { this.reuseDetector = true })
          return
        }
      } catch {
        // Some camera drivers only support the original capture mode.
      }
    }
    // Already small, compute-bound, or still slow after the single resize.
    // Reuse the ball image instead of reading the camera again for poses.
    this.reuseDetector = true
  }
}
