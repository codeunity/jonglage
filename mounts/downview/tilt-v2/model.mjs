// Jonglage Downview. Adjustable bench cassette / insert for an approved enclosure.
// Camera end of padded handset is x=0. Inboard is +X. Rear lenses look down (-Z).
import factory from 'manifold-3d';
const api=await factory();
api.setup();
export const {Manifold:M,CrossSection:C}=api;
export const P={length:[136,180],width:[64,90],thickness:[7,15],
  edge:55, floor:5, rear:7, rim:24, lid:5, bore:4.7, counter:9.4, recess:7,
  front:-10, end:198, pocketEnd:182, openingEnd:58, outerW:120, innerW:94,
  fastX:[14,174],fastY:53.5, pitch:10};
export const signs=[-1,1];
export const example={L:158,W:76,T:12};
const rect=(w,h,r)=>r?C.square([w-2*r,h-2*r],true).offset(r,'Round',2,48):C.square([w,h],true);
export const slab=(x,y,z,w,h,d,r=0)=>rect(w,h,r).extrude(d).translate([x,y,z]);
export const box=(x0,x1,y0,y1,z0,z1,r=0)=>slab((x0+x1)/2,(y0+y1)/2,z0,x1-x0,y1-y0,z1-z0,r);
export const disk=(x,y,z,d,t,n=48)=>M.cylinder(t,d/2,d/2,n).translate([x,y,z]);
export const cut=(s,...tools)=>M.difference([s,...tools.flat()]);
export const centres=P.fastX.flatMap(x=>signs.map(s=>[x,P.fastY*s]));
const outer=(z,d)=>box(P.front,P.end,-P.outerW/2,P.outerW/2,z,z+d,8);
const holes=centres.map(([x,y])=>disk(x,y,-1,P.bore,42));
const marks=signs.map(s=>slab(P.edge,s*60,-1,2.4,4,36));
const pocket=box(-2,P.pocketEnd,-47,47,P.floor,30);
const nose=box(-2,P.openingEnd,-47,47,-1,12);
export const tray=cut(outer(0,P.rim),pocket,nose,marks,holes,
  centres.map(([x,y])=>disk(x,y,-1,P.counter,P.recess+1)));
// Three screen openings leave two 14 wide bridges and a solid tail
// that captures the end packing. The tray and lid have matching edge marks.
export const lid=cut(outer(P.rim,P.lid),holes,marks,
  [[-2,28],[42,92],[106,137]].map(([x,y])=>box(x,y,-47,47,22,32,5)));
// 0.4 mm clearance at each end of the bar. 1 mm clearance to lid.
export const block=slab(0,0,0,P.pitch,93.2,18,1.3);
export const bars=L=>Math.floor((180-L)/P.pitch);
export const fill=L=>P.pocketEnd-L-bars(L)*P.pitch;
export function blocks(L) {
  return Array.from({length:bars(L)},(_,i)=>block.translate([P.pocketEnd-(i+.5)*P.pitch,0,5]));
}
export function device({L,W,T},r=0){return slab(L/2,0,P.rear,L,W,T,r);}
export const camera=({W})=>slab(21,W/2-19,1,36,35,6,6);
export function padding({L,W,T}) {
  const x=P.rear+T;
  return [
    // Two 2 mm rear-facing pads sit on the solid bed.
    ...[70,119].map(i=>slab(i,0,5,16,W-14,2)),
    // Fore and aft case ends. Side buttons must miss the four side pads.
    box(-2,0,-15,15,7,x),box(L,L+fill(L),-15,15,7,x),
    ...[24,L-21].flatMap(i=>signs.map(s=>slab(i,s*(47+W/2)/2,7,14,47-W/2,T))),
    // Screen rim contacts below both bridges.
    ...[35,99].flatMap(i=>signs.map(s=>slab(i,s*(W/2-4),x,12,6,24-x)))
  ];
}
export function bolts(hex=false){
  return centres.map(([x,y])=>({
    head:disk(x,y,3,7,4),shank:disk(x,y,7,4,30),
    washer:disk(x,y,29,9,.8),nut:disk(x,y,29.8,8.1,5,hex?6:48),
    driver:disk(x,y,-16,6,19),socket:disk(x,y,30,11.5,23)
  }));
}
// Coupon duplicates a length of the wall and the lid over the rear bolt.
const strip=box(158,190,44,61,-1,32);
export const samples=[tray.intersect(strip),lid.intersect(strip)];
export const parts=[
  ['tray',tray,'Camera end has the large open bay. Counterbores face the bed.'],
  ['lid',lid,'Two screen bridges and a closed tail.'],
  ['tail-spacer',block,'Optional. Quantity 0–4 from the sizing table.'],
  ['trial-wall',samples[0],'Bolt check, lower piece.'],
  ['trial-cap',samples[1],'Bolt check, upper piece.']
].map(([id,solid,description],i)=>({id,solid,description,qty:1,group:i<2?'Per handset':i===2?'One optional spacer per file':'Hardware check only'}));

