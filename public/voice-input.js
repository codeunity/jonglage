// Only copy mono samples on the audio thread. No playback and no recognition
// here. Each message transfers one ~50 ms block without copying it again.
class ResetInput extends AudioWorkletProcessor {
  size = Math.round(sampleRate*.05)
  samples = new Float32Array(this.size)
  used = 0

  process([input]) {
    const channel = input[0]
    if (!channel) return true
    for (let i=0;i<channel.length;i++) {
      this.samples[this.used++] = Math.max(-1,Math.min(1,channel[i]))
      if (this.used !== this.size) continue
      const end = (currentFrame+i+1)/sampleRate
      this.port.postMessage({samples:this.samples,rate:sampleRate,end},[this.samples.buffer])
      this.samples = new Float32Array(this.size)
      this.used = 0
    }
    return true
  }
}

registerProcessor('reset-input',ResetInput)
