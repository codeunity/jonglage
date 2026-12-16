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
  return players.flatMap(({ id, landmarks, shirt }) => {
    const points = landmarks.map(p => p && p.visibility >= .48 ? { x:p.x*aspect, y:p.y } : null)
    const shoulders = mid(points[11], points[12])
    const hips = mid(points[23], points[24])
    if (!shoulders || !hips) return []
    const scale = dist(shoulders, hips)
    if (scale < .035) return []
    return [{ id, shirt, points, shoulders, hips, scale, poseTime, visibleIds }]
  })
}

function contactFor(person, p, radius) {
  const { points:k, scale:s, hips, shoulders } = person
  let best = null
  function test(part, distance, padding) {
    // Constrain generous body-region matches when pose data is uncertain.
    const normalized = distance / (radius + padding*s)
    if (normalized > 1.48 || (best && normalized >= best.distance)) return
    best = { part, distance:normalized, strength:1/(.4+normalized) }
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
    if (hand < radius*1.15 + s*.105) test('hand', hand, .112)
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
  if (k[23] && k[24] && p.y > hips.y + s*.025 && p.y < hips.y + s*.225 &&
      Math.abs(p.x - hips.x) < Math.min(.09*s, .33*dist(k[23], k[24]))) {
    if (best && best.part !== 'hand') best.part = 'groin'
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
      if (age > 600) continue
      if (p.y < shoulders.y-scale*1.1 || p.y > hips.y+scale*2.15) continue
      const spine = lineDistance(p,shoulders,hips)
      const limbs = k.filter(Boolean).reduce((d,point) => Math.min(d,dist(p,point)),Infinity)
      const distance = (.7*limbs+.3*spine)/(scale+ball.r*aspect) + age/1150
      if (distance > 1.48 || distance >= (candidates.get(id)?.d ?? Infinity)) continue
      const crown = k[0] && p.y < k[0].y && dist(p,k[0]) < scale*.42+ball.r*aspect
      candidates.set(id,{ id, shirt, hips, scale, visibleIds, time:ball.time, poseTime,
        part:crown ? 'head' : 'player',d:distance,
        strength:.44/(.65+distance),distance:crown ? 1.08 : 1.32 })
    }
  }
  const [a,b] = [...candidates.values()].sort((a,b) => a.d-b.d)
  if (!a || (b && b.d-a.d < .32)) return null
  return a
}

// A projected wrist is frequently at knee height in a frontal view. A
// nearby lifted leg makes it unsafe to call a hand on a direction change.
export function liftedLeg(poses, ball, aspect) {
  const p = { x:ball.x*aspect,y:ball.y }
  for (const pose of poses) {
    if (Math.abs(pose.time-ball.time) > 190) continue
    for (const {points:k,hips,scale} of pose.people) {
      if (p.y < hips.y-1.08*scale) continue
      for (const side of [0,1]) {
        const ankle = k[27+side] || k[31+side], knee = k[25+side]
        if (!ankle && !knee) continue
        if (ankle && ankle.y > hips.y+scale*1.13 && (!knee || knee.y > hips.y+scale*.46)) continue
        const gap = Math.min(lineDistance(p,knee,ankle),lineDistance(p,ankle,k[31+side]))
        // A raised knee can hide the ball from this view, with a wrist
        // projected over it. Only extend the margin for an actual high knee.
        const margin = knee && knee.y < hips.y-.1*scale ? .71 : .47
        if (gap < ball.r*aspect + scale*margin) return true
      }
    }
  }
  return false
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

// Player IDs are stable only within a single view. Compare last and current
// contacts inside each view first. Never equate two cameras' local IDs.
export function differentPlayer(previous, contacts) {
  if (!previous.size) return contacts.size ? true : null
  let same = 0, different = 0
  for (const [view, now] of contacts) {
    const before = previous.get(view)
    if (!before) continue
    const weight = Math.min(now.strength, before.strength)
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
