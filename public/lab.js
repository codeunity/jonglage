import { Room, Timeline, frameIndex } from './space.js'
import { LiveMotion, replaySample, reviewFrames } from './playback.js'
import { Stage } from './scene.js'
import { readSetting, writeSetting } from './settings.js'
import { minimumPairs } from './ball-geometry.js'

const el = id => document.getElementById(id)
const labels = {ball:'Ball',touch:'Touch',floor:'Floor',hand:'Hand',ceiling:'Ceiling',face:'Face',groin:'Groin'}
const actions = {count:'Point',repeat:'Same player',unknown:'Unclear touch',ignored:'No call',
  floor:'Drop',hand:'Hand touch',ceiling:'Ceiling',retrieved:'Ball picked up',lost:'Ball out of view'}
const pct = n => Math.round(n*100)+'%'
const time = t => (t/1000).toFixed(1)+' s'
const set = (id,text) => { if (el(id).textContent !== text) el(id).textContent = text }

const calibrationHints={
  waiting:'show the ball in both views',
  brief:'keep passing for a few seconds',
  narrow:'vary the height and direction',
  geometry:'try a wider side angle',
  mismatch:'check for obstructions',
  confirming:'checking another pass',
  relearning:'rechecking camera position'
}

export function calibrationHint({name,state,pairs}) {
  const detail=state==='collecting' ? pairs+'/'+minimumPairs+' shared sightings' :
    calibrationHints[state] ?? 'learning from the ball'
  return name+' · '+detail
}

// Count each shared decision once even when several cameras recorded it.
// Measure coverage on scene frames, never on repeated browser paints.
export function trackingQuality(frames,events) {
  const first=frames[0]?.t,end=frames.at(-1)?.t
  let measured=0,estimated=0,fresh=0,points=0,repeats=0,unclear=0
  for (const f of frames) {
    if (f.ball) {
      if (f.ballEstimated) estimated++
      else measured++
    }
    for (const p of f.players) if (!p.faded) fresh++
  }
  for (const e of events) {
    if (!frames.length || e.time<first || e.time>end) continue
    if (e.kind==='count') points++
    if (e.kind==='repeat') repeats++
    if (e.kind==='unknown') unclear++
  }
  return {measured,estimated,missing:frames.length-measured-estimated,
    players:fresh/(frames.length || 1),points,repeats,unclear}
}

// Even a mistyped recording number should stay in review mode. Opening
// the camera connection here would disconnect a live game in another tab.
export const isReplayLink = hash => /^#replay(?:\/|$)/.test(hash)

// #replay/1 is the first saved session. The last optional segment is in seconds.
// The first entry for a session is its combined view, or its only camera.
export function replayTarget(files,hash) {
  const match=/^#replay(?:\/([1-9]\d*)(?:\/(\d+(?:\.\d+)?))?)?\/?$/.exec(hash)
  if (!match) return null
  const number=Number(match[1] ?? 1)
  const at=match[2]===undefined ? null : Math.round(Number(match[2])*1000)
  if (at!==null && !Number.isSafeInteger(at)) return null
  for (const [id,{session}] of files) {
    if (session.number===number) return {id,at:at===null ? null : Math.min(at,session.end)}
  }
  return null
}

// Only confirmed outcomes contribute to the empirical rate. Keep separate
// totals for each call and let a reviewer correct a previous rating.
export function review(totals,kind,old,right) {
  const count = totals[kind] ??= {right:0,n:0}
  if (old == null) count.n++
  count.right += Number(right)-Number(old ?? false)
  return count
}

// Angles in the same session share decisions, seek bounds and ratings.
// Each older session gets its own timeline starting at zero.
export function replayFiles(recording) {
  const files=new Map()
  for (const [i,file] of [recording,...(recording.archive ?? [])].entries()) {
    if (!file?.frames?.length || !Array.isArray(file.events)) continue
    const id=i ? 'file/archive'+i : 'file'
    const cameras=[file,...(file.angles ?? []).filter(a=>a?.frames?.length)]
    const combined=file.combined?.frames?.length && file.combined
    const end=Math.max(combined ? combined.frames.at(-1).t : 0,...cameras.map(a=>a.frames.at(-1).t))
    const label=file.name?.replace(/ · Laptop$/,'') || 'Recording '+(i+1)
    const session={number:i+1,name:file.name,label,end,count:cameras.length}
    const add=(suffix,angle)=>files.set(id+suffix,{...angle,events:file.events,session})
    if (combined) add('/combined',{name:'Combined',...combined})
    cameras.forEach((angle,j)=>add(j ? '/'+j : '',j ? {roomPose:null,...angle} : angle))
  }
  return files
}

export function setupLab(ref) {
  const dialog=el('lab'), source=el('labSource'), range=el('scrub')
  const sessions=el('labSessions'), notice=el('labNotice')
  const stage=new Stage(el('space'))
  const roomButton=el('labRoom')
  roomButton.onclick=()=>{
    stage.office=!stage.office
    stage.dirty=true
    roomButton.setAttribute('aria-pressed',String(stage.office))
  }
  const meters = Object.entries(labels).map(([name,label]) => {
    const row=document.createElement('div')
    row.className='meter'
    row.innerHTML=label+'<div><span></span></div><b>—</b>'
    el('meters').append(row)
    return {name,bar:row.querySelector('span'),number:row.querySelector('b')}
  })
  let totals={}, recording, loading, archiveAvailable, paused, snapshot, frozen, active, key, position=0, follow=true
  let raf, previous, painted, signature, currentEvent, motion, motionLog, statusAt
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
  let files = new Map()
  const liveView = id => id==='combined' ? ref.combined : ref.views.get(id)
  let collecting=false, takeStart, takeEnd, takeEvents, manual=false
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
    take.frames.push(take.log && take.log!==view.log ? {...frame,cut:true} : frame)
    take.log=view.log
    if (frame.ball && !frame.ballEstimated) take.hits++
  }

  // This ring buffer lives only in this tab. The renderer sleeps while closed.
  function captureView(view) {
    if (!view.room || view.room.aspect!==view.aspect || view.roomEpoch!==view.epoch) {
      view.room=new Room(view.aspect)
      view.roomEpoch=view.epoch
      view.log=new Timeline()
    }
    const t=view.frameTime
    if (t-(view.log.frames.at(-1)?.t ?? -Infinity)<25) return
    const frame=view.room.step(t,view.poses.at(-1),view.sample)
    // Keep an individual phone's floor transform with the frame. Replaying a
    // previous camera placement must not use the current live calibration.
    if (view.id!=='laptop') {
      const cam=ref.combined?.cameras?.get(view)
      const fit=ref.combined?.primary?.id==='laptop' && cam?.log===view.log && cam.fit
      if (fit!==view.roomFit) {
        view.roomFit=fit
        view.roomPose=fit ? {x:fit.tx,z:fit.tz,yaw:Math.atan2(fit.sin,fit.cos),scale:fit.scale} : null
      }
      frame.roomPose=view.roomPose ?? null
    }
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
  let lastStatus=-Infinity
  function capture() {
    const now=performance.now()
    const best=captureAll(now)
    if (now-lastStatus<100) return
    lastStatus=now
    set('ballSignal',best ? 'Ball '+pct(best) : '')
    if (dialog.open) sync()
  }
  // Sample the latest camera packet at least as often as a 30 Hz feed
  // while recording, even when the 3D dialog is closed.
  setInterval(capture,30)

  function sync() {
    const views=[...ref.views.values()]
    if (views.length>1 && ref.combined) views.unshift(ref.combined)
    const options=views.map(v=>[v.id,v.name+' · Live'])
    if (!views.length && !isReplayLink(location.hash)) options.push(['','No live cameras'])
    if (!collecting) {
      const combined=replays.get('take/combined')
      if (combined && replays.size>2) options.push(['take/combined',combined.name+' · Last recording'])
      for (const [id,take] of replays) {
        if (id!=='take/combined') options.push([id,take.name+' · Last recording'])
      }
    }
    for (const [id,file] of files) options.push([id,file.name+' · Replay'])
    if (archiveAvailable && !recording) options.push(['archive','Open saved replays…'])
    if (!options.length) options.push(['','No camera'])
    const next=JSON.stringify(options)
    if (next===signature && active===liveView(key)) return
    signature=next
    // Follow the best available live source until a user picks an angle.
    // A joining phone must not interrupt a paused review or an explicit choice.
    const available=options.some(([id])=>id===key)
    if (!available) manual=false
    const keep=available && (manual || !follow)
    // Keep angles grouped by recording. The short camera names fit a
    // phone screen while the date stays visible on the recording link.
    const menu=document.createDocumentFragment(), groups=new Map()
    for (const [id,name] of options) {
      const file=files.get(id)
      if (!file || sessions.children.length<2) {
        menu.append(new Option(name,id))
        continue
      }
      const {session}=file
      if (!groups.has(session)) {
        const group=document.createElement('optgroup')
        group.label=session.label
        groups.set(session,group)
        menu.append(group)
      }
      const prefix=session.label+' · '
      const camera=file.name?.startsWith(prefix) ? file.name.slice(prefix.length) : file.name
      groups.get(session).append(new Option(camera || 'Laptop',id))
    }
    source.replaceChildren(menu)
    source.value=keep ? key : options[0][0]
    if (key!==source.value || active!==liveView(key)) select()
  }

  function select() {
    const history=frozen?.angles.get(source.value)
    if (!history) frozen=null
    const changeAngle=!!history || (files.has(key) && files.get(key).session===files.get(source.value)?.session) ||
      (replays.has(key) && replays.has(source.value))
    key=source.value
    active=liveView(key)
    snapshot=history ?? files.get(key) ?? replays.get(key)
    if (snapshot) snapshot={...snapshot,frames:reviewFrames(snapshot.frames,snapshot.events)}
    follow=!snapshot
    if (!changeAngle) {
      paused=false
      position=replays.has(key) ? takeStart : 0
    }
    previous=performance.now()
    painted=null
    currentEvent=undefined
    motion=motionLog=null
    statusAt=-Infinity
    if (changeAngle) stage.dirty=true
    else stage.home()
    el('labLive').hidden=!!snapshot && !history
    el('labLive').disabled=follow
    const session=files.get(key)?.session
    notice.hidden=true
    sessions.hidden=!session || sessions.children.length<2
    for (const link of sessions.children) {
      if (link.hash==='#replay/'+session?.number) link.setAttribute('aria-current','true')
      else link.removeAttribute('aria-current')
    }
  }
  source.onchange=()=>{
    manual=true
    if (source.value==='archive') return loadReplays()
    const next=files.get(source.value)?.session
    if (next && files.get(key)?.session!==next && isReplayLink(location.hash)) {
      window.history.replaceState(null,'','#replay/'+next.number)
    }
    select()
  }

  function listSessions() {
    const unique=new Set([...files.values()].map(file=>file.session))
    sessions.replaceChildren()
    for (const {number,label,count,end} of unique) {
      const link=document.createElement('a'), detail=document.createElement('small')
      link.href='#replay/'+number
      link.textContent=label
      const seconds=Math.round(end/1000)
      const duration=Math.floor(seconds/60)+':'+String(seconds%60).padStart(2,'0')
      detail.textContent=count+(count===1 ? ' camera' : ' cameras')+' · '+duration
      link.append(detail)
      link.onclick=event=>{
        if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return
        event.preventDefault()
        if (isReplayLink(location.hash)) window.history.replaceState(null,'',link.hash)
        openRecording(link.hash)
      }
      sessions.append(link)
    }
  }

  function openRecording(hash) {
    const target=replayTarget(files,hash)
    if (target) {
      source.value=target.id
      select()
      paused=target.at!==null
      position=target.at ?? 0
    } else if (files.size || !isReplayLink(location.hash)) {
      if (files.has(key)) paused=true
      notice.textContent=files.size ? 'This recording is unavailable. Choose a saved recording.' :
        'No saved recordings are available on this laptop.'
      notice.hidden=false
    }
  }
  window.addEventListener('hashchange',()=>{
    if (dialog.open && recording && isReplayLink(location.hash)) openRecording(location.hash)
  })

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
    if (snapshot) snapshot={...snapshot,frames:reviewFrames(snapshot.frames,snapshot.events)}
    painted=null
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
  const eventKey = e => [files.has(key) ? 'file/'+files.get(key).session.name : sessionId,e.time,category(e)].join('/')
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
      const value=name==='ball' ? (frame?.ballEstimated ? null : frame?.ball?.[3]) : event?.scores?.[name]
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
    const {sources,aligned,estimated,primary,cameras,pending=[]}=info
    const partial=aligned<sources || sources<2
    const label=sources>1 ? aligned+' of '+sources+' cameras aligned' :
      sources ? 'One active camera' : 'Waiting for cameras'
    set('labAlignment',label)
    badge.classList.toggle('pending',partial || pending.length>0)
    const tracking='Faded players and a dashed ball ring mark estimates.'
    let tip='Blue rings show players seen by several cameras. '+tracking
    if (follow && (partial || pending.length)) {
      const missing=cameras?.length && cameras.length===aligned ? [...ref.views.values()]
        .filter(view=>!cameras.some(c=>c.name===view.name)).map(view=>view.name) : []
      const needsBall=pending.length ? pending.map(c=>c.name) : missing
      const target=needsBall.length===1 && primary ? primary+' and '+needsBall[0] : 'all cameras'
      tip=sources<2 ? 'Waiting for another view. Check the camera previews.' :
        'Keep the cameras still and move the ball within sight of '+target+'.'
    }
    set('labTip',tip)
    const calibrated=cameras?.filter(c=>c.calibration) ?? []
    if (calibrated.length || pending.length) {
      const details=calibrated.map(({name,calibration:{samples,offset}})=>
        name+' ('+samples+' pairs, '+(offset>0 ? '+' : '')+offset+' ms)')
      const fallback=cameras.filter(c=>c.name!==primary && !c.calibration)
      const state=calibrated.length ? 'Ball calibration with '+primary : 'Learning from the ball with '+primary
      if (fallback.length) details.push('Floor only for '+fallback.map(c=>c.name).join(', '))
      set('labStats',[(file ? 'Recomputed · ' : '')+state,...details,...pending.map(calibrationHint)].join(' · '))
      return true
    }
    if (sources>1 && frame.fusion.learning) {
      set('labStats',follow ? 'Learning camera angles from the ball. Pass in different directions where both views overlap.' :
        'No validated ball calibration at this moment. '+(aligned>1 ? 'Using floor alignment.' : 'Using the reference camera.'))
      return true
    }
    const reference=primary ? 'Aligned to '+primary+'. ' : ''
    const context=file ? 'Decisions were recomputed from the recording.' :
      take ? 'Last recording in this tab.' : 'Select an individual camera to check its view.'
    set('labStats',reference+(partial && follow && estimated ? tracking : context))
    return true
  }

  function bounds(log) {
    if (frozen) return frozen.bounds
    if (files.has(key)) return [0,files.get(key).session.end]
    if (replays.has(key)) return [takeStart,takeEnd]
    return [log?.frames[0]?.t ?? 0,log?.frames.at(-1)?.t ?? 0]
  }

  const quality=el('trackingQuality')
  const [observedBar,estimatedBar]=quality.querySelectorAll('i')
  let qualityLog,qualityAt=0
  function showQuality(log,now) {
    quality.hidden=!log?.frames.length
    if (quality.hidden || (log===qualityLog && (!follow || now-qualityAt<1000))) return
    qualityLog=log
    qualityAt=now
    const {frames,events}=log
    const n=frames.length
    const stats=trackingQuality(frames,events ?? [])
    const seen=pct(stats.measured/n),filled=pct(stats.estimated/n)
    observedBar.style.width=(100*stats.measured/n)+'%'
    estimatedBar.style.width=(100*stats.estimated/n)+'%'
    const duration=Math.round((frames.at(-1).t-frames[0].t)/1000)
    set('qualityPeriod',(follow ? 'Last '+duration+' s' : 'Replay')+' · '+seen+' measured')
    set('qualityBall','Ball · '+seen+' measured · '+filled+' estimated · '+pct(stats.missing/n)+' missing')
    set('qualityPlayers',stats.players.toFixed(1)+' players on average, excluding faded figures')
    set('qualityCalls','Calls · '+stats.points+' points · '+stats.repeats+' repeats · '+stats.unclear+' unclear')
  }

  function render(now) {
    const file=files.get(key)
    const take=replays.get(key)
    if (follow && active) {
      if (active===ref.combined) captureAll(performance.now())
      else if (now-active.frameTime<=450) captureView(active)
    }
    const waiting=follow && (!active || now-active.frameTime>950)
    const log=data(), history=log?.frames ?? []
    // Rotation or a new reference camera can replace the coordinate system
    // without changing the selected source's name.
    if (follow && (!motion || motionLog!==log)) {
      motionLog=log
      motion=new LiveMotion()
    }
    const [first,end]=bounds(log)
    const live=follow && motion.window(history,log?.events ?? [],now)
    const frames=live ? live.frames : history
    if (follow) position=live.t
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
    const shown=!frame ? null : follow ? motion.present(frames,index,position) :
      painted?.t===position ? painted : replaySample(frames,index,position)
    if (painted!==shown || stage.dirty) {
      const pose=shown?.fusion && shown.fusion.primary!=='Laptop' ? null :
        shown?.roomPose!==undefined ? shown.roomPose : file?.roomPose
      if (roomButton.disabled!==(pose===null)) {
        roomButton.disabled=pose===null
        roomButton.setAttribute('aria-pressed',String(stage.office && pose!==null))
        roomButton.title=pose===null ? 'The room needs alignment with the laptop' : 'Show the estimated office layout'
      }
      stage.draw(frame ? frames : [],index,shown,pose,file?.outfits)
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
    el('labPlay').disabled=range.disabled=history.length<2
    range.min=first
    range.max=end
    range.value=position
    set('labTime',time(Math.max(0,position-first)))
    set('labMode',follow ? 'Live' : paused ? 'Paused' : 'Replay')
    set('labSeen',frame ? frame.players.length+(frame.players.length===1 ? ' player' : ' players')+
      (frame.fusion?.estimated ? ' · '+frame.fusion.estimated+' estimated' : '')+
      (shown.ballEstimated && shown.ball ? ' · Ball estimated' : shown.triangulated && shown.ball ? ' · Triangulated' : shown.depthAdjusted ? ' · Depth adjusted' :
        shown.ball ? ' · Ball tracked' : ' · Ball out of view') : '')
    set('labMessage',frame ? '' : gap ? 'No frames from this angle at this time.' : loading ? 'Loading reconstruction…' :
      isReplayLink(location.hash) ? 'No saved recordings are available on this laptop.' :
      active ? 'Waiting for camera frames…' : 'Enable the laptop camera or add a phone to see live tracking.')
    set('depthNote',frame && !frame.anchored ? 'Floor uncertain · Drag to rotate' : 'Estimated depth · Drag to rotate')
    readings(shown,event)
    showQuality(waiting ? null : log,now)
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
      const count=file.session.count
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
  function loop(now) {
    if (!dialog.open) return
    render(now)
    raf=requestAnimationFrame(loop)
  }
  const resize=new ResizeObserver(()=>stage.dirty=true)
  resize.observe(el('space'))
  document.addEventListener('visibilitychange',()=>{
    // A replay should resume where it was when the browser suspended RAF.
    if (dialog.open) previous=performance.now()
  })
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
  async function loadReplays(checkOnly=false) {
    if (recording || loading) return
    loading=true
    try {
      // Parsing several minutes of joint data can stall a live frame.
      // On the host an absent recording is the four-byte JSON value null.
      const response=await fetch('/api/replay',{method:checkOnly ? 'HEAD' : 'GET'})
      if (checkOnly) {
        archiveAvailable=response.ok && response.headers.get('Content-Length')!=='4'
      } else {
        const json=response.ok && await response.json()
        if (json?.frames?.length && Array.isArray(json.events)) {
          recording=json
          files=replayFiles(recording)
          listSessions()
        }
      }
    } catch { /* Live tracking is independent of the optional recording. */ }
    finally { loading=false }
    if (dialog.open) {
      const direct=isReplayLink(location.hash) && !manual
      const open=source.value==='archive' || direct
      if (!checkOnly) archiveAvailable=false
      sync()
      if (open) openRecording(direct ? location.hash : '#replay')
    }
  }
  el('openLab').onclick=()=>{
    dialog.showModal()
    manual=false
    signature=null
    sync()
    select()
    cancelAnimationFrame(raf)
    raf=requestAnimationFrame(loop)
    loadReplays(!isReplayLink(location.hash) && ref.views.size>0)
  }
  dialog.addEventListener('close',()=>{
    cancelAnimationFrame(raf)
    frozen=snapshot=painted=active=currentEvent=key=motion=motionLog=qualityLog=null
  })
  return function recordingState(on) {
    if (collecting && !on) captureAll(performance.now())
    collecting=on
    if (on) {
      replays.clear()
      takeStart=Math.round(performance.now())
      takeEvents=[]
    } else {
      takeEnd=Math.round(performance.now())
      for (const take of replays.values()) delete take.log
    }
    signature=null
  }
}
