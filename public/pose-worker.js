// MediaPipe's WebAssembly loader needs importScripts in a classic worker.
async function start() {
  const { loadModel } = await import('./pose-model.js')
  const delegate = self.name === 'jonglage-pose-gpu' ? 'GPU' : 'CPU'
  const model = await loadModel(delegate)
  // Warm up the inference graph before taking the first live frame.
  model.detect(new ImageData(16, 16))
  self.onmessage = ({ data }) => {
    try {
      const { landmarks, worldLandmarks } = model.detect(data.frame)
      self.postMessage({ landmarks, worldLandmarks, time: data.time, generation: data.generation })
    } catch (error) {
      self.postMessage({ error: error.message || String(error) })
    }
  }
  self.postMessage({ ready: true, delegate })
}

start().catch(error => self.postMessage({ error: error.message || String(error) }))
