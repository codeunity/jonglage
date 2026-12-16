import {P,M,box,slab,rod,disc,sum,cut,both,rail,pivot,bridge,low,gauges,parts,cheekAt,liner,cheeks} from './geometry.mjs';
import {nominal as f,phone,camera,cushions,bandAt,jawSet,hinge,physical,jawScrews,saddleScrews,hardware,saddleSet,pads,straps} from './assembly.mjs';
import {render} from './illustrate.mjs';
const ink='233c50',blue='347989',teal='209693',accent='ff8239',strap='ffac3e',
  pad='27333d',glass='112234',metal='bdc8ce',pale='dfebea',grey='91a7af',warm='c99b73';
const paint=(color,...parts)=>parts.flat().map(part=>[part,color]);
const shift=(scene,vec)=>scene.map(([s,c])=>[s.translate(vec),c]);
const turn=(scene,angles)=>scene.map(([s,c])=>[s.rotate(angles),c]);
function handset() {
  const x=-f.L/2+21,y=-P.pin-P.glassPad-f.T,z=P.bottom+f.H-19;
  const lenses=[[-8,8],[8,0],[-8,-8]].flatMap(([u,v])=>[
    ...paint(metal,rod('y',x+u,y-4.9,z+v,14.4,2)),
    ...paint(glass,rod('y',x+u,y-5.8,z+v,12.5,1.4)),
    ...paint('39506a',rod('y',x+u,y-6.55,z+v,6,.35)),
    ...paint(pale,rod('y',x+u-1.6,y-6.9,z+v+1.6,2,.4))
  ]);
  return [...paint(pale,phone(f,11)),...paint(grey,camera(f)),...lenses,
    ...paint(glass,slab(0,0,0,f.L-3,f.H-3,.4,10).rotate([90,0,0]).translate([0,-P.pin-P.glassPad,P.bottom+f.H/2])),
    ...paint('e2f5ef',rod('y',x+8,y-4.25,z+11,5,.9))];
}
const cradle=[
  ...paint(blue,rail),...paint(teal,jawSet(f)),...paint(pad,cushions(f)),
  ...paint(strap,straps(f)),...paint(metal,hardware(jawScrews(f.L,true))),...handset()
];
const bolts=paint(metal,physical(hinge(true)));
const mounted=a=>[...cradle.map(([s,c])=>[pivot(s,a),c]),...bolts];
const saddle=[...paint(ink,bridge),...paint(blue,saddleSet()),...paint(pad,pads()),
  ...paint(metal,hardware(saddleScrews(24,true)))];
const sled=paint(ink,low);
function upperScene() {
  // Here the pocket is behind the front panel (+Y) and Z=0 at its lip.
  const metalwork=[
    ...paint(warm,slab(0,50,109,265,100,18,3)),
    ...paint(ink,slab(0,40,90,64,60,20,5),disc(0,40,68,34,26)),
    ...paint(blue,disc(0,40,4,19,104)),
    ...paint(ink,slab(0,31,-48,32,49,14,9),disc(0,23,-61,18,22)),
    ...paint(metal,rod('x',0,24,-72,21,30)),
    ...paint(ink,slab(0,21,-86,23,24,27,6)),
    ...paint('d9dddc',slab(46,-6,50,173,12,100,2))
  ];
  const handsetScene=shift(handset(),[0,45,-P.bottom-f.H/2]);
  const cage=[...handsetScene,...paint(ink,box(0,10,0,173,6,19),
    both.map(s=>box(82*s,0,0,6,22,47)),both.map(s=>box(78*s,-9,-9,10,4,27)),
    both.map(s=>box(0,1,41*s,42,19,6)),box(0,9,0,36,6,86))];
  return [...metalwork,...shift(turn(cage,[25,0,-30]),[0,0,-100])];
}
function exploded() {
  const [left,right]=jawSet(f);
  const half=(part,i)=>part.translate([i*30,-10,0]);
  return [
    ...paint(blue,rail),
    ...paint(teal,half(left,-1),half(right,1)),
    ...paint(pad,cushions(f).map((part,i)=>half(part,i<4?-1:1))),
    ...paint(metal,jawScrews(f.L,true).flatMap(({head,shank,washer,nut},i)=>{
      const s=i<2?-1:1;
      return [head.translate([s*30,-39,0]),shank.translate([s*30,-39,0]),
        washer.translate([0,8,0]),nut.translate([0,15,0])];
    }))
  ];
}
function samples(){
  const item=id=>parts.find(p=>p.id===id).solid;
  return [...paint(teal,item('jaw-test').translate([5,-14,19])),
    ...paint(ink,item('bolt-test').translate([47,-24,0])),
    ...paint(accent,item('floor-gap').translate([-38,19,0])),
    ...paint(blue,item('slope-16').translate([-61,49,1.5]))];
}
const scenes={
  saddle:[[...saddle,...mounted(-7)],[.94,-1.45,.64],940,1050],
  sled:[[...sled,...mounted(21)],[1.14,-1.45,.93],1040,850],
  head:[cradle,[-.3,-1,.29],1100,620],
  back:[[...saddle,...mounted(-2)],[.64,1,.48],920,980],
  joint:[[...sled,...mounted(5)],[-.98,.93,.49],1020,760],
  jaws:[exploded(),[.34,-1,1.3],1200,555],
  cheeks:[saddle,[1,-.60,.53],880,850],
  high:[upperScene(),[-.82,-1,-.51],1000,970],
  gauge:[paint(teal,gauges[0].solid),[.14,-.27,1],540,1040],
  trials:[samples(),[.65,-1.1,1.5],900,750],
};
export function illustrations(keys=Object.keys(scenes)){
  for(const key of keys) render(key,...scenes[key]);
}

