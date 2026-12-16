import test from 'node:test'
import assert from 'node:assert/strict'
import {Alignment} from '../public/alignment.js'

const transform={tx:-2.1,tz:2.4,scale:.82,sin:Math.sin(-1.16),cos:Math.cos(-1.16)}
const map=([x,y,z],f)=>[f.tx+f.scale*(f.cos*x-f.sin*z),y,f.tz+f.scale*(f.sin*x+f.cos*z)]
const frame=(t,ball=null,players=[])=>({t,ball,players})

function flight(i,f=transform) {
  const b=[Math.sin(.19*i)*1.5,1.2+Math.sin(.53*i)*.6,3.6+Math.cos(.19*i),.9]
  return [frame(100*i,[...map(b,f),.9]),frame(100*i+12,b)]
}

function check(f,truth=transform,tolerance=.03) {
  assert.ok(f)
  assert.ok(f.quality>0 && f.quality<=1)
  for (const key of Object.keys(truth)) {
    assert.ok(Math.abs(f[key]-truth[key])<tolerance,key+' was '+f[key])
  }
}

function player(id,x,z,shirt) {
  const k=[]
  k[11]=[x-.17,1.4,z]
  k[12]=[x+.17,1.4,z]
  k[23]=[x-.1,.95,z]
  k[24]=[x+.1,.95,z]
  return {id,shirt,k}
}

function otherView(p) {
  return { ...p,id:p.id+10,shirt:p.shirt.map(v=>v*.65),k:p.k.map(x=>map(x,transform)) }
}

test('moving ball fits a second camera despite outliers and small depth errors',()=>{
  const alignment=new Alignment()
  for (let i=0;i<100;i++) {
    const [a,b]=flight(i)
    if (i%7===0) a.ball[0]+=2.6
    b.ball[2]+=.04*Math.sin(i)
    alignment.update(a,b)
  }
  check(alignment.fit,transform,.07)
  const {fit}=alignment
  for (let i=101;i<200;i++) assert.equal(alignment.update(frame(i*100),frame(i*100)),fit)
})

test('camera fit can come from independent co-visible shirts with different exposure',()=>{
  const alignment=new Alignment()
  for (let i=0;i<18;i++) {
    const people=[player(1,-1,3,[80,153,100]),player(2,1.2,4.7,[215,64,78])]
    alignment.update(frame(200*i,null,people.map(otherView).reverse()),frame(200*i,null,people))
  }
  check(alignment.fit)
})

test('stationary image patches, asynchronous, repeated or low confidence frames cannot calibrate',()=>{
  for (const mode of ['static','jitter','late','stale','uncertain']) {
    const alignment=new Alignment()
    for (let i=0;i<50;i++) {
      const [a,b]=flight(i)
      if (mode==='static') b.ball=[1,1,3,.99]
      if (mode==='jitter') {
        const depth=3+Math.sin(.19*i)
        b.ball=[depth*.25,.12,depth,.89]
      }
      if (mode==='late') b.t+=280
      if (mode==='stale') a.t=b.t=100
      if (mode==='uncertain') b.ball[3]=.22
      assert.equal(alignment.update(a,b),null,mode)
    }
  }
})

test('chance matches along two unrelated moving paths do not establish an alignment',()=>{
  const alignment=new Alignment()
  for (let i=0;i<190;i++) {
    const arc=x=>frame(i*80,[1.4*Math.sin(x),1.2+.65*Math.sin(2*x),3.7+.83*Math.cos(x),.92])
    assert.equal(alignment.update(arc(i*.19),arc(i*.51)),null)
  }
})

test('no fit from a lone fixed player, ambiguous colours or previously seen poses',()=>{
  for (const mode of ['fixed','ambiguous','stale','faded']) {
    const alignment=new Alignment()
    for (let i=0;i<20;i++) {
      const people=[player(1,-1,3,[74,156,102]),player(2,1,4,mode==='ambiguous' ? [74,156,102] : [211,66,79])]
      if (mode==='fixed') people.pop()
      if (mode==='stale') people.forEach(p=>p.seenAt=0)
      if (mode==='faded') people.forEach(p=>p.faded=true)
      assert.equal(alignment.update(frame(200*i,null,people.map(otherView)),frame(200*i,null,people)),null,mode)
    }
  }
})

test('new consistent observations replace the old fit when a camera moves',()=>{
  const alignment=new Alignment()
  for (let i=0;i<75;i++) alignment.update(...flight(i))
  check(alignment.fit)
  const moved={...transform,tx:.5,tz:.8}
  for (let i=75;i<78;i++) alignment.update(...flight(i,moved))
  check(alignment.fit)
  for (let i=78;i<112;i++) alignment.update(...flight(i,moved))
  check(alignment.fit,moved)
})
