import test from 'node:test'
import assert from 'node:assert/strict'
import { readSetting, writeSetting } from '../public/settings.js'

test('existing scores and preferences survive the rename until replaced', t => {
  const values = new Map([
    ['keep-up.rounds','[{"score":7}]'],
    ['keep-up-camera','phone'],
    ['keep-up.speaker','headset'],
    ['keep-up.muted','yes'],
    ['keep-up.sounds.v2','{"hand":"hand-frechheit"}']
  ])
  const previous = Object.getOwnPropertyDescriptor(globalThis,'localStorage')
  t.after(() => {
    if (previous) Object.defineProperty(globalThis,'localStorage',previous)
    else delete globalThis.localStorage
  })
  Object.defineProperty(globalThis,'localStorage',{configurable:true,value:{
    getItem: key => values.get(key) ?? null,
    setItem: (key,value) => values.set(key,value)
  }})
  assert.equal(JSON.parse(readSetting('rounds'))[0].score,7)
  assert.equal(readSetting('camera'),'phone')
  assert.equal(readSetting('muted'),'yes')
  assert.equal(JSON.parse(readSetting('sounds.v2')).hand,'hand-frechheit')
  assert.equal(readSetting('speaker'),'headset')
  writeSetting('speaker','')
  assert.equal(readSetting('speaker'),'')
  assert.equal(values.get('jonglage.speaker'),'')
})
