// Work in pixels at a bounded resolution. Only the public result uses fractions.
const FRAME_EDGE = 480
const MAX_GAP_MS = 205
const MAX_PATCHES = 8
// Compile once per page. Every camera gets private scratch buffers. The JS
// detector remains available during loading and on browsers blocking Wasm.
let compiled
async function loadDetector() {
  const file = await fetch(new URL('./tracker.wasm',import.meta.url))
  if (!file.ok) throw new Error('Tracker unavailable')
  return WebAssembly.compile(await file.arrayBuffer())
}
const rim = Array.from({length: 20}, (_, i) => {
  const angle = 2 * Math.PI * i / 20
  return [Math.cos(angle), Math.sin(angle)]
})

function hue(red, green, blue, high, range) {
  if (high === red) return (60 * (green - blue) / range + 360) % 360
  if (high === green) return 120 + 60 * (blue - red) / range
  return 240 + 60 * (red - green) / range
}

function hueDistance(a, b) {
  const difference = Math.abs(a - b)
  return Math.min(difference, 360 - difference)
}

export class Tracker {
  constructor(initialHue = 191) {
    this.canvas = document.createElement('canvas')
    this.context = this.canvas.getContext('2d', { willReadFrequently: true })
    // The office ball reads as saturated cyan-blue under both daylight and LEDs.
    this.color = { hue: initialHue, tolerance: 16, saturation: .54, core: .72 }
    this.ready = (compiled ??= loadDetector())
      .then(module => { this.wasm = new WebAssembly.Instance(module).exports })
      .catch(() => { this.wasm = null })
    this.reset()
  }

  get engine() { return this.wasm ? 'Rust/Wasm' : 'JavaScript' }

  reset(keepTarget = false) {
    // Keep the lock across rounds, clear all motion history.
    if (!keepTarget) {
      this.last = null
      this.patches = []
      this.patch = null
      this.initialHue ??= this.color?.hue
      if (this.color) this.color.hue = this.initialHue
    }
    this.vx = 0
    this.vy = 0
    this.falling = false
    this.hitTime = null
    this.highest = this.last?.y
    this.lowest = this.last?.y
    this.fallFrames = 0
    this.riseFrames = 0
    this.lastHit = -Infinity
  }

  // A tiny blue light can outscore the moving ball for minutes. Learn
  // repeated small, fixed silhouettes independently of pixel-level noise.
  // Exclude the component, not a crop, so a larger ball can pass over it.
  learn(ball,pixels) {
    const {x,y,r,time} = ball
    const edge = Math.max(this.canvas.width,this.canvas.height)
    const n = (Math.floor(y)*this.canvas.width+Math.floor(x))*4
    const red=pixels[n],green=pixels[n+1],blue=pixels[n+2]
    const angle=blue>green && green>red ? hue(red,green,blue,blue,blue-red) : 0
    if (r <= edge*.017) {
      const prev = this.patch
      if (!prev || time-prev.time>240 || Math.hypot(x-prev.x,y-prev.y)>5) {
        this.patch = {x,y,time,start:time,n:1,min:r,max:r,blue:0}
      } else {
        prev.time = time
        prev.max=Math.max(prev.max,r)
        prev.min=Math.min(prev.min,r)
        // Emissive blue and small, desaturated reflections can both
        // shimmer. A parked cyan ball is usually darker or more saturated.
        if (angle>Math.max(211,this.initialHue+10) && (blue>110 || red>blue*.15)) prev.blue++
        // A resting ball retains its silhouette. A tiny screen highlight
        // flickers and changes size without leaving the same few pixels.
        if (++prev.n>=7 && time-prev.start>=520 && prev.max-prev.min>=.75 && prev.blue>=prev.n*.45) {
          this.patches.push({x:prev.x,y:prev.y,until:time+60000})
          if (this.patches.length>MAX_PATCHES) this.patches.shift()
          this.patch = null
          this.last = null
          return false
        }
      }
    } else this.patch = null

    // White balance can shift a phone's cyan ball towards blue. Adapt
    // slowly and only on a moving, already locked, saturated target.
    const prev = this.last
    if (prev && this.initialHue>=200 && this.initialHue<=205 &&
        ball.confidence>.64 && r>edge*.011 && Math.hypot(x-prev.x,y-prev.y)>.45*r) {
      if (blue>48 && angle && red<.26*blue) {
        const target=Math.min(this.initialHue+7,Math.max(this.initialHue,angle-6))
        this.color.hue += (target-this.color.hue)*.13
      }
    }
    return true
  }

  frame(video) {
    if (!video || video.readyState < 2) return null
    const width = video.videoWidth ?? video.width
    const height = video.videoHeight ?? video.height
    if (!width || !height) return null
    const scale = Math.min(1, FRAME_EDGE / Math.max(width, height))
    const w = Math.max(1,Math.round(width * scale))
    const h = Math.max(1,Math.round(height * scale))
    if (w !== this.canvas.width || h !== this.canvas.height || !this.persistence) {
      this.canvas.width = w
      this.canvas.height = h
      this.persistence = this.rgba = this.mask = null
      this.reset()
    }
    if (this.wasm && !this.rgba) {
      try {
        const { resize, memory, persistence, result } = this.wasm
        // resize may grow linear memory. Take views only after it returns.
        const address = resize(w,h)
        const ages = new Uint8Array(memory.buffer,persistence(),(w+2)*(h+2))
        if (this.persistence) ages.set(this.persistence)
        this.rgba = new Uint8Array(memory.buffer,address,w*h*4)
        this.result = new Float64Array(memory.buffer,result(),6)
        this.exclusions = new Float64Array(memory.buffer,this.wasm.exclusions(),MAX_PATCHES*2)
        this.persistence = ages
        this.mask = this.strong = this.queue = null
      } catch {
        this.wasm = this.rgba = this.result = null
      }
    }
    this.context.drawImage(video, 0, 0, w, h)
    return this.context.getImageData(0, 0, w, h).data
  }

  segment(pixels) {
    const { width, height } = this.canvas
    const color = this.color
    const cyan = color.hue-color.tolerance > 140 && color.hue+color.tolerance < 240
    let pixel = 0
    for (let y = 1; y <= height; y++) {
      let index = y * (width + 2) + 1
      for (let x = 0; x < width; x++, pixel += 4, index++) {
        const red = pixels[pixel], green = pixels[pixel + 1], blue = pixels[pixel + 2]
        const high = Math.max(red, green, blue)
        const range = high - Math.min(red, green, blue)
        if (high < 17 || range < high * .48) continue
        const angle = hue(red, green, blue, high, range)
        // Backlighting turns part of the ball dark teal. Let those pixels
        // complete a silhouette, but don't let a shadow acquire a lock.
        const dim = cyan && high < 110
        const teal = dim && angle <= color.hue-4 && angle >= color.hue-color.tolerance-20
        const normal = hueDistance(angle,color.hue) <= color.tolerance
        if (!teal && (!normal || high < 34 || range < high*color.saturation)) continue
        const core = dim && (this.last || teal) ? .67 : color.core
        this.mask[index] = normal && high >= 34 && range >= high*core ? 2 : 1
      }
    }
  }

  // A small fold can pass every test inside the mask. Check pixels just
  // outside it too, including less saturated blues excluded by segmentation.
  outlineQuality(pixels, x, y, w, h, distinct) {
    const { width, height } = this.canvas
    let blue = 0, similar = 0, visible = 0
    const center = (Math.floor(y)*width+Math.floor(x))*4
    const brightness = pixels[center+2]
    const saturation = 1-pixels[center]/(brightness || 1)
    for (const [dx, dy] of rim) {
      const col = Math.floor(x + dx * (w * .68 + 1))
      const row = Math.floor(y + dy * (h * .68 + 1))
      if (col < 0 || row < 0 || col >= width || row >= height) continue
      visible++
      const offset = (row * width + col) * 4
      const red = pixels[offset], green = pixels[offset + 1], b = pixels[offset + 2]
      if (b > 32 && b > red * 1.28 && b >= green * .94 && green > red) {
        blue++
        if (b > brightness*.68 && 1-red/b > saturation-.22) similar++
      }
    }
    if (blue < visible * .45) return 1
    // At acquisition prefer an isolated ball over an equally round feature
    // surrounded by blue fabric. Tracking can still continue across fabric.
    return distinct && brightness > 110 && saturation > this.color.core && similar < visible*.32 ? .82 : 0
  }

  locate(now, pixels, mask = this.mask) {
    const { width, height } = this.canvas
    const { queue, neighbors, last } = this
    const stride = width + 2
    const dt = last ? now - last.time : 0
    let best = null
    for (let seed = stride; seed < mask.length - stride; seed++) {
      if (!mask[seed]) continue
      let left = width, right = 0, top = height, bottom = 0
      let size = 1, stationary = 0, core = Number(mask[seed] === 2)
      queue[0] = seed
      mask[seed] = 0
      for (let cursor = 0; cursor < size; cursor++) {
        const index = queue[cursor]
        if (this.persistence[index] >= 15) stationary++
        const x = index % stride - 1
        const y = Math.floor(index / stride) - 1
        left = Math.min(left, x)
        right = Math.max(right, x)
        top = Math.min(top, y)
        bottom = Math.max(bottom, y)
        for (const delta of neighbors) {
          const next = index + delta
          if (mask[next]) {
            if (mask[next] === 2) core++
            mask[next] = 0
            queue[size++] = next
          }
        }
      }
      if (size < 14 || (size < 25 && core < .45*size)) continue
      const w = right - left + 1, h = bottom - top + 1
      const aspect = Math.min(w, h) / Math.max(w, h)
      const fill = size / (w * h)
      const moving = last && !last.stationary
      if (mask === this.strong && (aspect < .72 || fill < .56 || size < 25)) continue
      if (aspect < (moving ? .4 : core > size*.45 ? .53 : .64) || fill < (last ? .42 : .55) ||
          (fill > .96 && size > 32) || Math.max(w, h) > Math.min(width, height) * .32) continue
      const x = (left + right + 1) / 2, y = (top + bottom + 1) / 2
      const r = (w + h) / 4
      if (r<=.019*Math.max(width,height) && this.patches.some(p=>(x-p.x)**2+(y-p.y)**2<49)) continue
      // A tiny saturated fold on dark socks can resemble the core of a ball.
      if (!last && mask === this.strong && pixels[(Math.floor(y)*width+Math.floor(x))*4+2] < 70) continue
      const nearLast = last && Math.hypot(x - last.x, y - last.y) < last.r * 1.5
      if (core / size < (moving || nearLast ? .08 : .27)) continue
      // In an auxiliary camera a distant ball may span only six pixels.
      if (!last && (r < 2.75 || r > .06 * Math.max(width, height))) continue
      // A bright, saturated disk can still stand out against denim. Require
      // a stronger shape and color contrast to acquire it from scratch.
      const distinct = core > size*(moving ? .51 : .67) && aspect > (moving ? .67 : .8) && fill > .55
      let outline = this.outlineQuality(pixels, x, y, w, h, distinct)
      // Motion blur leaves a pale blue halo beyond the segmented core.
      // Look past it before discarding a fast ball crossing a bright wall.
      if (!outline && core > size*(moving ? .19 : .38) && fill > .48) {
        outline = .76*this.outlineQuality(pixels,x,y,w*1.72,h*1.72,false)
      }
      if (!outline) continue
      const shape = aspect * (1 - Math.abs(fill - Math.PI / 4))
      let confidence = shape * (0.75 + 0.25 * Math.min(1, size / 65)) * (.8 + .2 * core / size)
      if (last) {
        const dx = x - last.x
        const dy = y - last.y
        // A kick or bounce abruptly reverses vertical velocity. Keep the
        // candidate near the previous position even if prediction overshoots.
        const error = Math.hypot(Math.min(Math.abs(dx-this.vx*dt),Math.abs(dx)*1.12),
          Math.min(Math.abs(dy - this.vy * dt), Math.abs(dy) * 1.12))
        const reach = 2 * last.r + Math.max(width, height) * Math.min(.265, .015 + .0024 * dt)
        const sizeRatio = Math.min(last.r, r) / Math.max(last.r, r)
        if (error > reach || sizeRatio < (moving ? .52 : .61)) continue
        confidence = 0.48 * confidence + 0.32 * (1 - error / reach) + 0.2 * sizeRatio
      }
      const isStationary = stationary > core * .85 && core > size*.22
      // When the original ball is still in place it wins over a rounder,
      // moving patch nearby. Never infer a trajectory between distant blobs.
      const locked = last?.stationary && nearLast
      const priority = confidence * outline + (locked ? 1 : 0)
      if (confidence >= (core > size*.5 && outline === 1 ? .43 : .49) && (!best || priority > best.priority)) {
        best = { x, y, r, confidence, time: now, stationary: isStationary, priority }
      }
    }
    return best
  }

  observe(ball) {
    const last = this.last
    this.last = ball
    if (!last || ball.stationary) {
      this.vx = 0
      this.vy = 0
      this.falling = false
      this.highest = ball.y
      this.lowest = ball.y
      this.fallFrames = 0
      this.riseFrames = 0
      return false
    }
    const dt = Math.max(1, ball.time - last.time)
    this.vx = 0.55 * this.vx + 0.45 * (ball.x - last.x) / dt
    this.vy = 0.55 * this.vy + 0.45 * (ball.y - last.y) / dt
    // Image Y increases downwards. Arm on a descent, never on the opening toss.
    const travel = Math.max(6, ball.r * 1.05)
    if (!this.falling) {
      this.highest = Math.min(this.highest, ball.y)
      if (ball.y > last.y) this.fallFrames++
      if (ball.y <= this.highest) this.fallFrames = 0
      if (this.fallFrames >= 2 && ball.y - this.highest >= travel) {
        this.falling = true
        this.lowest = ball.y
        this.bottomTime = ball.time
        this.riseFrames = 0
      }
      return false
    }
    if (ball.y >= this.lowest) {
      this.lowest = ball.y
      this.bottomTime = ball.time
      this.riseFrames = 0
    } else if (ball.y < last.y) {
      this.riseFrames++
    }
    if (this.riseFrames < 2 || this.lowest - ball.y < travel) return false
    this.falling = false
    this.highest = ball.y
    this.fallFrames = 0
    if (ball.time - this.lastHit < 185) return false
    this.lastHit = ball.time
    this.hitTime = this.bottomTime
    return true
  }

  detect(pixels, nowMs) {
    if (this.wasm) {
      const { last, color } = this
      const dt = last ? nowMs - last.time : 0
      try {
        this.rgba.set(pixels)
        for (let i=0;i<this.patches.length;i++) {
          this.exclusions[i*2]=this.patches[i].x
          this.exclusions[i*2+1]=this.patches[i].y
        }
        if (!this.wasm.detect(color.hue,color.tolerance,color.saturation,color.core,
          last?.x ?? 0,last?.y ?? 0,last?.r ?? 0,!!last?.stationary,this.vx*dt,this.vy*dt,dt,
          this.patches.length)) return null
        const [x,y,r,confidence,stationary,priority] = this.result
        return { x,y,r,confidence,time:nowMs,stationary:!!stationary,priority }
      } catch {
        // A runtime error must not take down the camera or its preview.
        this.wasm = this.rgba = this.result = this.persistence = null
      }
    }
    if (!this.mask) {
      const { width:w, height:h } = this.canvas
      this.mask = new Uint8Array((w+2)*(h+2))
      this.strong = new Uint8Array(this.mask.length)
      this.persistence = new Uint8Array(this.mask.length)
      this.queue = new Int32Array(w*h)
      this.neighbors = [-1, 1, -(w + 2), w + 2]
    }
    this.segment(pixels)
    let strongCount = 0
    for (let i = 0; i < this.mask.length; i++) {
      const strong = this.mask[i] === 2
      this.strong[i] = strong ? 2 : 0
      if (strong) strongCount++
      this.persistence[i] = strong ? Math.min(15, this.persistence[i] + 1) : 0
    }
    // When the rim merges with a broad patch of blue, the more saturated
    // center can still be isolated. Skip this pass on clear frames.
    return this.locate(nowMs,pixels) || (strongCount >= 25 && this.locate(nowMs,pixels,this.strong))
  }

  update(video, nowMs = performance.now()) {
    const start = performance.now()
    const pixels = this.frame(video)
    if (!pixels) return null
    if (this.last && nowMs < this.last.time) this.reset()
    if (this.last && nowMs - this.last.time > MAX_GAP_MS) {
      this.last = null
      this.reset(true)
    }
    while (this.patches[0]?.until<nowMs) this.patches.shift()
    const computing = performance.now()
    const ball = this.detect(pixels,nowMs)
    const end = performance.now()
    // Smoothed wall time includes missed detections as well as tracked frames.
    const alpha = this.frameMs == null ? 1 : .08
    this.frameMs = (this.frameMs ?? 0)*(1-alpha) + (end-start)*alpha
    this.computeMs = (this.computeMs ?? 0)*(1-alpha) + (end-computing)*alpha
    if (!ball || !this.learn(ball,pixels)) return null
    const { width, height } = this.canvas
    const hit = this.observe(ball)
    return {
      x: ball.x / width,
      y: ball.y / height,
      r: ball.r / width,
      confidence: ball.confidence,
      hit, hitTime: hit ? this.hitTime : null,
    }
  }
}

// A launch must rise and start falling on one continuous track. Reject a
// switch between two blue objects, even if they happen to line up vertically.
export function tossTime(samples, earliest, aspect = 1) {
  const end = samples.at(-1)
  if (!end || end.time < earliest) return null
  let first = samples.length - 1
  while (first > 0) {
    const a = samples[first - 1], b = samples[first]
    const dt = b.time - a.time
    if (a.time < earliest || end.time-a.time > 900 || dt > 215) break
    if (Math.min(a.r,b.r) < .57 * Math.max(a.r,b.r)) break
    const radius = Math.max(a.r,b.r)*aspect
    if (Math.hypot((b.x-a.x)*aspect,b.y-a.y) > radius*(2.5+.121*dt)) break
    first--
  }
  if (samples.length-first < 4) return null
  let peak = first
  for (let i=first+1; i<samples.length; i++) {
    if (samples[i].y < samples[peak].y) peak = i
  }
  const top = samples[peak], r = top.r*aspect
  if (end.y-top.y < 1.24*r || end.time-top.time > 410) return null

  let start = peak, rising = 0, falling = 0
  for (let i=peak-1; i>=first; i--) {
    if (samples[i].y < samples[start].y-.8*r) break
    if (samples[i].y > samples[i+1].y+.19*r) rising++
    if (samples[i].y > samples[start].y) start = i
  }
  for (let i=peak+1; i<samples.length; i++) {
    if (samples[i].y > samples[i-1].y+.19*r) falling++
  }
  // Measure the launch in ball radii. A distant player's entire toss may
  // be shorter in pixels than one step at the front of the room.
  const rise = samples[start].y-top.y
  if (rising < 2 || falling < 1 || rise < 3.8*r) return null
  if (falling < 2 && end.y-top.y < 1.85*r && end.time-top.time < 110) return null
  if (top.time-samples[start].time < 55 || end.time-samples[start].time < 120) return null
  return samples[start].time
}
