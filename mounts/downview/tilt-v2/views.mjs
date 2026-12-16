import {P,example as f,device,slab,box,disk,bolts,tray,lid,padding,camera,blocks,cut} from './model.mjs';
import {render} from './illustrate.mjs';
const ink='213950',teal='20978e',dark='122839',steel='b2c4cd',white='dfe9eb',orange='ff923f';
const paint=(color,...parts)=>parts.flat().map(part=>[part,color]);
const lift=(group,z)=>group.map(([m,c])=>[m.translate([0,0,z]),c]);
const phone=[
  ...paint(white,device(f,11)),
  ...paint(dark,slab(f.L/2,0,18.9,f.L-2,f.W-2,.2,10)),
  ...paint('224156',slab(f.L/2,0,19,f.L-6,f.W-6,.15,9)),
  ...paint(steel,camera(f)),
  ...[[13,26],[28,19],[13,11]].flatMap(([x,y])=>[
    ...paint(ink,disk(x,y,.75,14,.5)),
    ...paint('0c1a28',disk(x,y,.6,11.8,.4)),
    ...paint('385b79',disk(x,y,.4,7,.25)),
    ...paint(white,disk(x+1.6,y-1.6,.25,1.8,.2))
  ]),
  ...paint('fef3ce',disk(29,8,.6,5,.5)),
  ...paint('ecf4f4',disk(67,0,19.2,18,.2)),
  ...paint('f87742',disk(67,0,19.5,13,.2))
];
import {base,left,right,turn,closure,solids,axleParts,settings} from './tilt.mjs';
const packed=[...paint(ink,tray),...paint(teal,lid),...paint('394954',padding(f)),
  ...paint(orange,blocks(f.L)),...phone.map(([m,c])=>[m.mirror([0,1,0]),c])];
const arms=paint('28a298',left,right);
const closureSet=paint(steel,solids(closure(true)));
const top=[...packed,...arms,...closureSet];
function scene(a) {
  const screws=axleParts(a,true).flatMap(({head,shank,inner,outer,nut},i)=>[
    ...paint(steel,shank,inner,outer,nut),...paint(i<2?steel:orange,head)
  ]);
  return [...paint('39566a',base),...top.map(([m,c])=>[turn(m,a),c]),...screws];
}
export function pictures(){
  for(const a of [90,135,45,0,25,35,55,65,75,105,120])render('tilt-'+a,scene(a),[-.66,-1,.29],880,600,.06,20);
  render('rear',scene(45),[.68,1,.48],940,710,.07,26);
  render('side',scene(90),[-1,-.09,.07],800,760,.09,30);
  render('conversion',[...packed,...lift(arms,23),...closure(true).flatMap(({head,shank,washer,nut})=>[
    ...lift(paint(steel,head,shank),-47),...lift(paint(steel,washer,nut),34)
  ])],[-.65,-1,.81],980,740,.07,28);
}
