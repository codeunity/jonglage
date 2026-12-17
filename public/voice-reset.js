// Opt in per tab. Keep the microphone separate from camera capture, session
// recording and audio output, and only load the decoder after permission.
export function setupVoiceReset(notify,onReset) {
  const el=id=>document.getElementById(id)
  const button=el('voice'), panel=el('voicePanel'), start=el('voiceStart')
  const status=el('voiceStatus')
  let session

  function listening(on) {
    button.setAttribute('aria-pressed',String(on))
    button.title=on ? 'Stop listening for reset' : 'Set up voice reset'
    button.setAttribute('aria-label',button.title)
    button.querySelector('span').textContent=on ? 'Listening' : 'Voice reset'
  }
  function stop(message) {
    if (!session) return
    const old=session
    session=null
    clearTimeout(old.timeout)
    old.stream?.getTracks().forEach(track=>track.stop())
    old.node?.port.close()
    old.worker?.terminate()
    old.context?.close().catch(()=>{})
    listening(false)
    start.hidden=false
    if (panel.open) status.textContent=message ?? ''
    else if (message) notify(message)
  }

  button.onclick=()=>{
    if (session) return stop('Voice reset off')
    start.hidden=!navigator.mediaDevices?.getUserMedia || !window.AudioContext ||
      !window.AudioWorkletNode || !window.Worker || !window.WebAssembly
    status.textContent=start.hidden ? 'Voice reset is unavailable here. Use Reset round or R.' : ''
    panel.showModal()
  }
  panel.addEventListener('close',()=>{ if (!session?.armed) stop() })
  document.addEventListener('visibilitychange',()=>{
    if (document.hidden) stop('Voice reset off while away from this tab')
  })
  window.addEventListener('pagehide',()=>stop())

  start.onclick=async()=>{
    if (session) return
    const current=session={}
    start.hidden=true
    status.textContent='Allow microphone access to continue.'
    function failed() {
      if (session===current) stop('Voice reset unavailable. Check your microphone or use Reset round or R.')
    }
    try {
      const context=current.context=new AudioContext()
      await context.resume()
      if (session!==current) return
      const stream=await navigator.mediaDevices.getUserMedia({audio:{
        channelCount:1,echoCancellation:true,noiseSuppression:true,autoGainControl:true
      }})
      if (session!==current) return stream.getTracks().forEach(track=>track.stop())
      current.stream=stream
      stream.getAudioTracks()[0].onended=failed
      status.textContent='Starting local voice recognition…'
      current.timeout=setTimeout(failed,30000)
      await context.audioWorklet.addModule(new URL('./voice-input.js',import.meta.url))
      if (session!==current) return
      const source=context.createMediaStreamSource(stream)
      const node=current.node=new AudioWorkletNode(context,'reset-input',{
        numberOfOutputs:0,channelCount:1,channelCountMode:'explicit'
      })
      node.onprocessorerror=failed
      const worker=current.worker=new Worker(new URL('./voice-worker.js',import.meta.url),{type:'module'})
      worker.onerror=failed
      worker.onmessageerror=failed
      let pending=0
      node.port.onmessage=({data})=>{
        // Bound memory and latency if pose inference saturates the laptop.
        // A dropped block automatically starts a new recognition stream.
        if (session!==current || pending>=8 || context.currentTime-data.end>.4) return
        worker.postMessage(data,[data.samples.buffer])
        pending++
      }
      worker.onmessage=({data})=>{
        if (session!==current) return
        if (data==='failed') return failed()
        if (data==='ready') {
          if (!panel.open || document.hidden) return stop()
          clearTimeout(current.timeout)
          source.connect(node)
          current.armed=true
          listening(true)
          panel.close()
          notify('Listening for “reset”. Click the microphone to stop.')
          return
        }
        pending--
        if (data && !document.hidden && context.currentTime-data.end<.4) {
          onReset((context.currentTime-data.start)*1000)
        }
      }
    } catch { failed() }
  }
}
