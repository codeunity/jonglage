import test from 'node:test'
import assert from 'node:assert/strict'
import { PhoneClock } from '../public/phone-clock.js'

const origin = 1_798_000_000_000
function probe(clock, at, { offset = origin, up = 2, down = 2, service = 0 } = {}) {
  const receivedAt = at + up + offset
  const current = at + up + service + down
  return clock.reply({sentAt:at, receivedAt, repliedAt:receivedAt + service}, current)
}

test('clock excludes processing time at the relay and handles a legacy reply', () => {
  const clock = new PhoneClock()
  probe(clock, 100, {service:60})
  assert.equal(clock.capture(200), origin + 200)
  const legacy = new PhoneClock()
  legacy.reply({sentAt:100, receivedAt:origin + 102}, 104)
  assert.equal(legacy.capture(200), origin + 200)
})

test('asymmetric startup delay waits for a useful measurement', () => {
  const clock = new PhoneClock()
  probe(clock, 100, {down:120})
  assert.equal(clock.capture(230), undefined)
  probe(clock, 240, {up:120})
  assert.equal(clock.capture(380), undefined)
  probe(clock, 380)
  assert.equal(clock.capture(400), origin + 400)
})

test('four simultaneous captures stay aligned through independent delay spikes and drift', () => {
  const phones = [0, 3_000, 24_000, 400_000].map((local,i) => ({
    clock:new PhoneClock(), local, rate:1+(i-1.5)*0.00006
  }))
  // Different phone origins and clock rates. Alternate 100ms uplink and
  // downlink delays while each phone has its own camera and detector lag.
  for (let round=0; round<80; round++) {
    const time = 1000 + round * 1600
    const captures = phones.map(({clock,local,rate},i) => {
      const offset = origin - local + time*(1-rate)
      const phase = round === 0 ? 0 : (round+i) % 4
      const up = phase === 1 ? 100 : 2
      const down = phase === 2 ? 110 : 2
      const service = i * 7
      assert.equal(probe(clock, local + time*rate, {offset,up,down,service}), false)
      const callback = local + (time+400+i*30)*rate
      return clock.capture(callback - i*30*rate)
    })
    for (const t of captures) assert.ok(Math.abs(t - (origin+time+400)) < 2)
    assert.ok(Math.max(...captures)-Math.min(...captures) < 3)
  }
})

test('corrections preserve motion, an earlier hit and delayed pose timestamps', () => {
  const clock = new PhoneClock()
  probe(clock, 100, {up:20})
  const first = clock.capture(200)
  assert.equal(first, origin+209)
  probe(clock, 240)
  let prev = first
  for (let time=250; time<=950; time+=25) {
    const stamp = clock.capture(time)
    assert.ok(Math.abs((stamp-prev)-(time === 250 ? 50 : 25)) <= (time === 250 ? 1 : .5))
    prev = stamp
    assert.equal(clock.lookup(200), first)
    assert.equal(clock.lookup(time), stamp)
  }
  assert.equal(clock.capture(950), undefined)
  assert.equal(clock.capture(900), undefined)
  assert.equal(clock.capture(1200), origin + 1200)
  assert.equal(clock.lookup(200), undefined)
})

test('one-sided congestion after clean probes expire preserves the shared clock and pending poses', () => {
  const phones = [0,5000,17000,400000].map(local=>({local,clock:new PhoneClock()}))
  for (let at=100;at<=32100;at+=1600) {
    const stamps = phones.map(({local,clock},i)=>{
      const time = at+local
      const pending = at>100 && clock.capture(time-100)
      const up = at>100 && i===1 ? 140 : 2
      const down = at>100 && i===2 ? 140 : 2
      assert.equal(probe(clock,time,{offset:origin-local,up,down}),false)
      if (pending) assert.equal(clock.lookup(time-100),pending)
      return clock.capture(time+200)
    })
    assert.ok(Math.max(...stamps)-Math.min(...stamps)<2)
  }
  // Narrow evidence can still correct drift.
  const {clock,local} = phones[1]
  assert.equal(probe(clock,local+32500,{offset:origin-local+3}),false)
  assert.ok(Math.abs(clock.capture(local+32800)-(origin+32803))<2)
})

test('an isolated outlier, stale and impossible echoes cannot reset or move the clock', () => {
  const clock = new PhoneClock()
  probe(clock, 100)
  assert.equal(probe(clock, 240, {offset:origin-5000}), false)
  probe(clock, 380)
  for (const message of [
    {sentAt:240,receivedAt:origin+999},
    {sentAt:390,receivedAt:NaN},
    {sentAt:400,receivedAt:origin+400,repliedAt:origin+800},
    {sentAt:440,receivedAt:origin+440,repliedAt:origin+438},
    {sentAt:700,receivedAt:origin+700}
  ]) assert.equal(clock.reply(message,500), false)
  assert.equal(clock.capture(550),origin+550)
})

test('a confirmed wall-clock step starts a clean epoch and reconnects do not reuse old timestamps', () => {
  const clock = new PhoneClock()
  probe(clock,100)
  const old = clock.capture(200)
  assert.equal(probe(clock,240,{offset:origin-60_000}),false)
  assert.equal(clock.lookup(200),old)
  assert.equal(probe(clock,380,{offset:origin-60_000}),true)
  assert.equal(clock.lookup(200),undefined)
  assert.equal(clock.capture(400), origin+400-60_000)
  clock.clearFrames()
  assert.equal(clock.lookup(400),undefined)
  assert.equal(clock.capture(450), origin+450-60_000)
  const fresh = new PhoneClock()
  assert.equal(fresh.lookup(450),undefined)
  assert.equal(fresh.capture(460),undefined)
})
