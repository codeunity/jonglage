import test from 'node:test'
import assert from 'node:assert/strict'
import { bodies } from '../public/contact.js'
import { setupFusion } from '../public/fusion.js'
import { replayFiles } from '../public/lab.js'
import { officeCoordinates } from '../public/office.js'
import { replaySample } from '../public/playback.js'
import { outfitAt } from '../public/scene.js'
import { Room, Timeline } from '../public/space.js'

const kit={shirt:[24,54,39],pants:[184,151,108],longSleeves:true,build:1.04}
const person=(appearance=kit)=>{
  const landmarks=Array(33).fill(null)
  for (const [j,y] of [[11,.25],[23,.47],[25,.65],[27,.83]]) {
    landmarks[j]={x:.45,y,visibility:1}
    landmarks[j+1]={x:.55,y,visibility:1}
  }
  return {id:8,landmarks,appearance,shirt:[27,52,40]}
}

test('outfits survive camera projection, shared numbering, interpolation and fading',()=>{
  const laptop={id:'laptop',name:'Laptop',log:new Timeline(),room:new Room(1)}
  const ref={views:new Map([[laptop.id,laptop]])}
  const shared=setupFusion(ref)
  const show=(t,p)=>{
    const pose={people:bodies(p ? [p] : [],1,t),time:t}
    laptop.log.add(laptop.room.step(t,pose))
    return ref.captureCombined(t)
  }
  for (const t of [0,80,160]) show(t,person())
  const first=shared.log.frames.at(-1).players[0]
  assert.notEqual(first.id,8)
  assert.deepEqual(first.appearance,kit)
  assert.deepEqual(laptop.log.frames.at(-1).players[0].shirt,[27,52,40])
  const shoes=[16,17,18]
  const cropped=person({shoes})
  delete cropped.shirt
  show(240,cropped)
  assert.deepEqual(replaySample(shared.log.frames,2,205).players[0].appearance,kit)
  const held=show(650).players[0]
  assert.ok(held.faded)
  assert.deepEqual(held.appearance,{...kit,shoes})
  assert.equal(first.appearance.shoes,undefined)
})

test('saved profiles handle track reuse on the frame clock and seeking in either direction',()=>{
  const a={from:0,...kit},b={from:3300,shirt:[30,30,30]}
  const outfits={1:[a,b],2:kit}
  const player={id:1,seenAt:3200}
  assert.equal(outfitAt(player,3300,outfits),b)
  assert.equal(outfitAt(player,3299,outfits),a)
  assert.equal(outfitAt({id:2},0,outfits),kit)
  assert.equal(outfitAt({...player,appearance:kit},4000,outfits),kit)
  assert.deepEqual(outfitAt({id:3},0),{})
})

test('the same office corner and furniture project into the aligned phone coordinate system',()=>{
  const laptop=officeCoordinates()
  assert.deepEqual(laptop.point(0,0,0),[.1,0,5.45])
  // The lens sits on the east-facing desk in the southern pair.
  const [x,,z]=laptop.eye([0,0,0])
  assert.ok(x+6.70>=7.75 && x+6.70<=9.75)
  assert.ok(z+12.52>=7.27 && z+12.52<=8.17)
  const phone=officeCoordinates({x:-2,z:3,yaw:-Math.PI/2,scale:.8})
  const world=laptop.point(-1.5,1.35,-2.4)
  const local=phone.point(-1.5,1.35,-2.4)
  const close=(a,b)=>a.forEach((v,i)=>assert.ok(Math.abs(v-b[i])<1e-8))
  close(local,[(3-world[2])/.8,world[1],(world[0]+2)/.8])
  close(phone.eye(local),[-1.5,1.35,-2.4])
})

test('switching saved angles uses their own outfits and only places aligned phones in the room',()=>{
  const frames=[{t:0}],roomPose={x:-2,z:3,yaw:-Math.PI/2,scale:.8}
  const phone={shirt:[15,25,35]}
  const files=replayFiles({frames,events:[],outfits:{1:kit},
    angles:[{frames},{frames,roomPose,outfits:{1:phone}}]})
  assert.equal(files.get('file').roomPose,undefined)
  assert.equal(files.get('file/1').roomPose,null)
  assert.deepEqual(files.get('file/2').roomPose,roomPose)
  assert.equal(outfitAt({id:1},0,files.get('file').outfits),kit)
  assert.equal(outfitAt({id:1},0,files.get('file/2').outfits),phone)
})
