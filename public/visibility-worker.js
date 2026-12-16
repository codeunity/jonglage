// Share one low-rate detector between the laptop and all its previews.
// Keep the heavier object scan off the frame/pose processing path.
async function start() {
  const { FilesetResolver, ObjectDetector } = await import('./mediapipe/vision_bundle.mjs')
  const files = await FilesetResolver.forVisionTasks('/mediapipe')
  const detector = await ObjectDetector.createFromOptions(files, {
    baseOptions: { modelAssetPath:'/mediapipe/efficientdet_lite0.task', delegate:'CPU' },
    runningMode:'IMAGE',
    categoryAllowlist:['chair','couch','dining table','bed','person','handbag'],
    scoreThreshold:.15,
    maxResults:16
  })
  self.onmessage = ({ data:frame }) => {
    try {
      const boxes = detector.detect(frame).detections.map(({categories,boundingBox:b}) => ({
        name:categories[0].categoryName, score:categories[0].score,
        x:b.originX/frame.width, y:b.originY/frame.height,
        w:b.width/frame.width, h:b.height/frame.height
      }))
      self.postMessage({ boxes })
    } catch { self.postMessage({ error:true }) }
  }
  self.postMessage({ ready:true })
}

start().catch(() => self.postMessage({ error:true }))
