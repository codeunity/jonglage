// Distances here are in frame heights. One unit on the x axis has to
// represent the same number of pixels as one unit on the y axis.
const dist = (a, b) => Math.hypot(a.x - b.x, a.y - b.y)
const mid = (a, b) => a && b ? { x:(a.x + b.x)/2, y:(a.y + b.y)/2 } : a || b
function lineDistance(p, a, b) {
  if (!a || !b) return a || b ? dist(p, a || b) : Infinity
  const dx = b.x - a.x, dy = b.y - a.y
  const t = Math.max(0, Math.min(1, ((p.x-a.x)*dx + (p.y-a.y)*dy) / (dx*dx + dy*dy || 1)))
  return Math.hypot(p.x - a.x - t*dx, p.y - a.y - t*dy)
}

export function bodies(players, aspect, poseTime) {
  // Keep the original frame's IDs even when the referee fills in missing
  // players from adjacent poses. Two tracks seen together are distinct.
  const visibleIds = players.map(p => p.id)
  return players.flatMap(({ id, landmarks, shirt, appearance }) => {
    // z, when available, is in metres relative to the person's hips. Keep
    // it for joint comparisons only. It is not distance from the camera.
    const points = landmarks.map(p => p && p.visibility >= .48 ?
      { x:p.x*aspect, y:p.y, ...(Number.isFinite(p.z) ? {z:p.z} : {}) } : null)
    const shoulders = mid(points[11], points[12])
    const hips = mid(points[23], points[24])
    if (!shoulders || !hips) return []
    const scale = dist(shoulders, hips)
    // A close pair of crossing legs occasionally produces an extra
    // upside-down skeleton, with a knee classified as someone's face.
    if (scale < .035 || shoulders.y-hips.y > .55*scale) return []
    // When the model fits a sideways torso across two crossing shoes the
    // false head can land on the ball itself. Check for both knees above
    // the pelvis and a shin pointing up, even if the spine is horizontal.
    if (shoulders.y > hips.y-.25*scale && [25,26].every(i => points[i]?.y < hips.y-.12*scale) &&
        [27,28].some(i => points[i]?.y < hips.y-.8*scale)) return []
    return [{ id, shirt, appearance, points, shoulders, hips, scale, poseTime, visibleIds }]
  })
}

// A ball caught against the chest can be exactly on the spine in the
// image. Check for both hands around it before deferring to that overlap.
// Use the measured palms here, without the usual fingertip extension.
function gripDistance(k, p, radius, scale) {
  const left = k[15], right = k[16]
  if (!left || !right || (left.x-p.x)*(right.x-p.x) >= 0 ||
      Math.abs(left.x-right.x) < radius || Math.max(dist(p,left),dist(p,right)) > radius+.22*scale)
    return Infinity
  let gap = 0
  for (const side of [0,1]) {
    let palm = Infinity
    for (const i of [17,19,21]) {
      const finger = k[i+side]
      if (finger) palm = Math.min(palm,lineDistance(p,k[15+side],finger))
    }
    gap = Math.max(gap,palm)
  }
  return gap
}

function contactFor(person, p, radius) {
  const { points:k, scale:s, hips, shoulders } = person
  // Compare apparent torso and ball sizes before trusting pixel overlap.
  // Allow wide margins for foreshortening and a partially occluded ball.
  if (s < 3.4*radius || s > 14*radius) return null
  const match = (part,distance) => ({ part,distance,strength:1/(.4+distance) })
  let best = null
  function test(part, distance, padding) {
    // Constrain generous body-region matches when pose data is uncertain.
    const normalized = distance / (radius + padding*s)
    if (normalized > 1.48 || (best && normalized >= best.distance)) return
    best = match(part,normalized)
  }
  for (const side of [0,1]) {
    const wrist = k[15+side]
    // The lightweight model often puts finger landmarks near the knuckles,
    // especially when the ball hides the tips. Extend along the hand only.
    const hand = Math.min(...[17,19,21].map(i => {
      const finger = k[i+side]
      if (!wrist || !finger) return lineDistance(p,wrist,finger)
      const reach = Math.min(.95, .115*s/(dist(wrist,finger) || 1))
      return lineDistance(p,wrist,{
        x:finger.x + reach*(finger.x-wrist.x),
        y:finger.y + reach*(finger.y-wrist.y)
      })
    }))
    if (wrist && hand < radius*1.15 + s*.105) test('hand', hand, .112)
    test('leg', lineDistance(p, k[23+side], k[25+side]), .128)
    test('leg', lineDistance(p, k[25+side], k[27+side]), .087)
    test('foot', lineDistance(p, k[29+side] || k[27+side], k[31+side]), .09)
    test('arm', lineDistance(p, k[11+side], k[13+side]), .095)
    test('arm', lineDistance(p, k[13+side], k[15+side]), .06)
  }
  test('body', lineDistance(p, shoulders, hips), .29)
  test('shoulder', lineDistance(p, k[11], k[12]), .11)
  const nose = k[0], eye = mid(k[2], k[5]), mouth = mid(k[9], k[10])
  const head = nose || eye || mid(k[7], k[8])
  if (head) {
    // Limit a face hit to the central area from the eyes to the mouth.
    // Contacts above the eyes (forehead or crown) remain ordinary headers.
    const face = nose && eye && p.y >= eye.y - .012*s && p.y <= (mouth || nose).y + .072*s &&
      lineDistance(p, eye, mouth || nose) < radius*.73 + .099*s
    const crown = { x:head.x, y:head.y-.15*s }
    test(face ? 'face' : 'head', lineDistance(p, head, crown), .18)
  }
  if (best?.part === 'body' && p.y < hips.y-.22*s) {
    const gap = gripDistance(k,p,radius,s)
    if (gap <= radius) best = match('hand',gap/(radius+.05*s))
  }
  // A foreground kick can project directly across a distant person's
  // pelvis. Require comparable depth, a frontal stance and both legs down.
  if (best?.part === 'body' && k[23] && k[24] && k[25] && k[26] &&
      radius > .075*s && radius < .205*s && Math.abs(k[23].x-k[24].x) > .21*s &&
      p.y > hips.y + s*.055 && p.y < hips.y + s*.19 &&
      Math.abs(p.x - hips.x) < .075*s &&
      [k[25],k[26]].every(knee => knee.y > hips.y+.46*s && !(knee.z < -.23))) {
    // Measure against the impact site, not the end of the spine above
    // it. Otherwise even a centered hit loses most of the age allowance.
    best = match('groin',Math.hypot(p.x-hips.x,p.y-hips.y-.12*s)/(radius+.06*s))
  }
  if (!best) return null
  const { id, shirt, scale, poseTime, visibleIds } = person
  return { ...best, id, shirt, hips, scale, poseTime, visibleIds }
}

export function nearestContact(people, ball, aspect) {
  const p = { x:ball.x*aspect, y:ball.y }
  const matches = people.map(person => contactFor(person, p, ball.r*aspect)).filter(Boolean)
    .sort((a,b) => a.distance - b.distance)
  if (!matches.length) return null
  const best = matches[0]
  best.time = ball.time
  best.ambiguous = matches.length > 1 && matches[1].distance - best.distance < .18
  if (best.ambiguous) best.strength *= .34
  return best
}

// Reserve this fallback for a measured impact. A fast foot often moves
// several ball diameters in the interval between two pose estimates.
export function playerInReach(poses, ball, aspect) {
  const p = { x:ball.x*aspect,y:ball.y }
  const candidates = new Map()
  for (const pose of poses) {
    for (const person of pose.people) {
      const { id, shirt, points:k, scale, hips, shoulders, visibleIds } = person
      const poseTime = person.poseTime ?? pose.time
      const age = Math.abs(poseTime-ball.time)
      if (age > 600 || scale < 3.4*ball.r*aspect || scale > 14*ball.r*aspect) continue
      if (p.y < shoulders.y-scale*1.1 || p.y > hips.y+scale*2.15) continue
      const spine = lineDistance(p,shoulders,hips)
      const limbs = k.filter(Boolean).reduce((d,point) => Math.min(d,dist(p,point)),Infinity)
      const depthMismatch = Math.abs(Math.log(scale/(ball.r*aspect*7)))
      // A low phone looking across play can see the swinging shoe just
      // before and after the ball passes over it, a frame apart. Use an
      // extended kick to identify the player only on a measured reversal.
      const swing = age <= 175 && [0,1].some(side => {
        const knee = k[25+side], toe = k[31+side] || k[27+side]
        if (!knee || !toe || knee.y > hips.y+.16*scale || toe.y > hips.y+.35*scale) return false
        return Math.abs(toe.x-hips.x) > scale*.74 && Math.abs(toe.x-p.x) < scale*.42 &&
          p.y <= toe.y && toe.y-p.y < scale*1.35+ball.r*aspect
      })
      const distance = swing ? .45+age/600 :
        (.7*limbs+.3*spine)/(scale+ball.r*aspect) + age/1150 + depthMismatch*.38
      if (distance > 1.48 || distance >= (candidates.get(id)?.d ?? Infinity)) continue
      const crown = k[0] && p.y < k[0].y && dist(p,k[0]) < scale*.42+ball.r*aspect
      candidates.set(id,{ id, shirt, hips, scale, visibleIds, time:ball.time, poseTime, swing,
        part:crown ? 'head' : 'player',d:distance,
        strength:(swing ? .68 : .44)/(.65+distance),distance:crown ? 1.08 : 1.32 })
    }
  }
  const [a,b] = [...candidates.values()].sort((a,b) => a.d-b.d)
  if (!a || (b && b.d-a.d < .32)) return null
  return a
}

// A projected wrist is frequently at knee height in a frontal view. A
// nearby lifted leg makes it unsafe to call a hand on a direction change.
export function raisedContact(poses, ball, aspect) {
  const p = { x:ball.x*aspect,y:ball.y }
  const radius = ball.r*aspect
  let best, runnerUp
  for (const pose of poses) {
    const age = Math.abs(pose.time-ball.time)
    if (age > 190) continue
    for (const person of pose.people) {
      const {points:k,hips,scale,id,shirt,visibleIds} = person
      if (p.y < hips.y-1.08*scale || scale < 3.4*radius || scale > 14*radius) continue
      for (const side of [0,1]) {
        const ankle = k[27+side] || k[31+side], knee = k[25+side]
        if (!ankle && !knee) continue
        if (ankle && ankle.y > hips.y+scale*1.13 && (!knee || knee.y > hips.y+scale*.46)) continue
        const foot = lineDistance(p,ankle,k[31+side])
        const leg = lineDistance(p,knee,ankle)
        const gap = Math.min(leg,foot)
        // A raised knee can hide the ball from this view, with a wrist
        // projected over it. Only extend the margin for an actual high knee.
        const margin = knee && knee.y < hips.y-.1*scale ? .71 : .47
          // A fast, fully extended foot can be sampled a little below
          // the ball while a planted leg behind it overlaps exactly.
          const toe = k[31+side], planted = k[28-side]
          const swing = age <= 90 && knee && toe && planted && knee.y < hips.y+.35*scale &&
              planted.y > hips.y+.93*scale && Math.abs(toe.x-hips.x) > .85*scale &&
              Math.abs(toe.x-p.x) < radius+.2*scale && foot < radius+.56*scale &&
              poses.some(frame => {
                const dt = pose.time-frame.time
                if (dt < 80 || dt > 310) return false
                const past = frame.people.find(person => person.id === id)
                const from = past?.points[31+side]
                return from && dist(past.hips,hips) < .35*scale && dist(from,toe) > .54*scale &&
                  dist(from,p) > foot+.5*scale
              })
          if (!swing && gap >= radius + scale*margin) continue
          const distance = gap/(radius+.17*scale)+age/320
          const c = {id,shirt,hips,scale,visibleIds,poseTime:pose.time,time:ball.time,
            part:foot <= leg ? 'foot' : 'leg',distance,strength:1/(.4+distance)}
          if (swing) c.swing = true
        if (!best || distance < best.distance) {
          if (best && best.id !== id) runnerUp = best
          best = c
        } else if (best.id !== id && (!runnerUp || distance < runnerUp.distance)) runnerUp = c
      }
    }
  }
  if (best) best.ambiguous = !!runnerUp && runnerUp.distance-best.distance < .24
  return best
}

export function liftedLeg(poses, ball, aspect) {
  return !!raisedContact(poses,ball,aspect)
}

// A loose "in reach" match is not a touch if the player's entire visible
// silhouette stayed well to one side of the impact. Require both legs,
// both wrists, and observations bracketing the turn. Missing poses are
// inconclusive, especially for a fast swinging leg.
export function outsideReach(poses, ball, aspect, contact) {
  const x = ball.x*aspect, side = Math.sign(x-contact.hips.x)
  let first = Infinity, last = -Infinity
  for (const pose of poses) {
    if (Math.abs(pose.time-ball.time) > 160) continue
    const body = pose.people.find(p => p.id === contact.id)
    if (!body) return false
    const {points:k,hips,scale} = body
    if (![15,16,25,26,27,28,31,32].every(i => k[i]) ||
        [27,28].some(i => k[i].y < hips.y+scale) ||
        k.some(q => q && (x-q.x)*side < .45*scale+ball.r*aspect)) return false
    first = Math.min(first,pose.time)
    last = Math.max(last,pose.time)
  }
  return first <= ball.time-60 && last >= ball.time+60
}

// At an observed reversal a planted leg can overlap the ball more closely
// than the active player's knee or toe. Look for an actual approach to
// the impact, with a stable pelvis and a lower supporting foot. A pose
// alone must never create a new event.
export function activeKick(poses, ball, aspect, corroborated = false) {
  const p = { x:ball.x*aspect,y:ball.y }, r = ball.r*aspect
  let best, inferred
  for (const pose of poses) {
    const age = Math.abs(pose.time-ball.time)
    if (age > 125) continue
    for (const {id,shirt,visibleIds,scale,hips,points:k} of pose.people) {
      if (scale < 3.8*r || scale > 12*r || p.y < hips.y-.8*scale) continue
      for (const side of [0,1]) {
        const support = k[28-side], knee = k[25+side], toe = k[31+side]
        if (!support || support.y < hips.y+.95*scale) continue
        // A high kick can hide the shoe against another player. Only infer
        // the kicker at a corroborated impact when the thigh rises towards
        // the ball and the other foot stays planted. This is a player
        // association, never a measured foot or an additional impact.
        if (corroborated && knee && knee.y < hips.y+.16*scale &&
            Math.abs(knee.x-hips.x) > .7*scale && (p.x-knee.x)*(knee.x-hips.x) > 0 &&
            Math.abs(p.y-knee.y) < .45*scale && dist(knee,p) < 1.15*scale &&
            poses.some(old => {
              const dt = pose.time-old.time
              if (dt < 80 || dt > 345) return false
              const before = old.people.find(v => v.id === id)
              const from = before?.points[25+side], planted = before?.points[28-side]
              return from && planted && dist(before.hips,hips) < .35*scale &&
                dist(planted,support) < .28*scale && from.y-knee.y > .38*scale &&
                dist(from,p)-dist(knee,p) > .45*scale
            })) {
          if (inferred && inferred.id !== id) inferred = null
          else if (inferred !== null) inferred = {id,shirt,visibleIds,scale,hips,part:'player',
            distance:1.32,strength:.52,poseTime:pose.time,time:ball.time}
        }
        const extended = toe && Math.abs(toe.x-hips.x) > .78*scale &&
          support.y-toe.y > .3*scale && toe.y < hips.y+1.25*scale
        const lifted = knee && knee.y < hips.y+.23*scale && Math.abs(knee.x-p.x) <= r+.27*scale
        // A low side view can lose a player a frame before the hit. The
        // shin and knee must both extend towards the observed impact.
        const reaching = pose.time < ball.time && toe && knee && knee.y < hips.y+.45*scale &&
          Math.abs(knee.x-hips.x) > .55*scale && Math.abs(toe.x-p.x) < .4*scale &&
          Math.abs(knee.y-p.y) < .25*scale && (toe.x-knee.x)*(p.x-knee.x) > 0
        if (!extended && !lifted && !reaching) continue
        const foot = extended && (!lifted || dist(toe,p) < dist(knee,p))
        const limb = foot ? toe : knee, gap = dist(limb,p)
        if (limb.y < p.y-r || gap > r+.7*scale || !reaching && Math.abs(limb.x-p.x) > r+.27*scale) continue
        const moving = poses.some(old => {
          const dt = pose.time-old.time
          if (dt < 80 || dt > 345) return false
          const before = old.people.find(person => person.id === id)
          const from = before?.points[(foot ? 31 : 25)+side]
          if (!from || dist(before.hips,hips) >= .35*scale || Math.abs(before.scale-scale) >= .28*scale) return false
          const approach = dist(from,p)-gap
          const pastToe = before.points[31+side]
          if (reaching && !foot && pastToe && approach > .36*scale &&
              dist(pastToe,p)-dist(toe,p) > .36*scale) return true
          return approach > (foot ? .55 : .4)*scale && from.y-limb.y > (foot ? .16 : .38)*scale
        })
        if (!moving) continue
        if (best && best.id !== id) return null
        const distance = 1 + .3*gap/(r+.7*scale) + age/1800
        if (!best || distance < best.distance) {
          best = {id,shirt,visibleIds,scale,hips,part:foot ? 'foot' : 'leg',swing:true,
            distance,strength:1/(.4+distance),poseTime:pose.time,time:ball.time}
        }
      }
    }
  }
  return best ?? inferred
}

// A single raised limb can be a step or a held pose. During a short
// handoff between cameras look for one high, actively swinging foot,
// measured against a planted one and the same player's earlier ankle.
export function swingingFoot(views,time) {
  let best
  for (const view of views) {
    for (const pose of view.poses) {
      if (Math.abs(pose.time-time) > 175) continue
      for (const {id,shirt,points,scale,hips,visibleIds} of pose.people) {
        for (const side of [0,1]) {
          const ankle = points[27+side], knee = points[25+side], support = points[28-side]
          if (!ankle || !knee || !support || ankle.y > hips.y+.48*scale ||
              knee.y > hips.y+.44*scale || support.y < hips.y+.94*scale ||
              Math.abs(ankle.x-hips.x) < .36*scale) continue
          const rising = view.poses.some(frame => {
            const dt = pose.time-frame.time
            if (dt < 80 || dt > 350) return false
            const old = frame.people.find(p => p.id === id)
            const foot = old?.points[27+side]
            return foot && Math.abs(old.scale-scale) < .24*scale && foot.y-ankle.y > .56*scale
          })
          if (!rising) continue
          if (best && (best.view !== view || best.contact.id !== id)) return null
          if (!best || Math.abs(best.contact.poseTime-time) > Math.abs(pose.time-time)) {
            best = {view,contact:{id,shirt,scale,hips,visibleIds,time,poseTime:pose.time,
              part:'foot',raised:true,distance:1.32,strength:.48,crossing:true}}
          }
        }
      }
    }
  }
  return best
}

// Channel proportions tolerate exposure changes between views. Near black,
// sensor noise is too large a fraction of the signal to trust the hue.
function shirtDistance(a, b) {
  if (!a || !b) return null
  const x = a[0]+a[1]+a[2], y = b[0]+b[1]+b[2]
  if (Math.min(x,y) < 90) return null
  return Math.hypot(a[0]/x-b[0]/y, a[1]/x-b[1]/y, a[2]/x-b[2]/y)
}

function reacquired(a, b) {
  if (a.visibleIds?.includes(b.id) || b.visibleIds?.includes(a.id)) return false
  const elapsed = b.time - a.time
  if (!(elapsed >= 0 && elapsed <= 2500) || !a.hips || !b.hips) return false
  const smaller = Math.min(a.scale,b.scale)
  if (smaller < .7*Math.max(a.scale,b.scale) ||
      dist(a.hips,b.hips) > smaller*Math.min(.85,.35+elapsed/1800)) return false
  if (!a.shirt || !b.shirt) return false
  // Within a single camera brightness still helps separate a light shirt
  // from a dark one, even when both shirts are neutral.
  const rgb = Math.hypot(...a.shirt.map((v,i) => v-b.shirt[i]))
  const hue = shirtDistance(a.shirt,b.shirt)
  return hue === null ? rgb < 24 : hue < .08 && rgb < 95
}

// A projected ball, a player passing by or a body carried forward for the
// animation cannot establish a shared identity for a touch.
export function measuredContact(c, signal) {
  return (signal?.kind === 'hit' || signal?.kind === 'turn') && !signal.bridge &&
    !c.ambiguous && Number.isInteger(c.id) && c.id >= 0 &&
    Math.abs(c.poseTime-c.time) <= 145 && c.part !== 'hand' &&
    (c.part !== 'player' || c.swing) && (c.distance <= 1.1 || c.raised || c.swing)
}

// Compare local IDs only within the camera that assigned them.
export function differentPlayer(previous, contacts) {
  if (!previous.size) return contacts.size ? true : null
  let same = 0, different = 0
  for (const [view, now] of contacts) {
    const before = previous.get(view)
    if (!before) continue
    let weight = Math.min(now.strength, before.strength)
    // A view that separates both players and sees an extended kick beats
    // another camera's generic nearest-player guess through an overlap.
    if ((now.swing || before.swing) && (now.visibleIds?.includes(before.id) ||
        before.visibleIds?.includes(now.id))) weight *= 1.5
    // Negative IDs are auxiliary upper-body detections. If a normal
    // skeleton returns in the same position, this alone is no new pass.
    const partial = (now.id < 0 || before.id < 0) && now.hips && before.hips &&
      Math.abs(now.hips.x-before.hips.x) < Math.max(now.scale,before.scale)*.85
    if (before.id === now.id || partial) same += weight
    else if (reacquired(before,now)) same += .65*weight
    else different += weight
  }
  if (different || same) return different > same*1.15
  // Across disjoint views, similar shirts alone cannot prove identity.
  let difference = Infinity
  for (const a of previous.values()) for (const b of contacts.values()) {
    const distance = shirtDistance(a.shirt,b.shirt)
    if (distance !== null) difference = Math.min(difference, distance)
  }
  return Number.isFinite(difference) && difference > .16 ? true : null
}
