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
const screws=paint(steel,bolts(true).flatMap(({head,shank})=>{
  const {min,max}=head.boundingBox();
  return [cut(head,disk((min[0]+max[0])/2,(min[1]+max[1])/2,2,3.55,3,6)),shank];
}));
const tops=paint(steel,bolts(true).flatMap(({washer,nut})=>[washer,nut]));
const low=[...paint(ink,tray),...paint(orange,blocks(f.L)),...paint('394954',padding(f).slice(0,8))];
const top=[...paint(teal,lid),...paint('394954',padding(f).slice(8))];
const full=[...low,...phone,...top,...screws,...tops];
const bench=paint('c8ab8b',box(55,242,-87,87,-23,0,3));
export function pictures(){
  render('bottom',full,[-.54,-1,-1.47],1040,670,.06,40);
  render('above',[...full,...bench],[-.65,-1,1.1],1040,740,.07,40);
  render('open',[...low,...lift(phone,31),...lift(top,67),...lift(tops,78),...lift(screws,-43)],[-.48,-1,.54],1000,890,.06,40);
  render('inside',low,[-.22,-1,1.8],1040,630,.09,40);
}

