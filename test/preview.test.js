import test from 'node:test'
import assert from 'node:assert/strict'
import { Preview, previewFrame, previewInfo } from '../public/preview.js'

test('phone sends ready-to-send JPEG bytes with the original capture metadata',async()=>{
  const jpeg = Uint8Array.of(255,216,255,224,0,2,255,217)
  const frame = previewFrame(jpeg,3,1234567.25,{x:.125,y:.375,r:.03})
  assert.ok(frame instanceof Uint8Array)
  assert.deepEqual(frame.slice(28),jpeg.slice(2))
  const info = await previewInfo(new Blob([frame]))
  assert.equal(info.epoch,3)
  assert.equal(info.capturedAt,1234567.25)
  assert.ok(Math.abs(info.ball.r-.03)<1/65535)
  assert.equal((await previewInfo(new Blob([previewFrame(jpeg,4,0,null)]))).ball,null)
})

test('an open but stalled preview recovers without replacing the tracking connection',t=>{
  const original=globalThis.WebSocket
  t.after(()=>{globalThis.WebSocket=original})
  globalThis.WebSocket=class {
    static OPEN=1
    static CONNECTING=0
    readyState=1
    constructor(url){this.url=url.href}
    close(){this.readyState=3}
  }
  const tracking=new WebSocket(new URL('ws://localhost/ws'))
  const received=[]
  const preview=new Preview(msg=>received.push(msg))
  preview.open(tracking,'phone1')
  const first=preview.socket
  first.onmessage({data:'live'})
  preview.check(preview.activity+1500)
  assert.equal(preview.socket,first)
  preview.check(preview.activity+3500)
  assert.notEqual(preview.socket,first)
  assert.equal(first.readyState,3)
  first.onmessage({data:'late'})
  preview.socket.onmessage({data:'recovered'})
  assert.deepEqual(received,['live','recovered'])
  assert.equal(tracking.readyState,1)
  preview.close()
  preview.check(performance.now()+6000)
  assert.equal(preview.socket,null)
})

test('paired preview reuses the cookie origin without putting credentials in the URL',t=>{
  const original=globalThis.WebSocket
  t.after(()=>{globalThis.WebSocket=original})
  globalThis.WebSocket=class {
    static OPEN=1
    readyState=1
    constructor(url){this.url=url.href}
    close(){this.readyState=3}
  }
  const id='0123456789abcdef0123456789abcdef'
  const endpoint='wss://127.0.0.1:4174/ws?id='+id
  const preview=new Preview()
  for (const suffix of ['', '&token=current-invite']) {
    const tracking=new WebSocket(new URL(endpoint+suffix))
    preview.open(tracking,id)
    assert.equal(preview.socket.url,endpoint+suffix+'&preview=1')
    preview.close()
  }
})
