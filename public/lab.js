import { Room, Timeline, LiveMotion, frameIndex } from './space.js'
import { Stage } from './scene.js'
import { readSetting, writeSetting } from './settings.js'

const el = id => document.getElementById(id)
const labels = {ball:'Ball',touch:'Touch',floor:'Floor',hand:'Hand',ceiling:'Ceiling',face:'Face',groin:'Groin'}
const actions = {count:'Point',repeat:'Same player',unknown:'Unclear touch',ignored:'No call',floor:'Drop',hand:'Hand touch',ceiling:'Ceiling'}
const pct = n => Math.round(n*100)+'%'
const time = t => (t/1000).toFixed(1)+' s'
const set = (id,text) => { if (el(id).textContent !== text) el(id).textContent = text }

// Only confirmed outcomes contribute to the empirical rate. Keep separate
// totals for each call and let a reviewer correct a previous rating.
export function review(totals,kind,old,right) {
  const count = totals[kind] ??= {right:0,n:0}
  if (old == null) count.n++
  count.right += Number(right)-Number(old ?? false)
  return count
}

export function setupLab(ref) {
  const dialog=el('lab'), source=el('labSource'), range=el('scrub')
  const stage=new Stage(el('space'))
  const meters = Object.entries(labels).map(([name,label]) => {
    const row=document.createElement('div')
    row.className='meter'
    row.innerHTML=label+'<div><span></span></div><b>—</b>'
    el('meters').append(row)
    return {name,bar:row.querySelector('span'),number:row.querySelector('b')}
  })
  let totals={}, recording, loading, paused, snapshot, frozen, active, key, position=0, follow=true
  let raf, previous, painted, signature, currentEvent, motion, statusAt
  let rated = new Map()
  try {
    const saved = JSON.parse(readSetting('verified.v2'))
    if (saved?.totals && Array.isArray(saved.answers)) {
      rated = new Map(saved.answers)
      totals = saved.totals
    }
  } catch {}
  const sessionId = Date.now()
  const replays = new Map()
  const files = new Map()
  const liveView = id => id==='combined' ? ref.combined : ref.views.get(id)
  let collecting=false, takeStart, takeEnd, takeEvents, fileEnd, manual=false
  ref.onDetection = report => {
    if (!report) return
    for (const v of ref.views.values()) v.log?.events.push(report)
    if (ref.combined?.log?.frames.length) ref.combined.log.events.push(report)
    if (collecting && report.time >= takeStart) takeEvents.push(report)
  }

  // Recorded angles share the same decisions and clock, including cameras
  // that start late or miss part of the recording.
  function recordFrame(view,frame) {
    if (!collecting || frame.t<takeStart) return
    const id='take/'+view.id
    if (!replays.has(id)) replays.set(id,{name:view.name,frames:[],events:takeEvents,hits:0})
    const take=replays.get(id)
    take.frames.push(frame)
    if (frame.ball) take.hits++
  }

  // This ring buffer lives only in this tab. The renderer sleeps while closed.
  function captureView(view) {
    if (!view.room || view.room.aspect!==view.aspect || view.roomEpoch!==view.epoch) {
      view.room=new Room(view.aspect)
      view.roomEpoch=view.epoch
      view.log=new Timeline()
      if (view===active) motion=new LiveMotion()
    }
    const t=view.frameTime
    if (t-(view.log.frames.at(-1)?.t ?? -Infinity)<25) return
    const frame=view.room.step(t,view.poses.at(-1),view.sample)
    view.log.add(frame)
    recordFrame(view,frame)
  }
  function captureAll(now) {
    let best=0
    for (const view of ref.views.values()) {
      if (!Number.isFinite(view.frameTime) || now-view.frameTime>450) continue
      if (view.sample) best=Math.max(best,view.sample.confidence)
      captureView(view)
    }
    ref.captureCombined?.(now)
    if (collecting && ref.combined?.log) {
      // The fusion step owns its own timeline. Copy only new frames even
      // when the background timer and the renderer run during the same tick.
      const frames=ref.combined.log.frames
      const last=replays.get('take/combined')?.frames.at(-1)?.t ?? takeStart-1
      let i=frames.length
      while (i && frames[i-1].t>last) i--
      for (;i<frames.length;i++) recordFrame(ref.combined,frames[i])
    }
    return best
  }
  function capture() {
    const best=captureAll(performance.now())
    set('ballSignal',best ? 'Ball '+pct(best) : '')
    if (dialog.open) sync()
  }
  setInterval(capture,50)

  function sync() {
    const views=[...ref.views.values()]
    if (views.length>1 && ref.combined) views.unshift(ref.combined)
    const options=views.map(v=>[v.id,v.name+' · Live'])
    if (!views.length && location.hash!=='#replay') options.push(['','No live cameras'])
    if (!collecting) {
      const combined=replays.get('take/combined')
      if (combined && replays.size>2) options.push(['take/combined',combined.name+' · Last recording'])
      for (const [id,take] of replays) {
        if (id!=='take/combined') options.push([id,take.name+' · Last recording'])
      }
    }
    for (const [id,file] of files) options.push([id,file.name+' · Replay'])
    if (!options.length) options.push(['','No camera'])
    const next=JSON.stringify(options)
    if (next===signature && active===liveView(key)) return
    signature=next
    // Follow the best available live source until a user picks an angle.
    // A joining phone must not interrupt a paused review or an explicit choice.
    const available=options.some(([id])=>id===key)
    if (!available) manual=false
    const keep=available && (manual || !follow)
    source.replaceChildren(...options.map(([id,name])=>new Option(name,id)))
    source.value=keep ? key : options[0][0]
    if (key!==source.value || active!==liveView(key)) select()
  }

  function select() {
    const history=frozen?.angles.get(source.value)
    if (!history) frozen=null
    const changeAngle=!!history || (files.has(key) && files.has(source.value)) ||
      (replays.has(key) && replays.has(source.value))
    key=source.value
    active=liveView(key)
    snapshot=history ?? files.get(key) ?? replays.get(key)
    follow=!snapshot
    if (!changeAngle) {
      paused=false
      position=replays.has(key) ? takeStart : 0
    }
    previous=performance.now()
    painted=null
    currentEvent=undefined
    motion=new LiveMotion()
    statusAt=-Infinity
    if (changeAngle) stage.dirty=true
    else stage.home()
    el('labLive').hidden=!!snapshot && !history
    el('labLive').disabled=follow
  }
  source.onchange=()=>{ manual=true;select() }

  function data() { return snapshot ?? active?.log }
  function freeze() {
    if (!follow) return
    if (!active?.log?.frames.length) return
    // Keep references to this 30-second window before the live buffers
    // roll on, so a paused moment can be examined from another angle.
    const events=active.log.events.slice()
    frozen={bounds:bounds(active.log),angles:new Map()}
    for (const view of [...ref.views.values(),ref.combined]) {
      if (view?.log?.frames.length) frozen.angles.set(view.id,{frames:view.log.frames.slice(),events})
    }
    snapshot=frozen.angles.get(key)
    follow=false
    el('labLive').disabled=false
  }

  function rate(right) {
    if (!currentEvent) return
    const id=eventKey(currentEvent)
    const previous=rated.get(id)
    review(totals,category(currentEvent),previous,right)
    rated.set(id,right)
    // Live decisions expire with this tab. The same saved reconstruction
    // can be reviewed again after reload without inflating the denominator.
    try {
      const answers=[...rated].filter(([id])=>id.startsWith('file/'))
      writeSetting('verified.v2',JSON.stringify({totals,answers}))
    } catch {}
    showRate(currentEvent)
  }
  const category = event => event.effect || event.kind
  const eventKey = e => [files.has(key) ? 'file/'+recording.name : sessionId,e.time,category(e)].join('/')
  function showRate(e) {
    el('verdict').hidden=!e || e.kind==='ignored' || e.kind==='unknown'
    if (el('verdict').hidden) return
    const id=eventKey(e)
    const count=totals[category(e)]
    const name=labels[category(e)] || actions[e.kind]
    el('labYes').setAttribute('aria-pressed',String(rated.get(id)===true))
    el('labNo').setAttribute('aria-pressed',String(rated.get(id)===false))
    set('labRate',count?.n ? name+' · '+count.right+' of '+count.n+' reviewed calls correct'+
      (count.n>=5 ? '. Estimated chance of a correct call is '+pct((count.right+1)/(count.n+2))+
        ' (smoothed).' : ' · Estimate after 5 reviews') :
      'Review 5 calls of this type for a probability estimate based on your feedback.')
  }
  el('labYes').onclick=()=>rate(true)
  el('labNo').onclick=()=>rate(false)

  function readings(frame,event) {
    if (currentEvent!==event) {
      currentEvent=event
      set('labDecision',event ? (labels[event.effect] || actions[event.kind]) : 'Waiting for a touch')
      const owner=event?.player && frame?.fusion ? 'Player '+event.player+' · ' : ''
      set('labReason',event ? owner+event.evidence+' · '+event.views+(event.views===1 ? ' view' : ' views') :
        'A decision will appear when the ball changes direction.')
      set('labStamp',event && files.has(key) ? time(event.time) : '')
      showRate(event)
    }
    for (const {name,bar,number} of meters) {
      const value=name==='ball' ? frame?.ball?.[3] : event?.scores[name]
      const text=value==null ? '—' : pct(value)
      if (number.textContent===text) continue
      bar.style.width=value==null ? '0%' : text
      number.textContent=text
    }
  }

  function alignment(frame,file,take) {
    const info=frame?.fusion
    const badge=el('labAlignment')
    badge.toggleAttribute('hidden',!info)
    if (!info) return false
    const {sources,aligned,estimated,primary,cameras}=info
    const partial=aligned<sources || sources<2
    const label=sources>1 ? aligned+' of '+sources+' cameras aligned' :
      sources ? 'One active camera' : 'Waiting for cameras'
    set('labAlignment',label)
    badge.classList.toggle('pending',partial)
    const tracking='Faded players show estimated positions during gaps.'
    let tip='Blue rings show players seen by several cameras. '+tracking
    if (follow && partial) {
      const missing=cameras?.length && cameras.length===aligned ? [...ref.views.values()]
        .filter(view=>!cameras.some(c=>c.name===view.name)).map(view=>view.name) : []
      const target=missing.length===1 && primary ? primary+' and '+missing[0] : 'all cameras'
      tip=sources<2 ? 'Waiting for another view. Check the camera previews.' :
        'Keep the cameras still and move the ball within sight of '+target+'.'
    }
    set('labTip',tip)
    const reference=primary ? 'Aligned to '+primary+'. ' : ''
    const context=file ? 'Decisions were recomputed from the recording.' :
      take ? 'Last recording in this tab.' : 'Select an individual camera to check its view.'
    set('labStats',reference+(partial && follow && estimated ? tracking : context))
    return true
  }

  function bounds(log) {
    if (frozen) return frozen.bounds
    if (files.has(key)) return [0,fileEnd]
    if (replays.has(key)) return [takeStart,takeEnd]
    return [log?.frames[0]?.t ?? 0,log?.frames.at(-1)?.t ?? 0]
  }

  function render(now) {
    const file=files.get(key)
    const take=replays.get(key)
    if (follow && active) {
      if (active===ref.combined) captureAll(performance.now())
      else if (now-active.frameTime<=450) captureView(active)
    }
    const waiting=follow && (!active || now-active.frameTime>950)
    const log=data(), frames=log?.frames ?? []
    const [first,end]=bounds(log)
    if (follow) position=end
    else if (!paused) {
      position=Math.min(end,position+Math.max(0,now-previous))
      if (position>=end) paused=true
    }
    previous=now
    const index=frameIndex(frames,position)
    const sample=frames[index]
    // Keep the shared playhead when the selected angle had no feed, without
    // freezing people in place or showing a camera before it joined.
    const gap=snapshot && sample && (sample.t>position+100 || position-sample.t>450)
    const frame=waiting || gap ? null : sample
    const shown=follow && frame ? motion.sample(frame,now) : frame
    if (painted!==shown || stage.dirty) {
      stage.draw(frame ? frames : [],index,shown)
      painted=shown
    }
    // Scrub and readout updates can trigger layout. Keep them independent
    // of orbit gestures and animated frames, but respond immediately to input.
    if (now-statusAt<100) return
    statusAt=now
    const events=log?.events ?? []
    const event=waiting ? null : events.findLast(e=>e.time<=position+20 && e.time>=first) ?? null
    const button=paused ? 'Play' : 'Pause'
    if (el('labPlay').title!==button) {
      el('labPlay').title=button
      el('labPlay').setAttribute('aria-label',button+' replay')
      el('labPlay').querySelector('i').style.setProperty('--icon','url(/icons/'+button.toLowerCase()+'.svg)')
    }
    el('labBack').disabled=!events.some(e=>e.time<position-60 && e.time>=first)
    el('labNext').disabled=!events.some(e=>e.time>position+60 && e.time<=end)
    el('labPlay').disabled=range.disabled=frames.length<2
    range.min=first
    range.max=end
    range.value=position
    set('labTime',time(Math.max(0,position-first)))
    set('labMode',follow ? 'Live' : paused ? 'Paused' : 'Replay')
    set('labSeen',frame ? frame.players.length+(frame.players.length===1 ? ' player' : ' players')+
      (frame.fusion?.estimated ? ' · '+frame.fusion.estimated+' estimated' : '')+
      (frame.ball ? ' · Ball tracked' : ' · Ball out of view') : '')
    set('labMessage',frame ? '' : gap ? 'No frames from this angle at this time.' : loading ? 'Loading reconstruction…' :
      active ? 'Waiting for camera frames…' : 'Enable the laptop camera or add a phone to see live tracking.')
    set('depthNote',frame && !frame.anchored ? 'Floor uncertain · Drag to rotate' : 'Estimated depth · Drag to rotate')
    readings(frame,event)
    if (alignment(frame,file,take)) return
    if (gap) {
      set('labTip','Select another angle to see this part of the rally.')
      set('labStats','The timeline and calls are shared by all cameras.')
    } else if (take) {
      set('labTip',take.name+' · Last recording in this tab')
      set('labStats','Ball detected in '+pct(take.hits/take.frames.length)+' of scene frames. Decisions combine all cameras.')
    } else if (file) {
      set('labTip',file.feet+'% of player observations had a foot clear of the lower edge. '+
        (file.feet<80 ? 'Move back first, then tilt down slightly if shoes are still cropped.' : 'Keep the floor and high arcs in view.'))
      const count=files.size-Number(files.has('file/combined'))
      const description=count>1 ? 'Decisions combine '+count+' reconstructed views' : 'Single-camera reconstruction'
      set('labStats',description+' · Ball visible to the tracker in '+file.coverage+
        '% of frames. Recomputed decisions may differ from the original session.')
    } else {
      const stats=active?.stats
      set('labTip',active?.warning || active?.guidance || (frame?.players.length ?
        'Keep a strip of floor below the nearest shoes and space above the highest arc.' :
        'Place the phone to the side of the laptop view, looking across the playing area.'))
      const feet=active?.guide?.footRate
      set('labStats',stats && !waiting ? (feet==null ? '' : 'Feet in frame '+pct(feet)+' · ')+ active.name+' CPU · '+(stats.wasm ? 'Rust/Wasm' : 'JS fallback')+
        ' · Ball '+stats.fps+' fps / '+stats.frameMs+' ms · Pose '+stats.poseFps+' fps / '+stats.poseMs+
        ' ms · Frame age '+Math.max(0,Math.round(now-active.frameTime))+' ms' :
        'Each camera runs ball and pose detection locally. The laptop combines the evidence.')
    }
  }
  let tick=0
  function loop(now) {
    if (!dialog.open) return
    if (now-tick>=15 || stage.dirty) { render(now);tick=now }
    raf=requestAnimationFrame(loop)
  }
  const resize=new ResizeObserver(()=>stage.dirty=true)
  resize.observe(el('space'))
  range.oninput=()=>{ freeze();paused=true;position=+range.value;statusAt=-Infinity }
  el('labPlay').onclick=()=>{
    freeze()
    const [first,end]=bounds(data())
    if (paused && position>=end) position=first
    paused=!paused
    previous=performance.now()
    statusAt=-Infinity
  }
  el('labLive').onclick=()=>{
    frozen=null
    if (!manual && ref.views.size>1 && ref.combined) source.value='combined'
    select()
  }
  function jump(forward) {
    freeze()
    const log=data()
    if (!log) return
    const [first,end]=bounds(log)
    const {events}=log
    const e=forward ? events.find(e=>e.time>position+60) : events.findLast(e=>e.time<position-60)
    if (!e) return
    position=Math.max(first,Math.min(end,e.time))
    paused=true
    statusAt=-Infinity
  }
  el('labBack').onclick=()=>jump(false)
  el('labNext').onclick=()=>jump(true)
  el('orbit').onclick=()=>stage.home()
  el('overhead').onclick=()=>stage.home(true)
  el('openLab').onclick=async()=>{
    dialog.showModal()
    manual=false
    signature=null
    sync()
    select()
    cancelAnimationFrame(raf)
    raf=requestAnimationFrame(loop)
    if (recording || loading) return
    loading=true
    try {
      const response=await fetch('/api/replay')
      const json=response.ok && await response.json()
      if (json?.frames?.length && Array.isArray(json.events)) {
        recording=json
        if (recording.combined?.frames?.length) {
          files.set('file/combined',{name:'Combined',...recording.combined,events:recording.events})
        }
        files.set('file',recording)
        let index=0
        for (const angle of recording.angles ?? []) {
          if (angle?.frames?.length) files.set('file/'+(++index),{...angle,events:recording.events})
        }
        fileEnd=Math.max(...[...files.values()].map(file=>file.frames.at(-1).t))
      }
    } catch { /* Live tracking is independent of the optional recording. */ }
    finally { loading=false }
    if (dialog.open) {
      sync()
      if (recording && location.hash==='#replay' && !manual) {
        source.value=files.has('file/combined') ? 'file/combined' : 'file'
        select()
      }
    }
  }
  dialog.addEventListener('close',()=>{
    cancelAnimationFrame(raf)
    frozen=snapshot=painted=active=currentEvent=key=motion=null
  })
  return function recordingState(on) {
    collecting=on
    if (on) {
      replays.clear()
      takeStart=Math.round(performance.now())
      takeEvents=[]
    } else takeEnd=Math.round(performance.now())
    signature=null
  }
}
