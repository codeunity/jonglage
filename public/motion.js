// Distances are in frame heights, time in milliseconds. Use ball radius
// as the local length scale so a portrait feed can see the same motion.
// 9.81 m/s² for a nominal 7 cm ball radius, in radii/ms².
export const GRAVITY = .00014

export function nearest(list, time, limit) {
  let answer = null
  for (const item of list) {
    const dt = Math.abs(item.time - time)
    if (dt <= limit) { limit = dt; answer = item }
  }
  return answer
}

export function continuous(a,b,aspect) {
  const size = Math.max(a.r,b.r)
  return b.time-a.time <= 210 && Math.min(a.r,b.r) >= .53*size &&
    Math.hypot((b.x-a.x)*aspect,b.y-a.y) < size*aspect*(2.5+.125*(b.time-a.time))
}

// When different cameras see the approach and the departure, keep the
// two measured positions in their own image spaces. The only quantity
// compared between them is time. A fast foot must still confirm the gap.
export function risingEntry(path,aspect) {
  const c = path.at(-2), d = path.at(-1)
  if (!c?.break || d.time-c.time < 45 || d.time-c.time > 310 ||
      c.confidence < .45 || d.confidence < .66 || c.y-d.y < 1.8*c.r*aspect ||
      c.y < .15 || c.y > .75 || Math.abs(c.x-d.x) > .23 ||
      Math.min(c.r,d.r) < .64*Math.max(c.r,d.r)) return null
  return c
}

export function descendingExit(path,aspect,time) {
  const i = path.findLastIndex(p => p.time <= time)
  if (i < 2) return null
  const b = path[i], r = b.r*aspect
  if (time-b.time > 330 || b.y > .75 || b.y < .27 || b.confidence < .62) return null
  // A reliable, uninterrupted descent past the other camera's reentry
  // contradicts the apparent kick. A clipped patch is inconclusive.
  const next = path[i+1]
  if (next && continuous(b,next,aspect) && next.y > b.y+.5*r && next.confidence > .6 &&
      Math.min(b.r,next.r) > .68*Math.max(b.r,next.r)) return null
  let steps = 0
  for (let j=i-1; j>=0 && b.time-path[j].time<500; j--) {
    const p = path[j], q = path[j+1]
    if (!continuous(p,q,aspect) || p.y > q.y+.35*r) break
    if (p.y < q.y-.65*r) steps++
    if (steps >= 2 && b.y-p.y > 4*r) return b
  }
  return null
}

// A ball that passes behind a player can first reappear at the bottom of
// the arc. Require the projected descent to reach the new position and a
// sustained departure. A lone blue patch after a gap is not a kick.
export function returningImpact(path, aspect) {
  const d = path.at(-1)
  if (path.length < 5) return null
  for (let i=path.length-3; i>=2 && d.time-path[i].time <= 230; i--) {
    const b = path[i-1], c = path[i], gap = c.time-b.time
    if (gap <= 210 || gap > 420 || d.time-c.time < 75) continue
    const a = nearest(path.slice(0,i-1),b.time-105,65)
    if (!a || !continuous(a,b,aspect) || !continuous(c,d,aspect)) continue
    const r = (b.r+c.r)*aspect/2
    if (Math.min(b.r,c.r) < .57*Math.max(b.r,c.r) ||
        c.y-b.y < 4*r || c.y-d.y < 3*r || b.y-a.y < .45*r ||
        path[i+1].y >= c.y || d.y >= path[i+1].y) continue
    const dt = b.time-a.time
    const x = b.x + (b.x-a.x)*gap/dt
    const y = b.y + (b.y-a.y)*gap/dt + .5*GRAVITY*r*gap*(dt+gap)
    if (Math.abs(x-c.x)*aspect > 5*r || y < c.y-3*r || y > c.y+14*r) continue
    return { kind:'hit', time:c.time, point:c, bridge:true }
  }
  return null
}

// Estimate the change in vertical velocity at an overhead reversal. An
// unimpeded ball also changes direction, but only at gravity's rate. Using
// the local ball radius as a ruler makes this test work at different depths.
// Allow for perspective, motion blur, air resistance and timing jitter.
export function overheadImpact(path, aspect, people) {
  const last = path.at(-1)
  if (path.length < 4) return null
  for (let i=path.length-2; i>=1 && last.time-path[i].time <= 180; i--) {
    const b = path[i], prior = path[i-1]
    if (b.y >= prior.y || b.y > path[i+1].y) continue
    if (last.time-b.time < 55) continue
    const a = nearest(path.slice(0,i),b.time-105,65)
    if (!a || !continuous(a,b,aspect) || !continuous(b,last,aspect)) continue
    const r = (a.r+2*b.r+last.r)*aspect/4
    const up = (a.y-b.y)/(b.time-a.time), down = (last.y-b.y)/(last.time-b.time)
    const gravity = r*GRAVITY
    const duration = (last.time-a.time)/2
    const excess = (up+down-gravity*duration)/r
    if (excess < .015 || Math.min(up,down) < .011*r || Math.min(a.y-b.y,last.y-b.y) < .84*r) {
      // Expose an ambiguous high arc in the replay without sounding a hit.
      if (b.y < 3.5*r && last.time-b.time >= 120 && up > 0 && down > 0) {
        return {kind:'apex', time:b.time, excess}
      }
      continue
    }
    // Inside the frame, one jump each way between otherwise frozen
    // samples is too little to distinguish a ceiling from a chest pass.
    const approach = path[path.indexOf(a)-1]
    const sustained = (approach && continuous(approach,a,aspect) && approach.y-a.y > .6*r) ||
      (last !== path[i+1] && last.y-path[i+1].y > .6*r)
    const overhead = b.y < 5*r || sustained && people(b.time).some(p =>
      p.scale > r*3 && p.scale < r*13 && Math.abs(p.shoulders.x-b.x*aspect) < 3*p.scale &&
      b.y < p.shoulders.y-p.scale*.9)
    if (overhead) return {kind:'ceiling', time:b.time, excess, launch:a.time}
  }
  return null
}

// Fit horizontal motion and gravity-corrected height against capture
// times, in frame heights. Using all the samples on each side avoids
// mistaking a single jittery frame near the apex for the approach slope.
function fitFlight(points, origin, aspect, r) {
  const n = points.length
  if (n < 3 || points[n-1].time-points[0].time < 90) return null
  const g = GRAVITY*r
  let st = 0, stt = 0, sx = 0, sy = 0, stx = 0, sty = 0
  for (let i=0; i<n; i++) {
    const p = points[i]
    // The first sample out of an occlusion can be partially clipped.
    // Two clear, consistent positions must follow it in the same fit.
    const reacquired = !i && p.time > origin && points[1].confidence >= .8 && points[2].confidence >= .8
    if (!(p.confidence >= (reacquired ? .48 : .65)) || Math.abs(p.r*aspect-r) > .42*r ||
        (i && !continuous(points[i-1],p,aspect))) return null
    const t = p.time-origin, x = p.x*aspect, y = p.y-g*t*t/2
    st += t
    stt += t*t
    sx += x
    sy += y
    stx += t*x
    sty += t*y
  }
  const variance = stt-st*st/n
  const vx = (stx-st*sx/n)/variance, vy = (sty-st*sy/n)/variance
  const x = (sx-vx*st)/n, y = (sy-vy*st)/n
  for (const p of points) {
    const t = p.time-origin
    if (Math.hypot(p.x*aspect-x-vx*t,p.y-y-t*(vy+g*t/2)) > r) return null
  }
  return {x,y,vx,vy}
}

// A pass may disappear while still climbing and reappear already falling.
// The two fits share gravity, so their difference is linear. Project the
// separation onto relative velocity to find the instant of closest approach.
// Require a lateral reversal as well as a lift and a player at the join.
function fittedImpact(path, aspect) {
  const last = path.at(-1)
  for (let i=path.length-3; i>=3 && last.time-path[i].time <= 210; i--) {
    const b = path[i-1], c = path[i], gap = c.time-b.time
    if (gap < 180 || gap > 1000 || last.time-c.time < 90) continue
    const r = (b.r+c.r)*aspect/2, g = GRAVITY*r
    const a = fitFlight(path.slice(0,i).filter(p => b.time-p.time <= 240),b.time,aspect,r)
    const d = a && fitFlight(path.slice(i),b.time,aspect,r)
    if (!d || a.vx*d.vx >= 0 || Math.min(Math.abs(a.vx),Math.abs(d.vx)) < .005*r) continue
    const dx = a.vx-d.vx, dy = a.vy-d.vy
    if (Math.abs(dx) < .024*r || dy < .055*r) continue
    const t = ((d.x-a.x)*dx+(d.y-a.y)*dy)/(dx*dx+dy*dy)
    // Across a longer gap both fits must reach well into the missing
    // interval and agree to within one ball radius.
    const long = gap > 500
    if (Math.min(t,gap-t) < (long ? .3*gap : 50) || a.vy+g*t < .016*r || d.vy+g*t > -.016*r ||
        Math.hypot(a.x-d.x+t*dx,a.y-d.y+t*dy) > (long ? r : 2*r)) continue
    const x = (a.x+d.x+(a.vx+d.vx)*t)/(2*aspect)
    const y = (a.y+d.y+(a.vy+d.vy+g*t)*t)/2
    if (x <= 0 || x >= 1 || y < 2*r || y > .8) continue
    const point = {x,y,r:r/aspect,time:b.time+t}
    return {kind:'hit',time:point.time,point,bridge:true,turn:true,needsPlayer:true}
  }
  return null
}

// Reconstruct one impact behind a leg or furniture. Extend the incoming
// and outgoing flights just far enough to test whether they can meet.
// Reject a long gap, a size jump or two paths that miss each other.
export function hiddenImpact(path, aspect) {
  const d = path.at(-1)
  if (path.length < 4) return null
  for (let i=path.length-2; i>=2 && d.time-path[i].time <= 200; i--) {
    const b = path[i-1], c = path[i], gap = c.time-b.time
    if (gap < 155 || gap > 720 || d.time-c.time < 46) continue
    const a = nearest(path.slice(0,i-1),b.time-105,75) ??
      (gap > 400 && nearest(path.slice(0,i-1),b.time-195,15))
    if (!a || !continuous(a,b,aspect) || !continuous(c,d,aspect)) continue
    const r = (b.r+c.r)*aspect/2
    if (Math.abs(b.r-c.r)*aspect > .55*r) continue
    const before = b.time-a.time, after = d.time-c.time
    const dx = (b.x-a.x)*aspect/before, ex = (d.x-c.x)*aspect/after
    const dy = (b.y-a.y)/before, ey = (d.y-c.y)/after
    const returns = dx*ex < 0 && Math.abs(dx-ex) > .016*r
    const g = r*GRAVITY
    const down = dy + g*before/2, up = -ey + g*after/2
    // A pass can strike a head or chest while barely changing height.
    // Intersect the two horizontal paths and check the independent
    // estimates of contact height. Require a player at the inferred point.
    if (returns && Math.min(Math.abs(dx),Math.abs(ex)) > .013*r) {
      const t = ((c.x-b.x)*aspect - ex*gap)/(dx-ex)
      const travel = gap-t
      const x = b.x + dx*t/aspect
      const y1 = b.y + t*(down+g*t/2), y2 = c.y + travel*(up+g*travel/2)
      const y = (y1+y2)/2
      if (Math.min(t,travel) > 25 && x > 0 && x < 1 && y > 0 && y < 1 &&
          Math.abs(y1-y2) < r*(2+gap*.006)) {
        const point = { x,y,r:r/aspect,time:b.time+t }
        return { kind:'hit', time:point.time, point, bridge:true, turn:true, lateral:true }
      }
    }
    // A quick lift can vanish just after the apex, leaving only a short
    // descent. Accept a shallower approach only if both trajectories fit
    // tightly, a clear launch follows, and a player confirms the point.
    const needsPlayer = dy < .009*r || (gap > 330 && !returns)
    // At low frame rates the approach can end just after the apex and
    // the first visible exit be close to the next apex. Only bridge a
    // longer gap with a tightly intersecting pair and a matching limb.
    const sparse = gap > 330 && (gap > 540 || ey > -.016*r) && needsPlayer
    if (gap > 620 || dy < .004*r || ey > (returns ? .002 : sparse ? -.006 : -.009)*r ||
        dy-ey < (sparse ? .018 : returns || needsPlayer ? .022 : .038)*r) continue
    if (needsPlayer && (down+up+g*gap < .08*r ||
        Math.min(a.confidence,b.confidence,c.confidence,d.confidence) < .6)) continue
    // Solve b.y + down*t + g*t²/2 = c.y + up*(gap-t) + g*(gap-t)²/2.
    const t = (c.y-b.y + gap*(up + g*gap/2))/(down+up+g*gap)
    if (t < -25 || t > gap+25) continue
    const x1 = b.x*aspect+dx*t, x2 = c.x*aspect-ex*(gap-t)
    if (Math.abs(x1-x2) > r*(sparse ? 2 : needsPlayer ? 3 : 3+gap*.013)) continue
    const x = (x1+x2)/(2*aspect), y = b.y+t*(down+g*t/2)
    if (x < 0 || x > 1 || y > 1+r) continue
    if (needsPlayer && (Math.min(t,gap-t) < (sparse ? 75 : 30) || y > (sparse ? .76 : .93) || y-d.y < 3*r)) continue
    const point = { x, y, r:r/aspect, time:b.time+t }
    return { kind:'hit', time:point.time, point, bridge:true, turn:returns, needsPlayer }
  }
  return fittedImpact(path,aspect)
}

// Independent of per-device hit reports. This also covers a missed packet,
// a single blurred frame or a low kick with a very short approach.
export function reversal(path, aspect, confirmKick) {
  if (path.length < 4) return null
  const d = path.at(-1)
  for (let i=path.length-2; i>=2 && d.time-path[i].time <= 265; i--) {
    const b = path[i], r = b.r*aspect
    if (b.y <= path[i+1].y || b.y-d.y < 1.35*r) continue
    // A slow camera can report one frozen image several times. Locate
    // the approach relative to the first copy and the departure relative
    // to the last. Do not treat a roll along the ground as a frozen kick.
    let first = i
    while (first > 1 && b.time-path[first-1].time < 250 &&
        Math.abs(path[first-1].y-b.y) < .16*r &&
        Math.abs(path[first-1].x-b.x) < b.r && continuous(path[first-1],path[first],aspect)) first--
    const arrival = path[first]
    if (arrival.y <= path[first-1].y || !continuous(path[first-1],arrival,aspect)) continue
    const a = nearest(path.slice(0,first),arrival.time-160,103)
    if (!a) continue
    // A phone can lose the ball immediately behind another player. Only
    // trust a single, very short departure on a strong measured descent
    // when an independent pose track also shows a foot/knee moving in.
    if (d.time-b.time < 50 && (d.time-b.time < 25 || b.y-a.y < 3*r || b.y-d.y < 1.45*r ||
        Math.min(a.confidence,b.confidence,d.confidence) < .7 || !confirmKick?.(b))) continue
    if (first < i && (b.y-a.y < 2*r || b.y-d.y < 2*r)) continue
    const short = b.y-a.y < 1.28*r
    if (short && (b.y-a.y < .56*r || b.y-d.y < 2.5*r || d.time-b.time > 205)) continue
    let valid = true
    for (let j=i+1; j<path.length; j++) {
      if (path[j].y > path[j-1].y+.5*r || !continuous(path[j-1],path[j],aspect)) valid = false
    }
    if (!valid) continue
    return { kind:'hit', time:b.time, short, began:arrival.time }
  }
  return null
}

// Compare the same duration of flight before and after the impact. A slow
// camera or a delayed pose must never turn missing samples into zero rise.
export function rebound(path, point, aspect, level) {
  let before = path.filter(s => s.time < point.time && point.time-s.time <= 355)
  const after = path.filter(s => s.time > point.time && s.time-point.time <= 355)
  // The repeated bottom in a slow camera is not a pause in the descent.
  // Compare travel into its first copy with travel out of its last copy.
  let arrival = point
  const slide = level != null && Math.abs(level-point.y)<2.1*point.r*aspect
  for (let i=before.length-1;i>=0;i--) {
    const p = before[i]
    // A slowly sampled bounce can slide sideways along the floor
    // between two exposures at the same height.
    if (point.time-p.time >= 250 || Math.abs(p.x-point.x) >= (slide ? 3 : 1)*point.r ||
        Math.abs(p.y-point.y) >= point.r*aspect*(slide ? .35 : .16) || !continuous(p,arrival,aspect)) break
    arrival = p
  }
  if (point.time-arrival.time >= 90) {
    before = path.filter(s => s.time < arrival.time && arrival.time-s.time <= 355)
      .map(s => ({ ...s, time:s.time+(point.time-arrival.time) }))
  }
  // Never use a jump to another blue object as a high return. In
  // particular it must not cancel a landing observed by a second camera.
  const stop = after.findIndex((p,i) => !continuous(after[i-1] ?? point,p,aspect))
  if (stop >= 0) after.length = stop
  if (before.length < 2 || after.length < 2) return null
  const span = Math.min(point.time-before[0].time,after.at(-1).time-point.time,300)
  function travel(points, direction) {
    // Interpolate the boundary so an uneven frame interval cannot discard
    // the fastest part of the descent on just one side of the impact.
    let start = point, extent = 0
    for (const sample of points) {
      const dt = (sample.time-point.time)*direction
      if (dt > span) {
        const f = (point.time+direction*span-start.time)/(sample.time-start.time)
        extent = Math.max(extent,point.y-start.y-f*(sample.y-start.y))
        break
      }
      extent = Math.max(extent,point.y-sample.y)
      start = sample
    }
    return extent
  }
  const fall = travel(before.slice().reverse(),-1), rise = travel(after,1)
  const prior = before.filter(p => point.time-p.time <= span+26)
  const later = after.filter(p => p.time-point.time <= span+26)
  if (!prior.length || !later.length) return null
  const r = point.r*aspect
  const dx = (point.x-prior[0].x)*aspect, ex = (later.at(-1).x-point.x)*aspect
  const turned = dx*ex < 0 && Math.min(Math.abs(dx),Math.abs(ex)) > r*.85 && Math.abs(dx-ex) > r*2.35
  const near = level !== null && Math.abs(level-point.y) < r*2.1
  const grounded = near && point.y >= level-.84*r
  const low = point.y > .69 || (level === null ? point.y > .59 : point.y > level-2*r)
  // At the far wall the nearest planted shoe can be several metres
  // closer than the ball. Look for an almost vertical fall and a short,
  // sharply shrinking return, allowing some sideways drift on the roll.
  const steep = level != null && point.y > .64 && Math.abs(level-point.y) < 6*r &&
    span >= 240 && fall > 15*r && rise < .55*fall && Math.max(Math.abs(dx),Math.abs(ex)) < 2.5*r &&
    prior.every((p,i) => continuous(p,prior[i+1] ?? point,aspect))
  const verticalDrop = steep || point.y > .62 && span >= 155 && rise < Math.min(4*r,.4*fall) &&
    Math.abs(dx) < 1.5*r && (fall > 9*r && Math.abs(ex) < 1.5*r ||
      span >= 220 && fall > 8*r && rise < 3*r && Math.abs(ex) < 3*r)
  const drained = rise < fall*(near ? .73 : .67) && ((span >= 125 && fall > r*4.8) ||
    (near && span >= 95 && fall > r*3.5 && rise < r*3))
  const weak = !!(low && drained && !turned && (near || fall > 7*r || rise < 3.2*r))
  const saved = span >= 105 && rise > r*3 && (turned || rise > Math.max(4*r,fall*.9))
  // The first impact can vanish behind a chair. A complete, shrinking
  // hop back to the same patch of floor can still reveal that landing.
  let bounceStart
  if (low && !turned && !saved && span >= 180 && fall >= 3*r && rise < fall*.76) {
    const prior = path.filter(s => s.time < point.time && point.time-s.time <= 990)
    const peak = prior.reduce((a,b) => a.y < b.y ? a : b)
    const start = prior.findLast(s => s.time < peak.time-85 && point.time-s.time >= 325 &&
      Math.abs(s.y-point.y) < 1.4*r && Math.abs(s.x-point.x) < 3*point.r)
    if (start && start.y-peak.y > 4*r && peak.y < point.y-1.6*rise &&
        prior.filter(s => s.time >= start.time).every((s,i,a) => !i ||
          (continuous(a[i-1],s,aspect) && Math.abs(s.x-point.x) < 3*point.r))) {
      bounceStart = start.time
    }
  }
  return { fall, rise, weak, grounded, saved, near, turned, level, r, span, bounceStart,verticalDrop }
}
