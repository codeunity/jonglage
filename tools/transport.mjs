// Compare equivalent application payloads. A log has the original detector
// timestamps, but no packet captures or JPEG bytes. Never infer QUIC speed
// from the difference in message sizes.
import { createReadStream } from 'node:fs'
import { createInterface } from 'node:readline'
import { basename } from 'node:path'
import { encodeTracking } from '../public/tracking-wire.js'

const files = process.argv.slice(2)
if (!files.length) throw Error('Provide at least one extracted .tracking.jsonl file.')
const total = {messages:0,jsonBytes:0,binaryBytes:0,maxBinaryBytes:0}
const sessions = []
for (const path of files) {
  const sources = new Map()
  for await (const line of createInterface({input:createReadStream(path),crlfDelay:Infinity})) {
    if (!line.trim()) continue
    const {type,camera,width,height,epoch,name,at,time,value} = JSON.parse(line)
    if (type === 'camera') {
      const prior = sources.get(camera) ?? {name,ages:[],poses:0,hits:0}
      sources.set(camera,{...prior,width,height,epoch})
      continue
    }
    const source = sources.get(camera)
    if (!source || (type !== 'ball' && type !== 'pose')) continue
    if (type === 'ball') {
      source.ages.push(at-time)
      source.hits += Number(!!value?.hit)
    } else source.poses++
    if (source.name === 'Laptop') continue
    const packet = {
      type:type === 'ball' ? 'frame' : 'pose',
      width:source.width,height:source.height,epoch:source.epoch,capturedAt:time,
      ...(type === 'ball' ? {result:value} : {players:value})
    }
    const bytes = Buffer.byteLength(JSON.stringify(packet))
    const binary = encodeTracking(packet)
    total.messages++
    total.jsonBytes += bytes
    total.binaryBytes += binary?.byteLength ?? bytes
    total.maxBinaryBytes = Math.max(total.maxBinaryBytes,binary?.byteLength ?? 0)
  }
  sessions.push({
    file:basename(path),
    cameras:Array.from(sources.values(),({name,ages,hits,poses}) => {
      ages.sort((a,b)=>a-b)
      const percentile = f => ages.length ? Math.round(ages[Math.floor(f*ages.length)]) : null
      return {name,frames:ages.length,poses,hits,medianAgeMs:percentile(.5),p95AgeMs:percentile(.95)}
    })
  })
}
const reductionPercent = total.jsonBytes ? Math.round((1-total.binaryBytes/total.jsonBytes)*1e4)/100 : null
console.log(JSON.stringify({sessions,phonePayload:{...total,reductionPercent}},null,2))
