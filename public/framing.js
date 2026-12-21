// Prefer evidence from multiple frames. One raised leg is normal in this game.
const visible = p => p && (p.visibility ?? 1) >= .48
export function framing(people,aspect) {
  let feet = 0, heads = 0, sideways = 0, left = 0, right = 0, stacked = false
  const hips = []
  for (const person of people) {
    const k = person.points ?? person.landmarks
    const unit = person.points ? aspect : 1
    const feetIn = [27,28,29,30,31,32].some(i=>visible(k[i]) && k[i].y < .965)
    const headIn = [0,7,8].some(i=>visible(k[i]) && k[i].y > .09)
    if (feetIn) feet++
    if (headIn) heads++
    const shoulder = [k[11],k[12]].find(visible), hip = [k[23],k[24]].find(visible)
    if (!hip || !shoulder) continue
    const dx = (hip.x-shoulder.x)*aspect/unit, dy = hip.y-shoulder.y
    if (dy < .6*Math.abs(dx)) sideways++
    const x = hip.x/unit
    if (x < .1) left++
    if (x > .9) right++
    const width = Math.hypot(dx,dy)*.65
    if (hips.some(h=>Math.abs(h.x-x)*aspect < Math.max(width,h.width))) stacked = true
    hips.push({x,width})
  }
  const n = people.length
  let tip = ''
  if (n && sideways === n) tip = 'Sideways view · rotate the camera 90°'
  else if (feet < n && heads < n || left && right) tip = 'Move back to fit heads and feet'
  else if (feet < n) tip = 'Tilt down until the nearest shoes and floor are visible'
  else if (heads < n) tip = 'Tilt up to leave room above heads'
  else if (left || right) tip = 'Pan ' + (left ? 'left' : 'right') + ' to center the group'
  else if (stacked) tip = 'Move sideways to separate overlapping players'
  return {tip,feet,heads,n}
}

export class FramingGuide {
  observe(ball,aspect,time) {
    if (ball && ball.y < ball.r*aspect*2.35) this.high = time
  }

  update(people,aspect,time) {
    if (!this.frames || time-this.last > 1200 || time < this.last) this.frames = []
    this.last = time
    const f = framing(people,aspect)
    this.frames = this.frames.filter(sample=>time-sample.time < 2400)
    this.frames.push({...f,time})
    const feet = this.frames.reduce((count,row)=>count+row.feet,0)
    const n = this.frames.reduce((count,row)=>count+row.n,0)
    this.footRate = n ? feet/n : null
    if (this.frames.length < 3 || time-this.frames[0].time < 950) return ''
    const tips = new Map()
    for (const sample of this.frames) tips.set(sample.tip,(tips.get(sample.tip)||0)+1)
    for (const [tip,count] of tips) {
      if (tip && count > .56*this.frames.length) {
        if (time-this.high < 5000 && tip.startsWith('Tilt down')) return 'Move back to fit both the floor and high arcs'
        return tip
      }
    }
    if (n && time-this.high < 2500) return 'High arc at the edge · move back or tilt up slightly'
    return ''
  }
}

export function telemetry(tracker,pose,fps) {
  const ms = n => Math.round(Math.min(10000,Math.max(0,n || 0))*10)/10
  const stats = {wasm:tracker.engine === 'Rust/Wasm',frameMs:ms(tracker.frameMs),
    poseMs:ms(pose.ms),poseFps:ms(pose.fps),fps:ms(fps)}
  // Both moving averages cover the same exposures with identical weights.
  if (Number.isFinite(tracker.computeMs)) stats.readbackMs = ms(tracker.frameMs-tracker.computeMs)
  return stats
}
