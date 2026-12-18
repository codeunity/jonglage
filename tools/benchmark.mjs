// Run identical inputs through two copies of the browser modules, offline.
// See docs/tracking.md for data format, limitations and example commands.
import fs from 'node:fs'
import { createHash } from 'node:crypto'
import { parseArgs } from 'node:util'
import { createInterface } from 'node:readline'
import { resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import { playerMetrics } from './players.mjs'
import { touchMetrics, motionMetrics, holdout, contactMetrics, roundScores } from './metrics.mjs'

const {values:options,positionals:[file]}=parseArgs({
  options:{modules:{type:'string',default:'public'},labels:{type:'string'},out:{type:'string'}},
  allowPositionals:true
})
if (!file) throw new Error('node tools/benchmark.mjs TAKE.tracking.jsonl [--labels file] [--modules public] [--out file]')
const load=name=>import(pathToFileURL(resolve(options.modules,name+'.js')))
const {Referee}=await load('referee'),{setupFusion}=await load('fusion')
const {BallLoss}=await load('ball-loss')
const {Room,Timeline,frameIndex}=await load('space')
const {reviewFrames,replaySample,LiveMotion}=await load('playback')
const digest=s=>createHash('sha256').update(s).digest('hex')
const labels=options.labels && fs.readFileSync(options.labels,'utf8')
const stream=fs.createReadStream(file)
const input=createHash('sha256')
stream.on('data',chunk=>input.update(chunk))
const lines=createInterface({input:stream,crlfDelay:Infinity})[Symbol.asyncIterator]()
const start=JSON.parse((await lines.next()).value)
if (start.type!=='start' || start.version!==1) throw new Error('Expected Jonglage tracking log v1')
let now=start.at,lossAt=now
const loss=new BallLoss(),frames=[],arrivals=[],events=[],calls=[],views=new Map()
const ref=new Referee(({kind,time})=>{
  if (kind==='toss') loss.reset(time,true)
  calls.push({kind,time})
  if (['floor','hand','lost','retrieved'].includes(kind)) reset()
})
function reset() {
  ref.reset('waiting',now)
  loss.reset(now)
}
setupFusion(ref)
ref.onDetection=e=>events.push({...e,at:now})
ref.team=start.team
ref.reset(start.phase==='live' ? 'live' : 'waiting',now)
function tick() {
  now+=30
  const f=ref.captureCombined(now)
  if (f) { frames.push(f); arrivals.push(now) }
  ref.flush(now)
  if (now-lossAt>=250) {
    lossAt=now
    if (ref.phase==='live' && loss.update(ref.views,now)) ref.onEvent({kind:'lost',time:now})
  }
}
for await (const line of lines) {
  if (!line.trim()) continue
  const {at,type,camera,time,value,name,width,height,epoch,team,source}=JSON.parse(line)
  if (!Number.isFinite(at) || at-start.at>3600000) throw new Error('Invalid capture time')
  while (now+30<=at) tick()
  const v=views.get(camera)
  if (type==='camera') {
    const id=name==='Laptop' ? 'laptop' : 'mobile-'+camera
    const view=v ?? ref.add(id)
    views.set(camera,view)
    Object.assign(view,{name,id,room:new Room(width/height),log:new Timeline()})
    view.resize(width,height,epoch)
  }
  if (type==='mode') ref.team=team
  if (type==='roundReset' && !['lost','retrieved'].includes(source)) {
    calls.push({kind:'reset',time:at})
    reset()
  }
  if (type==='pose') v.pose(value,time)
  if (type==='scene') v.scene(value,time)
  if (type==='ball') {
    ref.observe(v.id,value,time)
    if (time>=start.at && time-(v.log.frames.at(-1)?.t ?? -Infinity)>=25)
      v.log.add(v.room.step(time,v.poses.at(-1),value))
  }
}
tick()
ref.flush(now+1000)
if (!frames.length) throw new Error('No combined camera frames')
const impacts=events.slice().sort((a,b)=>a.time-b.time)
const reviewed=reviewFrames(frames,impacts)
const sample=(frames,t)=>replaySample(frames,frameIndex(frames,t),t)
const replay=[],live=[],recent=[],pending=[],motion=new LiveMotion()
let i=0,j=0
for (let t=start.at;t<=now;t+=25) {
  while (arrivals[i]<=t) recent.push(frames[i++])
  while (events[j]?.at<=t) pending.push(events[j++])
  while (recent.length && recent[0].t<t-2000) recent.shift()
  while (pending.length && pending[0].time<t-2400) pending.shift()
  const shown=motion.window(recent,pending,t)
  const current=motion.present ? motion.present(shown.frames,frameIndex(shown.frames,shown.t),shown.t) :
    sample(shown.frames,shown.t)
  function read(f,time) {
    const ok=f && f.t<=time && time-f.t<200
    return {t,ball:ok ? f.ball : null,cut:!ok || f.cut}
  }
  replay.push(read(sample(reviewed,t),t))
  live.push({...read(current,shown.t),delay:current ? t-shown.t : null})
}
const counts=calls.filter(c=>c.kind==='count').map(c=>c.time-start.at)
const landings=calls.filter(c=>c.kind==='floor').map(c=>c.time-start.at)
const marked=labels && JSON.parse(labels)
if (marked && !marked.windows && !marked.landings) throw new Error('Provide touch or landing windows')
const report={
  version:1,input:input.digest('hex'),labels:labels ? digest(labels) : null,
  source:start.source ?? 'Tracking log',durationSec:Math.round((now-start.at)/1000),
  frames:frames.length,points:counts.length,
  rounds:roundScores(calls,start),
  landings:marked?.landings ? touchMetrics(landings,marked.landings) : null,
  touches:marked?.windows ? touchMetrics(counts,marked) : null,
  contacts:marked?.windows ? contactMetrics(marked.windows.flatMap(w=>w.points).map(p=>sample(reviewed,start.at+p*1000))) : null,
  replay:motionMetrics(replay),live:motionMetrics(live),holdout:holdout(frames,impacts,reviewFrames),
  players:playerMetrics(reviewed),
  measured:frames.filter(f=>f.ball && !f.ballEstimated).length,
  stereo:reviewed.filter(f=>f.triangulated && !f.ballEstimated).length
}
const json=JSON.stringify(report,null,2)
if (options.out) fs.writeFileSync(options.out,json+'\n')
console.log(json)
