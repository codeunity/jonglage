// Bench goniometer for the Downview cassette. The printed stage is NOT a
// ceiling fitting. Axis along X, -Y towards play. Internal rotation is
// measured from down. User-facing elevation is signed from horizontal.
import {M,signs,centres,box,disk,cut,parts} from './model.mjs';
export const settings=[0,25,35,45,55,65,75,90,105,120,135];
export const elevation=a=>a-90;
export const H=98, R=46, pivotY=10, pivotZ=52, clearance=5.8;
export const rad=a=>a*Math.PI/180;
export const orbit=a=>[-R*Math.cos(rad(a)),H+R*Math.sin(rad(a))];
export const turn=(m,a)=>m.translate([0,-pivotY,-pivotZ]).rotate([-a,0,0]).translate([0,0,H]);
export const mirror=m=>m.translate([-94,0,0]).mirror([1,0,0]).translate([94,0,0]);
const union=(...ms)=>M.union(ms.flat());
const axle=(x0,x1,y,z,d,n=56)=>disk(0,0,0,d,x1-x0,n).rotate([0,90,0]).translate([x0,y,z]);
const bosses=[pivotY,pivotY-R];
const mount=(x,y)=>disk(x,y,25,4.7,20);
// Two projecting sleeves bridge the distance between each lid rib and
// the stationary cheek. The whole inner face is flat for printing.
const crosspiece=union(box(7,21,-60,60,29,39),
  M.hull(bosses.flatMap(y=>[axle(7,21,y,52,17),axle(7,21,y,39,17)])),
  bosses.map(y=>axle(-13.5,9,y,52,16)));
export const left=cut(crosspiece,bosses.map(y=>axle(-15,23,y,52,clearance)),signs.map(s=>mount(14,53.5*s)));
export const right=mirror(left);
// Fixed U frame, with an open centre for the optical path and a rear
// crossbar for two bench clamps. Follow the outer arc front to back.
// A shallow V in the crown marks the horizon position on both uprights.
const crown=axle(-24,-14,0,H,56*2,112).intersect(box(-25,-13,-57,44,96,156));
const marker=box(-26,-12,-2,2,-2,2).rotate([45,0,0]).translate([0,0,154]);
const cheekBlank=union(box(-24,-14,-56,44,0,98),crown,
  M.hull([box(-24,-14,39,58,0,7),box(-24,-14,39,44,55,61)]),
  M.hull([box(-24,-2,-44,11,0,7),box(-24,-14,-44,11,31,34)]));
// Recess the lower front face under the hole for straight down. Avoid
// vignetting at the previous 65° downward setting. 45° lead-out for FDM.
const relief=M.hull([box(-26,-11,-60,-51,-1,69),box(-26,-11,-60,-57,74,75)]);
const cheek=cut(cheekBlank,marker,relief,[[0,H],...settings.map(orbit)].map(([y,z])=>axle(-26,-11,y,z,clearance)));
const foot=box(-24,1,-51,90,0,7);
export const base=union(foot,mirror(foot),box(-24,212,49,90,0,7),cheek,mirror(cheek));
// A through-hole pair checks both build directions for the M5 hardware.
// The 10 mm cheek coupon is upright, and the 34.5 mm sleeve is flat.
export const sample=cut(union(box(0,43,0,22,0,5),box(0,10,0,22,0,23),disk(30,11,0,16,34.5)),
  axle(-2,12,11,14,clearance),disk(30,11,-1,clearance,38));
export const extras=[
  ['index-stand-v2',base,1,'11 stops. Crown notch marks level. Rear crossbar faces away from play.'],
  ['arm-left',left.rotate([0,90,0]),1,'Left when viewed from play. Sleeves outwards.'],
  ['arm-right',right.rotate([0,-90,0]),1,'Right when viewed from play. Sleeves outwards.'],
  ['arm-test',cut(box(0,14,0,16,0,10),disk(7,8,-1,4.7,12)),1,'10 mm dummy arm for trial wall and cap only.'],
  ['pin-test',sample,1,'Test an M5 screw in both holes before the full frame.']
].map(([id,solid,qty,description])=>({id,solid,qty,description,group:'Tilt conversion · bench only'}));
export const backings=[
  {id:'fe-side',solid:box(-7,7,-4,4,0,7.6,.8),description:'Wider backing behind side foam. 7.6 mm thick.'},
  {id:'fe-lid',solid:box(-6,6,-3,3,0,6.4,.8),description:'Narrower backing under lid. 6.4 mm thick.'}
].map(p=>({...p,qty:4,group:'Optional backing for Galaxy S20 FE 5G without case · add soft facing'}));
export const kit=[...extras,...parts,...backings];
// Replace the short closure screws. The lid remains flat beneath both arms.
export const closure=(hex=false)=>centres.map(([x,y])=>({
  head:disk(x,y,3,7,4),shank:disk(x,y,7,4,40),
  washer:disk(x,y,39,9,.8),nut:disk(x,y,39.8,8.1,5,hex?6:48),
  driver:disk(x,y,-14,6,17),socket:disk(x,y,40,11.5,23)
}));
export function axleParts(a,hex=false){
  return [[0,H],orbit(a)].flatMap(([y,z])=>{
    const shaft=(a,b,d,n)=>axle(a,b,y,z,d,n);
    const group={head:shaft(-30.2,-25.2,8.5),shank:shaft(-25.2,29.8,5),
      outer:shaft(-25.2,-24,12),inner:shaft(21,22.2,12),
      nut:shaft(22.2,27.2,9.25,hex?6:56),
      driver:shaft(-55,-29,7),socket:shaft(22.3,58,13)};
    return [group,Object.fromEntries(Object.entries(group).map(([k,v])=>[k,mirror(v)]))];
  });
}
export const solids=groups=>groups.flatMap(({driver,socket,...p})=>Object.values(p));

