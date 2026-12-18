import test from 'node:test'
import assert from 'node:assert/strict'
import { Outfit } from '../public/outfit.js'

const green=[18,55,47], tan=[190,153,109], black=[13,16,19], white=[234,232,230]
function figure({width=1,leg=150}={}) {
  const k=[]
  for (const i of [0,1]) {
    const side=i ? 1 : -1
    const joint=(j,x,y)=>k[j+i]={x:(200+side*x)/400,y:y/400,visibility:1}
    joint(11,32.5*width,80)
    joint(13,62,136)
    joint(15,62,188)
    joint(23,19.5*width,180)
    joint(25,20,180+leg/2)
    joint(27,20,180+leg)
    joint(31,35,194+leg)
  }
  return k
}

function camera({arm=green,shin=tan,shoe=black}={}) {
  return {
    canvas:{width:400,height:400},
    getImageData(x,y,w,h) {
      assert.ok(y>=80 && y+h<=400 && x>=0 && x+w<=400)
      const offset=Math.abs(x+w/2-200)
      const rgb = y>=310 ? (offset>18 && offset<40 ? shoe : tan) :
        offset>45 ? arm : y<180 ? green : y<240 ? tan : shin
      return {data:Uint8Array.from({length:4*w*h},(_,i)=>rgb[i%4] ?? 255)}
    }
  }
}

test('a logo does not override the shirt and matching forearms and shins extend the clothing',()=>{
  assert.deepEqual(new Outfit().update(camera(),figure(),100,white,0),{
    shirt:green,pants:tan,shoes:black,longPants:true,longSleeves:true,build:1,height:1
  })
  const short = new Outfit().update(camera({arm:tan,shin:black,shoe:white}),figure(),100,green,0)
  assert.equal(short.longSleeves,false)
  assert.equal(short.longPants,false)
  assert.deepEqual(short.shoes,white)
})

test('a held sample, a single bad view and a cropped foot cannot repaint earlier frames',()=>{
  const outfit = new Outfit(), k = figure()
  const read=(time,shoe)=>outfit.update(camera({shoe}),k,100,green,time)
  const first = read(0,black)
  assert.equal(read(80,white),first)
  read(200,black)
  assert.deepEqual(read(400,white).shoes,black)
  k[31].visibility=k[32].visibility=0
  assert.deepEqual(read(600,white).shoes,black)
  assert.equal(new Outfit().update(camera(),k,100,green,0).shoes,undefined)
  k[31].visibility=k[32].visibility=1
  assert.equal(new Outfit().update(camera({shoe:tan}),k,100,green,0).shoes,undefined)
  read(800,white)
  assert.deepEqual(read(1000,white).shoes,white)
  assert.deepEqual(first.shoes,black)
})

test('relative breadth and stature require a clear torso and a supporting leg',()=>{
  const sample=k=>new Outfit().update(camera(),k,100,green,0)
  const broad=sample(figure({width:1.3,leg:175}))
  assert.equal(broad.build,1.2)
  assert.ok(broad.height>1 && broad.height<=1.1)
  const narrow=sample(figure({width:.84,leg:130}))
  assert.ok(narrow.build<1 && narrow.height<1)
  const side=figure({width:.5})
  side[25].visibility=side[26].visibility=.1
  const hidden=sample(side)
  assert.equal(hidden.build,undefined)
  assert.equal(hidden.height,undefined)
  assert.equal(hidden.pants,undefined)
  assert.equal(hidden.longPants,undefined)
})
