import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { encodeTracking, TrackingLink } from '../public/tracking-wire.js'
import { telemetry } from '../public/framing.js'

const stamp = {width:1280,height:720,capturedAt:1797512345678.125,epoch:295}
const frame = {type:'frame',...stamp,
  result:{x:.12678,y:.625,r:.022,confidence:.93878,hit:true,hitTime:stamp.capturedAt-67.125},
  stats:{wasm:true,frameMs:12.25,poseMs:34.5,fps:29.625,poseFps:8}}
const pose = {type:'pose',...stamp,players:[
  {id:-5,shirt:[20,30,237],appearance:{shirt:[1,2,3],pants:[111,0,10],shoes:[34,230,220],
    longSleeves:false,longPants:true,build:.884,height:1.034},
    landmarks:Array.from({length:33},(_,i)=>({x:i/100,y:.7892,visibility:.9432,z:(i-16)/1000}))},
  {id:540,shirt:null,landmarks:Array(33).fill({x:.25,y:.75,visibility:1})}]}
const sample = {...frame,result:{...frame.result,hit:false,hitTime:null},stats:undefined}
const peer = {type:'peer',connected:true,binary:1,transport:{hash:Array(32).fill(7),ticket:'ticket'}}
const socket = () => ({bufferedAmount:0, sent:[], send(data){ this.sent.push(data) }})

test('J1 phone output matches the fixtures decoded by Rust', () => {
  const fixture = JSON.parse(readFileSync(new URL('./fixtures/tracking-wire.json',import.meta.url)))
  for (const packet of [frame,pose]) {
    const data = encodeTracking(packet)
    assert.equal(Buffer.from(data).toString('base64'),fixture[packet.type])
    assert.ok(data.byteLength < JSON.stringify(packet).length / (packet.type === 'frame' ? 2 : 4))
  }
  assert.equal(encodeTracking({...sample,result:null}).byteLength,20)
  assert.equal(encodeTracking(sample).byteLength,52)
  assert.equal(encodeTracking({...pose,players:Array(6).fill(pose.players[0])}).byteLength,1748)
  assert.equal(encodeTracking({...pose,players:Array(7).fill(pose.players[0])}),null)
})

test('only an opted-in relay receives timing on stats frames, sampled at the current send', t => {
  const link = new TrackingLink(), ws = socket()
  let now = 1500
  t.mock.method(performance,'now',() => now)
  const capture = {time:1440.75,captureTimeAvailable:true}
  const legacy = encodeTracking(frame)
  link.handle({...peer,transport:null})
  link.send(ws,frame,capture)
  assert.deepEqual(ws.sent.pop(),legacy)
  link.handle({...peer,transport:null,timing:1})
  link.send(ws,frame,capture)
  const timed = ws.sent.pop()
  assert.equal(timed.length,legacy.length+8)
  assert.equal(timed[3],legacy[3] | 32 | 64)
  assert.deepEqual(timed.slice(4,legacy.length),legacy.slice(4))
  assert.equal(new DataView(timed.buffer).getFloat64(legacy.length,true),59.25)
  now += 30
  link.send(ws,{...frame,result:null},{time:1527.5,captureTimeAvailable:false})
  const fallback = ws.sent.pop()
  assert.equal(fallback[3],8 | 16 | 32)
  assert.equal(new DataView(fallback.buffer).getFloat64(52,true),2.5)
  for (const packet of [sample,pose]) {
    link.send(ws,packet,capture)
    assert.deepEqual(ws.sent.pop(),encodeTracking(packet))
  }
  for (const time of [NaN,now+1,now-11000]) {
    link.send(ws,frame,{...capture,time})
    assert.deepEqual(ws.sent.pop(),legacy)
  }
  link.handle({...peer,transport:null})
  link.send(ws,frame,capture)
  assert.deepEqual(ws.sent.pop(),legacy)
  link.handle({type:'peer',connected:true,timing:1})
  link.send(ws,frame,capture)
  assert.deepEqual(JSON.parse(ws.sent.pop()),frame)
})

test('smoothed camera copy is negotiated independently on stats frames only', t => {
  const link = new TrackingLink(), ws = socket()
  t.mock.method(performance,'now',() => 100)
  const capture = {time:49,captureTimeAvailable:true}
  const stats = telemetry({engine:'Rust/Wasm',frameMs:40.45,computeMs:4.2},{ms:125,fps:6},22)
  assert.equal(stats.readbackMs,36.3)
  const packet = {...frame,stats}
  const base = encodeTracking(packet)
  for (const timing of [0,1]) {
    link.handle({...peer,transport:null,timing,readback:1})
    link.send(ws,packet,capture)
    const data = ws.sent.pop()
    assert.equal(data.length,base.length+8+8*timing)
    assert.equal(data[3],base[3] | 128 | (timing ? 96 : 0))
    const view = new DataView(data.buffer)
    if (timing) assert.equal(view.getFloat64(base.length,true),51)
    assert.equal(view.getFloat64(data.length-8,true),36.3)
    for (const legacy of [sample,pose,frame]) {
      link.send(ws,legacy,capture)
      assert.deepEqual(ws.sent.pop(),encodeTracking(legacy,timing && capture))
    }
    link.handle({...peer,transport:null,timing})
    link.send(ws,packet,capture)
    assert.deepEqual(ws.sent.pop(),encodeTracking(packet,timing && capture))
  }
  link.handle({type:'peer',connected:true,readback:1})
  link.send(ws,packet,capture)
  assert.equal(JSON.parse(ws.sent.pop()).stats.readbackMs,undefined)
})

test('old relays receive JSON, binary relays preserve hits when routine samples back up', () => {
  const link = new TrackingLink(), ws = socket()
  link.handle({type:'peer',connected:true})
  assert.ok(link.send(ws,pose))
  assert.deepEqual(JSON.parse(ws.sent[0]),pose)
  link.handle({...peer,transport:null})
  ws.bufferedAmount = 3000
  assert.equal(link.send(ws,pose),false)
  assert.equal(link.send(ws,sample),false)
  assert.equal(link.send(ws,frame),true)
  assert.deepEqual(ws.sent[1],encodeTracking(frame))
  ws.bufferedAmount = 65536
  assert.equal(link.send(ws,frame),false)
})

async function mockTransport(t,settings=peer) {
  const old = {location:globalThis.location,WebTransport:globalThis.WebTransport}
  t.after(() => Object.assign(globalThis,old))
  t.mock.timers.enable({apis:['setTimeout']})
  const packets = []
  let transport
  globalThis.location = {origin:'https://127.0.0.1:4180'}
  globalThis.WebTransport = class {
    constructor(url,options) {
      transport = this
      this.url = url
      this.options = options
      this.datagrams = {maxDatagramSize:1180,writable:{getWriter:() => ({
        closed:this.closed, write:async data=>packets.push(data)
      })}}
    }
    ready = Promise.resolve()
    closed = new Promise(resolve=>{ this.close = resolve })
  }
  const link = new TrackingLink()
  link.handle(settings)
  await Promise.resolve()
  return {link,packets,transport,ws:socket()}
}

test('confirmed QUIC uses the same negotiated age as the reliable path', async t => {
  const {link,packets,transport,ws} = await mockTransport(t,{...peer,timing:1})
  assert.equal(transport.options.congestionControl,'low-latency')
  link.handle({type:'datagramAck'})
  t.mock.method(performance,'now',() => 2080)
  const packet = {...sample,stats:frame.stats}
  const capture = {time:2033,captureTimeAvailable:true}
  link.send(ws,packet,capture)
  assert.equal(ws.sent.length,0)
  assert.deepEqual(packets.at(-1),encodeTracking(packet,capture))
  assert.equal(new DataView(packets.at(-1).buffer).getFloat64(84,true),47)
  link.close()
})

test('probe before QUIC, reliable hits in order, oversized poses and lost UDP fall back to WSS', async t => {
  const {link,packets,ws} = await mockTransport(t)
  assert.deepEqual(packets,[Uint8Array.of(0)])
  link.send(ws,sample)
  assert.equal(ws.sent.length,1)
  link.handle({type:'datagramAck'})
  link.send(ws,sample)
  link.send(ws,frame)
  link.send(ws,sample)
  link.handle({type:'hitSeen',capturedAt:stamp.capturedAt-88})
  link.send(ws,sample)
  link.handle({type:'hitSeen',capturedAt:stamp.capturedAt})
  link.send(ws,sample)
  await Promise.resolve()
  const crowd = {...pose,players:Array(5).fill(pose.players[0])}
  link.send(ws,crowd)
  assert.deepEqual(ws.sent,[sample,frame,sample,sample,crowd].map(encodeTracking))
  assert.deepEqual(packets.slice(1),[sample,sample].map(encodeTracking))
  t.mock.timers.tick(1300)
  assert.equal(link.datagrams,false)
  link.send(ws,pose)
  assert.deepEqual(ws.sent.at(-1),encodeTracking(pose))
})

test('an unconfirmed transport and late traffic from an old pairing cannot take over', async t => {
  const {link,packets,ws} = await mockTransport(t)
  t.mock.timers.tick(3100)
  link.handle({type:'datagramAck'})
  assert.equal(link.datagrams,false)
  link.handle(peer)
  await Promise.resolve()
  link.handle({type:'datagramAck'})
  assert.equal(link.datagrams,true)
  link.handle({...peer,connected:false})
  link.handle({type:'datagramAck'})
  assert.equal(link.datagrams,false)
  link.send(ws,sample)
  assert.equal(ws.sent.length,1)
  assert.equal(packets.length,2)
})
