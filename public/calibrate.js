import { timeOffset } from './ball-time.js'
import { paired, fitRays } from './ball-geometry.js'

// The phone already maps its timestamps onto the laptop's clock. Only
// override that timing when the motion and the held-out geometry agree.
export function calibrationReport(a,b) {
  const timing=timeOffset(a,b)
  const trial=offset=>{
    const pairs=paired(a,b,offset)
    const report={offset}
    const fit=fitRays(pairs,report)
    return {fit:fit && {...fit,offset,last:pairs.at(-1)[0].t},report}
  }
  const base=trial(0)
  if (!timing || timing.quality<.35 || Math.abs(timing.offset)<7) return base
  const corrected=trial(timing.offset)
  if (!corrected.fit) return !base.fit && corrected.report.pairs>base.report.pairs ? corrected : base
  const loss=f=>f.error+.14*(1-f.support)
  return !base.fit || loss(corrected.fit)+.008<loss(base.fit) ? corrected : base
}

export function calibrate(a,b) {
  return calibrationReport(a,b).fit
}
