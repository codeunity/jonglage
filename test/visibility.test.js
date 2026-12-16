import test from 'node:test'
import assert from 'node:assert/strict'
import { ViewCheck } from '../public/visibility.js'

const chair = { name:'chair', x:.58, y:.34, w:.41, h:.66, score:.42 }

test('a persistent foreground chair warns on the affected side and clears automatically', () => {
  const view = new ViewCheck()
  assert.equal(view.check([chair],[],0),'')
  assert.match(view.check([chair],[],600),/Chair on the right/)
  assert.match(view.check([],[],1200),/Chair/)
  assert.equal(view.check([],[],3900),'')
  assert.equal(view.check([chair],[],4500),'')
  view.reset()
  assert.equal(view.check([chair],[],5100),'')
})

test('ignore background furniture, fleeting obstructions and constantly changing positions', () => {
  const view = new ViewCheck()
  const back = { ...chair, y:.4, h:.16, w:.2 }
  for (const t of [0,600,1200,1800]) assert.equal(view.check([back],[],t),'')
  assert.equal(view.check([chair],[],2400),'')
  assert.equal(view.check([{ ...chair,x:0 }],[],3000),'')
  assert.equal(view.check([],[],3600),'')
})

test('missing legs persistently in a pose can warn even if object detection is unavailable', () => {
  const view = new ViewCheck()
  const points = Array(33).fill(null)
  points[11] = points[23] = {x:.5,y:.5}
  for (const t of [0,600]) assert.equal(view.check([],[{points}],t),'')
  assert.match(view.check([],[{points}],1200),/Legs out of view/)
  points[27] = {x:.5,y:.9}
  assert.equal(view.check([],[{points}],4800),'')
})

test('a blank feed prompts a lens check and a clear picture removes it', () => {
  const view = new ViewCheck()
  for (const t of [0,600]) assert.equal(view.check([],[],t,true),'')
  assert.match(view.check([],[],1200,true),/lens/)
  assert.equal(view.check([],[],4500),'')
})
