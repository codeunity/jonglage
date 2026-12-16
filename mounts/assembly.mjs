// Assembly references shared by fit tests and the illustration.
// Nuts are represented by their circumscribed diameter during clearance tests.
import {M,P,box,slab,rod,disc,sum,cut,both,jawAt,screwX,rail,pivot,slotY,
  boltX,cheekAt,liner,cheeks,bridge,low} from './geometry.mjs';
export const nominal={L:158,H:76,T:12};
export const bandCentre=L=>Math.max(23,L/2-53);
const bandWidth=10;
const session={a:16,g:24};
export function phone({L,H,T},round=0){
  return slab(0,0,0,L,H,T,round).rotate([90,0,0])
    .translate([0,-P.pin-P.glassPad-T/2,P.bottom+H/2]);
}
export function camera({L,H,T}) {
  const x=-L/2+21,y=-P.pin-P.glassPad-T,z=P.bottom+H-19;
  return slab(x,z,0,35,34,4,8).rotate([90,0,0]).translate([0,y-2,0]);
}
export function cushions({L,T}){
  const shim=P.throat-P.glassPad-T;
  return both.flatMap(s=>[
    box(s*(L/2-29),-P.pin-P.glassPad/2,0.25,57,P.glassPad,24),
    box(s*(L/2+P.endPad/2),-P.pin-(P.glassPad+T/2),0.25,P.endPad,T,24),
    box(s*(L/2-3),-P.pin-P.throat+shim/2,0.25,6,shim,24),
    box(s*(L/2-11),-P.pin-9.5,-13,19,17,2)
  ]);
}
export function bandAt({H,T},x) {
  // Hull of the long edges and the rail. A closed loop around the whole
  // assembly, with space outside the loop for a short hook/loop overlap.
  const layer=(e)=>M.hull([
    box(x,-P.pin-P.glassPad-T/2,P.bottom+H/2,bandWidth,T+2*e,H+2*e),
    box(x,12-P.pin,0,bandWidth,8+2*e,26+2*e),
    box(x,4-P.pin,-3,bandWidth,8+2*e,32+2*e)
  ]);
  return cut(layer(1.5),layer(0));
}
export function jawScrews(L,hex=false) {
  const groups=[];
  for(const s of both) for(const t of both) {
    const y0=-P.pin,x=s*screwX(L),z=t*6.25;
    const r=(y,d,h,n)=>rod('y',x,y0+y,z,d,h,n);
    groups.push({head:r(3.2,7,4),shank:r(15.2,4,20),washer:r(16.4,9,0.8),
      nut:r(19.3,8.1,5,hex?6:48),driver:r(-3,6,14),tool:r(25,11,16)});
  }
  return groups;
}
export function saddleScrews(g,hex=false) {
  const groups=[];
  for(const s of both) for(const t of both){
    const c=(z,d,h,n)=>disc(s*boltX,-P.setback+t*slotY(g),z,d,h,n);
    groups.push({head:c(3.7,8.5,5),shank:c(-11.3,5,25),top:c(0.6,15,1.2),
      bottom:c(-16.6,15,1.2),nut:c(-19.7,9.25,5,hex?6:48),
      tool:c(-25.5,13,16),driver:c(11,7,14)});
  }
  return groups;
}
export function hinge(hex=false) {
  const r=(x,d,h,n)=>rod('x',x,0,P.axisZ,d,h,n);
  return {disc:cut(r(0,20,2),r(0,6.6,4)),left:r(-13.8,18,1.6),right:r(13.8,18,1.6),
    head:r(-17.6,10,6),shank:r(5.4,6,40),nut:r(17.6,11.55,6,hex?6:48),
    driver:r(-40,8,44),tool:r(36,16,42)};
}
export const physical=({driver,tool,...rest})=>Object.values(rest);
export function jawSet({L}) {return both.map(s=>jawAt(s,L));}
export function straps(f) {return both.map(s=>bandAt(f,s*bandCentre(f.L)));}
export function saddleSet({a,g}=session) {
  return both.map(s=>cheekAt(s,g,cheeks.get(a)));
}
export function pads({a,g}=session) {return both.map(s=>cheekAt(s,g,liner(a)));}
export function hardware(items){return items.flatMap(physical);}
export function holder(f) {
  return [rail,...jawSet(f),...hardware(jawScrews(f.L)),phone(f),...cushions(f),...straps(f)];
}

