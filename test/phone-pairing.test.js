import test from 'node:test'
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'

test('paired phone keeps removal behind a closed disclosure and explicit confirmation', async t => {
  const html = await readFile(new URL('../public/phone.html',import.meta.url),'utf8')
  assert.match(html, /<details id="paired" hidden>[^]*?<button id="forget"[^]*?<\/details>/)
  assert.match(html, /<form method="dialog"[^>]*>\s*<button id="keepPaired" autofocus>Cancel/)
  const elements = {}
  function element(selector) {
    return elements[selector] ??= Object.assign(new EventTarget(), {
      hidden:true, classList:{toggle(){},remove(){}},
      getContext() { return {canvas:this} },
      showModal() { this.open = true },
      close() { this.open = false }
    })
  }
  const document = Object.assign(new EventTarget(),{
    querySelector:element,createElement:() => element(Symbol())
  })
  const requests = []
  let removeStatus = 503
  const id = 'a'.repeat(32)
  const globals = {
    document, window:new EventTarget(), screen:{},
    ResizeObserver:class {observe(){}},
    location:new URL('https://localhost/phone.html'),
    navigator:{mediaDevices:{getUserMedia() {assert.fail('never start automatically')}}},
    localStorage:{getItem:k => k === 'jonglage.camera' ? id : null},
    fetch:async (url,options) => {
      if (url instanceof URL) return {ok:false} // detector loading
      requests.push({url,options})
      return {status:url.endsWith('&forget=1') ? removeStatus : 204}
    }
  }
  for (const [name,value] of Object.entries(globals)) {
    const old = Object.getOwnPropertyDescriptor(globalThis,name)
    Object.defineProperty(globalThis,name,{value,configurable:true})
    t.after(() => old ? Object.defineProperty(globalThis,name,old) : delete globalThis[name])
  }
  await import('../public/phone.js')
  assert.equal(element('#toggle').disabled,false)
  assert.equal(element('#paired').hidden,false)
  assert.equal(requests.length,1)
  assert.equal(requests[0].url,'/api/device?id='+id)
  element('#forget').onclick()
  assert.ok(element('#unpair').open)
  element('#unpair').close()
  await element('#confirmForget').onclick()
  assert.equal(requests.length,1)
  element('#forget').onclick()
  await element('#confirmForget').onclick()
  assert.equal(element('#unpairError').hidden,false)
  assert.ok(element('#unpair').open)
  assert.equal(element('#toggle').disabled,false)
  removeStatus = 204
  await Promise.all([element('#confirmForget').onclick(),element('#confirmForget').onclick()])
  assert.equal(requests.length,3)
  assert.equal(requests.at(-1).url,'/api/device?id='+id+'&forget=1')
  assert.equal(requests.at(-1).options.credentials,'same-origin')
  assert.equal(requests.at(-1).options.method,'POST')
  assert.equal(element('#unpair').open,false)
  assert.equal(element('#paired').hidden,true)
  assert.equal(element('#toggle').disabled,true)
  assert.match(element('#tip').textContent,/Scan/)
})
