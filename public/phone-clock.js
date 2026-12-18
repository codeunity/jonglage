// Map performance.now() capture times to the laptop's Unix milliseconds.
// Each reply bounds the offset even if Wi-Fi queues just one direction:
//     laptop send − phone receive <= offset <= laptop receive − phone send.
// Intersect recent bounds so a slow probe cannot displace faster evidence
// from an earlier burst. A small allowance covers clock drift and rounding.
function bounds(samples, now, prior) {
  let low = -Infinity, high = Infinity
  for (const sample of samples) {
    const slack = 0.75 + (now - sample.at) * 0.00015
    low = Math.max(low, sample.low - slack)
    high = Math.min(high, sample.high + slack)
  }
  if (low > high) return
  // After the last clean probe expires, one-sided Wi-Fi congestion can
  // shift the midpoint by more than a frame. Keep the known offset while
  // it is still compatible with a broad interval. Narrow probes refine it.
  if (prior != null && high - low > 24 && prior >= low && prior <= high) return prior
  return (low + high) / 2
}

export class PhoneClock {
  #samples = []
  #outlier
  #lastProbe = -Infinity
  #target
  #offset
  #lastCapture
  #frames = new Map()

  // Older relays sent only their receive time. A new socket starts with a
  // new PhoneClock. Return true only if tracking needs a new epoch.
  reply({sentAt, receivedAt, repliedAt = receivedAt}, now) {
    const rtt = (now - sentAt) - (repliedAt - receivedAt)
    if (![sentAt, receivedAt, repliedAt, now].every(Number.isFinite) ||
        sentAt <= this.#lastProbe || sentAt > now || now - sentAt > 1000 ||
        repliedAt < receivedAt || rtt < -1 || rtt > 300) return false
    this.#lastProbe = sentAt
    const sample = {low:repliedAt - now, high:receivedAt - sentAt, at:now}
    let recent = this.#samples.filter(s => now - s.at < 14_000)
    recent.push(sample)
    let target = bounds(recent,now,this.#target)
    // A laptop clock step or sleep can invalidate the whole window. Require
    // a second agreeing reply before throwing away a good anchor.
    if (target == null) {
      const prior = this.#outlier
      this.#outlier = sample
      if (!prior || now - prior.at > 5000) return false
      recent = [prior,sample]
      target = bounds(recent,now)
      if (target == null) return false
    }
    this.#outlier = null
    this.#samples = recent.slice(-16)
    // A single busy startup callback can otherwise put the camera many
    // frames behind its peers. Follow-up probes are only 140 ms apart.
    if (this.#target == null && rtt > 24 && recent.length < 3) return false
    const discontinuity = this.#offset != null && Math.abs(target - this.#offset) > 40
    this.#target = target
    if (discontinuity) this.clearFrames()
    return discontinuity
  }

  clearFrames() {
    this.#frames.clear()
    this.#lastCapture = this.#offset = undefined
  }

  // Once assigned, keep the exact timestamp for a delayed pose or for a
  // kick reported several frames after the bottom of the trajectory.
  capture(time) {
    if (this.#target == null || !Number.isFinite(time) || time <= this.#lastCapture) return
    if (this.#lastCapture == null) {
      this.#offset = this.#target
    } else {
      // Limit changes to 2% of a frame interval. A clock correction must
      // never reverse frame order or produce a spike in the ball velocity.
      const step = (time - this.#lastCapture) * 0.02
      this.#offset += Math.max(-step, Math.min(step, this.#target - this.#offset))
    }
    this.#lastCapture = time
    const stamp = time + this.#offset
    this.#frames.set(time,stamp)
    for (const t of this.#frames.keys()) {
      if (time - t < 1000 && this.#frames.size <= 120) break
      this.#frames.delete(t)
    }
    return stamp
  }

  lookup(time) {
    return this.#frames.get(time)
  }
}
