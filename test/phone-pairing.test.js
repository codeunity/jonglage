import test from 'node:test'
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import { phoneLink } from '../public/phone-link.js'

const id = 'a'.repeat(32)
const other = 'b'.repeat(32)
const reply = (status,headers={}) => new Response(null,{status,headers})
const unpaired = () => reply(401,{'X-Jonglage-Pairing':'request'})
const next = () => new Promise(resolve => setImmediate(resolve))

function setup(t,respond) {
  function global(name,value) {
    const old = Object.getOwnPropertyDescriptor(globalThis,name)
    Object.defineProperty(globalThis,name,{value,configurable:true})
    t.after(() => old ? Object.defineProperty(globalThis,name,old) : delete globalThis[name])
  }
  const store = new Map([['jonglage.camera',id]])
  const calls = []
  global('localStorage',{getItem:k => store.get(k),setItem:(k,v) => store.set(k,v)})
  global('fetch',async (url,options) => {
    if (url instanceof URL) return reply(404) // optional detector
    assert.equal(options.method,'POST')
    assert.equal(options.credentials,'same-origin')
    assert.equal(options.referrerPolicy,'same-origin')
    calls.push({url,auth:options.headers.Authorization})
    return respond(calls.at(-1),options)
  })
  const controller = new AbortController()
  return {calls,store,global,controller,check:opts => phoneLink({...opts,signal:controller.signal})}
}

test('returning shortcuts use the existing cookie even when the bookmarked invitation expired',async t => {
  const {check,calls} = setup(t,({auth}) => auth ? unpaired() : reply(204))
  assert.deepEqual(await check({invite:'old'}),{state:'ready',id})
  assert.deepEqual(await check(),{state:'ready',id})
  assert.equal(calls.length,3)
  assert.ok(calls.every(c => c.url === '/api/device?id='+id))
  assert.deepEqual(calls.map(c => c.auth),['Bearer old',undefined,undefined])
})

test('verified cookie restores a missing camera id even when storage is disabled',async t => {
  const {store,global,check} = setup(t,({url}) => url === '/api/device'
    ? reply(204,{'X-Jonglage-Camera':other}) : unpaired())
  store.clear()
  assert.deepEqual(await check(),{state:'ready',id:other})
  assert.equal(store.get('jonglage.camera'),other)
  global('localStorage',{getItem(){throw Error()},setItem(){throw Error()}})
  assert.deepEqual(await check(),{state:'ready',id:other})
})

test('network failures, a forbidden POST and a timeout are retryable, never a request to rescan',async t => {
  t.mock.timers.enable({apis:['setTimeout']})
  let n = 0
  const {check} = setup(t,(_,options) => {
    if (++n === 1) throw Error()
    if (n === 2) return reply(403)
    if (n === 3) return new Promise((ok,fail) => options.signal.addEventListener('abort',fail))
    return reply(204)
  })
  assert.equal((await check()).state,'retry')
  assert.equal((await check()).state,'retry')
  const waiting = check()
  t.mock.timers.tick(4501)
  assert.equal((await waiting).state,'retry')
  assert.deepEqual(await check(),{state:'ready',id})
})

test('an unrecognized shortcut asks only on a tap, keeps one id and request secret, then checks the cookie',async t => {
  t.mock.timers.enable({apis:['setTimeout']})
  let count = 0
  const {calls,check,store} = setup(t,({auth}) => {
    if (!auth) return count < 2 ? unpaired() : reply(204)
    return ++count === 1 ? reply(202) : reply(204,{'X-Jonglage-Session':'short-lived'})
  })
  store.clear()
  assert.equal((await check()).state,'join')
  assert.ok(calls.every(c => !c.auth))
  const pending = check({join:true})
  await next()
  t.mock.timers.tick(1500)
  const result = await pending
  assert.deepEqual(result,{state:'ready',id:store.get('jonglage.camera')})
  assert.match(calls[2].auth,/^Request [a-f0-9]{32}$/)
  assert.deepEqual(calls[2],calls[3])
  assert.equal(calls[2].url,'/api/device?id='+result.id)
  assert.equal(calls[4].auth,undefined)
  assert.deepEqual([...store.keys()],['jonglage.camera'])
})

test('cancel removes the same laptop request and stops polling',async t => {
  t.mock.timers.enable({apis:['setTimeout']})
  const {calls,check,controller} = setup(t,() => reply(202))
  const pending = check({join:true})
  await next()
  controller.abort()
  t.mock.timers.tick(1500)
  await pending
  assert.equal(calls.length,2)
  assert.equal(calls[1].auth,calls[0].auth.replace('Request ','Cancel '))
  assert.equal(calls[1].url,calls[0].url)
})

test('rejection and busy responses stay actionable, cookie-blocked sessions keep access only in memory',async t => {
  let decision = 403
  const {check,store} = setup(t,({auth}) => auth ? reply(decision,{'X-Jonglage-Session':'session'}) : unpaired())
  assert.equal((await check({join:true})).state,'join')
  decision = 429
  assert.equal((await check({join:true})).state,'join')
  decision = 204
  assert.deepEqual(await check({join:true}),{state:'ready',id,token:'session'})
  assert.deepEqual(await check({invite:'qr'}),{state:'ready',id,token:'qr'})
  assert.deepEqual([...store.values()],[id])
})

function phonePage(global,getUserMedia) {
  const elements = new Map()
  function element(selector) {
    if (!elements.has(selector)) elements.set(selector,Object.assign(new EventTarget(), {
      hidden:false, textContent:'', classList:{toggle(){},remove(){},add(){}},
      getContext() { return {canvas:this} }
    }))
    return elements.get(selector)
  }
  global('document',Object.assign(new EventTarget(),{querySelector:element,createElement:()=>element(Symbol())}))
  global('window',new EventTarget())
  global('screen',{})
  global('ResizeObserver',class {observe(){}})
  global('location',new URL('https://localhost/phone.html'))
  global('history',{replaceState(){location.hash=''}})
  global('navigator',{mediaDevices:{getUserMedia}})
  return element
}

test('an open shortcut notices a fresh QR fragment and Start responds even with a stalled camera permission prompt',async t => {
  const html = await readFile(new URL('../public/phone.html',import.meta.url),'utf8')
  assert.doesNotMatch(html,/unpair|forget/i)
  assert.match(html,/id="toggle"[^>]+disabled>Loading/)
  let paired = false, prompts = 0
  const {global} = setup(t,({auth}) => {
    if (auth === 'Bearer fresh') paired = true
    return paired ? reply(204) : unpaired()
  })
  const element = phonePage(global,() => {prompts++;return new Promise(()=>{})})
  await import('../public/phone.js')
  await next()
  const toggle = element('#toggle')
  assert.equal(toggle.textContent,'Connect to laptop')
  location.hash = 'fresh'
  window.dispatchEvent(new Event('hashchange'))
  await next()
  assert.equal(location.hash,'')
  assert.equal(toggle.disabled,false)
  assert.equal(toggle.textContent,'Start camera')
  assert.equal(prompts,0)
  toggle.dispatchEvent(new Event('click'))
  assert.equal(prompts,1)
  assert.equal(toggle.textContent,'Cancel')
  assert.match(element('#connection').textContent,/Opening/)
  toggle.dispatchEvent(new Event('click'))
  await next()
  assert.equal(toggle.textContent,'Start camera')
  assert.equal(toggle.disabled,false)
})

for (const flow of ['legacy cookie','laptop approval']) {
  test(flow + ' reconnects control and preview after a laptop restart without reopening the camera',async t => {
    t.mock.timers.enable({apis:['setTimeout','setInterval']})
    let paired = flow === 'legacy cookie', prompts = 0
    const {global,calls} = setup(t,({auth}) => {
      if (auth?.startsWith('Request ')) {
        paired = true
        return reply(204,{'X-Jonglage-Session':'fallback-only'})
      }
      return paired ? reply(204,{'X-Jonglage-Camera':id}) : unpaired()
    })
    const track = {readyState:'live',stop(){ this.readyState = 'ended' }}
    const element = phonePage(global,async () => {
      prompts++
      return {getTracks:() => [track],getVideoTracks:() => [track]}
    })
    Object.assign(element('video'),{play:async () => {},requestVideoFrameCallback:()=>1,cancelVideoFrameCallback(){}})
    const sockets = []
    global('WebSocket',class {
      static OPEN = 1
      constructor(url) { this.url = url.href; sockets.push(this) }
      connect() {
        this.readyState = 1
        this.onopen()
        this.onmessage({data:JSON.stringify({type:'peer',connected:true,name:'Phone 1',binary:1})})
      }
      send() {}
      close() { this.readyState = 3 }
    })
    await import('../public/phone.js?restart='+encodeURIComponent(flow))
    await next()
    const toggle = element('#toggle')
    if (!paired) {
      assert.equal(toggle.textContent,'Connect to laptop')
      toggle.dispatchEvent(new Event('click'))
      await next()
    }
    assert.equal(toggle.textContent,'Start camera')
    assert.equal(prompts,0)
    toggle.dispatchEvent(new Event('click'))
    await next()
    sockets[0].connect()
    assert.equal(sockets.length,2)
    sockets[0].onclose({code:1006})
    assert.equal(sockets[1].readyState,3)
    assert.match(element('#connection').textContent,/Reconnecting/)
    t.mock.timers.tick(1800)
    sockets[2].connect()
    assert.equal(sockets.length,4)
    assert.equal(sockets[2].url,'wss://localhost/ws?id='+id)
    assert.equal(sockets[3].url,sockets[2].url+'&preview=1')
    assert.equal(prompts,1)
    assert.equal(track.readyState,'live')
    assert.equal(calls.filter(c=>c.auth).length,flow === 'legacy cookie' ? 0 : 1)
    sockets[2].onclose({code:1006})
    toggle.dispatchEvent(new Event('click'))
    t.mock.timers.tick(5000)
    assert.equal(track.readyState,'ended')
    assert.equal(sockets.length,4,'Stop must also cancel delayed reconnects')
  })
}

test('only an opted-in paired laptop can request one calibration still per capture',async t=>{
  t.mock.timers.enable({apis:['setTimeout','setInterval']})
  const {global} = setup(t,()=>reply(204))
  const track = {readyState:'live',stop(){this.readyState='ended'},getSettings:()=>({deviceId:'rear'})}
  const element = phonePage(global,async()=>({getTracks:()=>[track],getVideoTracks:()=>[track]}))
  Object.assign(element('video'),{play:async()=>{},requestVideoFrameCallback:()=>1,cancelVideoFrameCallback(){},
    videoWidth:1280,videoHeight:720,style:{},readyState:4})
  Object.assign(element('#preview'),{clientWidth:320,clientHeight:180})
  const packets=[],sockets=[]
  const packet = type=>new Promise(resolve=>{
    wait.set(type,resolve)
  })
  const wait = new Map()
  global('WebSocket',class {
    static OPEN = 1
    readyState=1
    constructor(url) { this.url=url.href; sockets.push(this) }
    send(json) {
      const data=JSON.parse(json)
      packets.push(data)
      wait.get(data.type)?.(data)
    }
    close() {this.readyState=3}
    receive(data) { this.onmessage({data:JSON.stringify(data)}) }
  })
  await import('../public/phone.js?calibration')
  await next()
  document.createElement=()=>({
    getContext:()=>({translate(){},scale(){},rotate(){},drawImage(){}}),
    toBlob(fn) {fn({type:'image/jpeg',size:128})}
  })
  global('FileReader',class {
    readAsDataURL() {this.result='data:image/jpeg;base64,/9j/AA==';this.onload()}
  })
  const toggle=element('#toggle')
  toggle.dispatchEvent(new Event('click'))
  await next()
  const ws=sockets[0], connected={type:'peer',connected:true,name:'Phone 1',binary:1}
  ws.onopen()
  ws.receive(connected)
  ws.receive({type:'calibrate',request:1})
  assert.ok(!packets.some(({type})=>type==='profile' || type==='calibration'))
  const profile=packet('profile')
  ws.receive({...connected,calibration:1})
  const {lens}=await profile
  const still=packet('calibration')
  ws.receive({type:'calibrate',request:2})
  assert.deepEqual(await still,{type:'calibration',request:2,lens,width:1280,height:720,jpeg:'/9j/AA=='})
  ws.receive({type:'calibrate',request:2})
  ws.receive({...connected,connected:false})
  ws.receive({type:'calibrate',request:3})
  toggle.dispatchEvent(new Event('click'))
  assert.equal(packets.filter(p=>p.type==='calibration').length,1)
  assert.equal(track.readyState,'ended')
})
