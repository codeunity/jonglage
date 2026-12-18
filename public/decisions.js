import { readSetting, writeSetting } from './settings.js'

const key = 'decisions.v1'
const limit = 500

// Keep only the explanation of a call. Reports may also contain player
// identities and appearance hints, which must stay out of this journal.
export function setupDecisions(ref, score, notify) {
  let entries = []
  let warned = false
  try {
    const saved = JSON.parse(readSetting(key))
    if (Array.isArray(saved)) entries = saved.slice(-limit)
  } catch { /* Start a fresh journal when stored data is damaged. */ }

  function record(kind, evidence, report) {
    const now = performance.now()
    const at = Date.now()
    let cameras = 0
    for (const view of ref.views.values()) {
      if (now - view.frameTime < 1450) cameras++
    }
    entries.push({
      at, time:Number.isFinite(report?.time) ? Math.round(at + report.time - now) : at,
      kind, score:score(), team:ref.team, cameras,
      views:Number.isSafeInteger(report?.views) ? report.views : 0,
      evidence:typeof evidence === 'string' ? evidence.slice(0,120) : ''
    })
    if (entries.length > limit) entries.shift()
    try { writeSetting(key,JSON.stringify(entries)) }
    catch {
      if (!warned) notify('Browser storage unavailable. Recent decisions could not be saved.')
      warned = true
    }
  }

  // The replay lab also listens here. Rejected candidates have no onCall
  // event. Log them too, so near misses can be checked without a video.
  const replay = ref.onDetection
  ref.onDetection = report => {
    replay?.(report)
    if (report?.kind === 'ignored') record(report.kind,report.evidence,report)
  }
  return record
}
