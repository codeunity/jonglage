import { t as init, n as createKeywordSpotter } from './voice/kws.js'

// Offsets from the unmodified model pack's preload.js.metadata (voice/NOTICE.txt).
const files = [
  ['/decoder.onnx',0,759829],
  ['/encoder.onnx',759829,12736101],
  ['/joiner.onnx',12736101,13074255],
  ['/tokens.txt',13074255,13076183]
]

// The English acoustic model often decodes a German uvular R as HH.
// Include competing words in the search so that e.g. “three set” doesn't
// always win a match on the shorter “reset” suffix.
const matches = phrases => phrases.map(phrase => ({tokens:phrase.split(' ')}))
const keywords = [
  {label:'reset',score:1.4,threshold:.3,matches:matches([
    'R IY0 S EH1 T','R IY1 S EH2 T','R IY1 S EH1 T','R IY0 Z EH1 T',
    'R IH0 S EH1 T','R IY1 Z EH2 T','R IY2 S EH1 T','HH IY1 S EH1 T'
  ])},
  {label:'other',score:1.55,threshold:.3,matches:matches([
    'TH R IY1 S EH1 T','HH IY1 Z AH1 L T','HH IY1 S EH1 P T','P R IY0 S EH1 T'
  ])}
]

export async function createResetDetector(bytes) {
  if (bytes.length !== files.at(-1)[2]) throw new Error('Incomplete voice model')
  const module = await init()
  const model = {}
  for (const [file,start,end] of files) {
    module.FS.writeFile(file,bytes.subarray(start,end))
    model[file.slice(1).split('.')[0]] = file
  }
  const detector = createKeywordSpotter(module,{model,maxActivePaths:6,keywords})
  for (const [file] of files) module.FS.unlink(file)
  return detector
}

// Worklet time is in seconds from the start of the microphone AudioContext.
// Keep delayed audio out of the next rally, even if the UI thread stalls.
export class ResetStream {
  lastHit = -Infinity
  lastFrame = 0

  constructor(detector) {
    this.detector = detector
  }

  feed({samples,rate,end}) {
    const gap = end - samples.length/rate - this.lastFrame
    if (gap > .02) this.detector.reset()
    this.lastFrame = end
    const hits = this.detector.processAudio(samples,rate)
    if (end-this.lastHit < 2) return
    const hit = hits.find(h => h.label === 'reset')
    if (!hit) return
    this.lastHit = end
    // Decoder timestamps are segment-relative. Allow for the final blank
    // frames and chunk lookahead measured in streaming mode (~300–600 ms).
    const duration = hit.timestamps.at(-1)-hit.timestamps[0]
    return {start:end-duration-.6,end}
  }
}
