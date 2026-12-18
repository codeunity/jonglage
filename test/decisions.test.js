import test from 'node:test'
import assert from 'node:assert/strict'
import { setupDecisions } from '../public/decisions.js'

const key = 'jonglage.decisions.v1'

function fixture(t) {
  const store = new Map()
  const previous = Object.getOwnPropertyDescriptor(globalThis,'localStorage')
  Object.defineProperty(globalThis,'localStorage',{configurable:true,value:{
    getItem:k => store.get(k) ?? null,
    setItem:(k,v) => store.set(k,v)
  }})
  t.after(() => {
    if (previous) Object.defineProperty(globalThis,'localStorage',previous)
    else delete globalThis.localStorage
  })
  const ref = {team:true,views:new Map([
    ['secret-camera',{name:'office',frameTime:performance.now()}],
    ['old-camera',{frameTime:-Infinity}]
  ])}
  return {ref,store,read:() => JSON.parse(store.get(key))}
}

test('a session without a recording journals only the call, including rejected reports', t => {
  const {ref,read} = fixture(t)
  const replay = []
  ref.onDetection = report => replay.push(report)
  let score = 7
  const record = setupDecisions(ref,() => score,assert.fail)
  const hit = {kind:'count',time:performance.now()-320,views:2,evidence:'Deflection · foot',
    player:775,localPlayer:23,landmarks:[{x:0.1}],shirt:[1,2,3]}
  record(hit.kind,hit.evidence,hit)
  ref.onDetection(hit)
  const ignored = {...hit,kind:'ignored',evidence:'Overlaps an earlier camera report'}
  ref.onDetection(ignored)
  record('reset','Manual call')
  score = 6
  record('correction','Removed one touch')
  assert.deepEqual(replay,[hit,ignored])
  const entries = read()
  assert.deepEqual(entries.map(row => row.kind),['count','ignored','reset','correction'])
  assert.deepEqual(entries.map(row => row.score),[7,7,7,6])
  const {at,time,...fields} = entries[0]
  assert.ok(at - time >= 319)
  assert.deepEqual(fields,{kind:'count',score:7,team:true,cameras:1,views:2,evidence:hit.evidence})
  assert.equal(entries[1].evidence,ignored.evidence)
  assert.equal(entries[2].views,0)
  assert.doesNotMatch(JSON.stringify(entries),/secret-camera|office|localPlayer|landmarks|shirt/)
})

test('the most recent 500 entries survive a reload and replace malformed data', t => {
  const {ref,store,read} = fixture(t)
  store.set(key,'invalid JSON')
  let score = 0
  const record = setupDecisions(ref,() => score,assert.fail)
  for (score=0; score<502; score++) record('count','Deflection')
  const fresh = setupDecisions({...ref,onDetection:null},() => score,assert.fail)
  fresh('finish','Saved round manually')
  const entries = read()
  assert.equal(entries.length,500)
  assert.equal(entries[0].score,3)
  assert.equal(entries.at(-1).score,502)
  assert.equal(entries.at(-1).kind,'finish')
})

test('blocked storage never interrupts scoring or spams notifications', t => {
  const {ref} = fixture(t)
  Object.defineProperty(globalThis,'localStorage',{configurable:true,get() { throw new Error('Blocked') }})
  const warnings = []
  const record = setupDecisions(ref,() => 5,s => warnings.push(s))
  record('pause','Paused play')
  record('resume','Resumed play')
  assert.equal(warnings.length,1)
})
