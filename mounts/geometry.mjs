// Jonglage / parametric mechanical model. Units mm, angles degrees.
// World: +X along the phone, -Y towards play, +Z up. Local origin of
// the holder = tilt bolt centre. Base coordinates share its XY location.
import mod from 'manifold-3d';
import {upper} from './upper.mjs';
export const api = await mod();
api.setup();
export const {Manifold:M, CrossSection:C} = api;
export const P = {
  length:[136,180], height:[64,90], thickness:[7,15],
  endPad:2, glassPad:2, throat:19, bottom:-12, pin:37, arm:65,
  axisZ:64, down:-20, up:30, floorT:4, deckT:8, setback:35,
  taper:[8,16,24], flange:8, depth:121, gap:[18,66], liner:5,
  jawBolt:28, m4:4.7, m5:5.7, m6:6.7
};
export const rad = a => a*Math.PI/180;
export const box = (x,y,z,w,d,h) => M.cube([w,d,h],true).translate([x,y,z]);
export const rect = (w,d,r=0,x=0,y=0) => (r ?
  C.square([w-2*r,d-2*r],true).offset(r,'Round',2,40) :
  C.square([w,d],true)).translate([x,y]);
export const slab = (x,y,z,w,d,h,r=0) => rect(w,d,r,x,y).extrude(h).translate([0,0,z-h/2]);
export const disc = (x,y,z,d,h,n=48) => M.cylinder(h,d/2,d/2,n,true).translate([x,y,z]);
export const along = (solid,axis) => axis==='x'?solid.rotate([0,90,0]):
  axis==='y'?solid.rotate([-90,0,0]):solid;
export const rod = (axis,x,y,z,d,h,n=48) => along(disc(0,0,0,d,h,n),axis).translate([x,y,z]);
export const sum = (...shapes)=>M.union(shapes.flat());
export const cut = (a,...b)=>M.difference([a,...b.flat()]);
export const both = [-1,1];
export const side = (part,s)=>s===1?part:part.rotate([0,0,180]);
export const yz = (poly,width,x=0)=>new C([poly],'Positive').extrude(width)
  .rotate([90,0,90]).translate([x-width/2,0,0]); // local XY -> YZ
const capsule = (axis,p,q,d,len) => M.hull([p,q].map(pos=>rod(axis,...pos,d,len)));
export const pivot = (part,angle)=>part.rotate([-angle,0,0]).translate([0,0,P.axisZ]);
const specs=[];
function add(group,id,solid,description,qty=1) {
  specs.push({id,solid,description,qty,group});
  return solid;
}
const common='Shared holder · one set per phone on either low base';
const trials='Small test prints · choose as needed';
const couch='Couch · bridge and ONE matching pair of cheeks';
const floor='Floor · one piece';

// The end with the U is the OUTSIDE end. Mirror to keep the shelf below
// the handset on both ends. Sockets are recessed on the glass side.
export function makeJaw(len=P.arm) {
  const shape=C.union([
    rect(len+6,8,2,(6-len)/2,4),
    rect(6,P.throat+12,1.9,3,(4-P.throat)/2),
    rect(15,5,2,-1.5,-P.throat-2.5)
  ]).simplify();
  // The foot catches the bottom even if the elastic grip of the liners
  // is lost. 2 mm padding on its top face sets the phone bottom at -12.
  const stock=shape.extrude(32).translate([0,0,-19]);
  const shelf=slab(-9,-8,-16.5,28,26,5,2);
  const blank=sum(stock,shelf);
  const cuts=both.flatMap(s=>[
    rod('y',-P.jawBolt,4,s*6.25,P.m4,12),
    rod('y',-P.jawBolt,2,s*6.25,8.8,6.4)
  ]);
  return cut(blank,cuts);
}
export const jaw=add(common,'jaw-right',makeJaw(),'Right when looking at the rear cameras. Shelf on bed.');
add(common,'jaw-left',jaw.mirror([1,0,0]),'Left when looking at the rear cameras. Shelf on bed.');
export function jawAt(s,L,shape=jaw) {
  return (s===1?shape:shape.mirror([1,0,0])).translate([s*(L/2+P.endPad),-P.pin,0]);
}
export const screwX=L=>L/2+P.endPad-P.jawBolt;
const slots=both.flatMap(s=>both.map(t=>capsule('y',
  [s*(screwX(P.length[0])-1),12,t*6.25],[s*(screwX(P.length[1])+1),12,t*6.25],P.m4,12)));
// Print the sliding face down. Stops keep the textile bands outside
// the hinge. Pin axis runs along X. No printed threads or snap locks.
const spine=rect(146,26,4).extrude(8).rotate([-90,0,0]).translate([0,8,0]);
const lug=sum(box(-7,(P.pin+14)/2,0,12,P.pin-14,26),rod('x',-7,P.pin,0,26,12));
const stops=both.map(s=>box(16*s,16.75,0,2.4,2.5,26));
export const rail=cut(sum(spine,lug,stops),slots,rod('x',-7,P.pin,0,P.m6,18)).translate([0,-P.pin,0]);
add(common,'tilt-rail',rail.rotate([90,0,0]),'Place the large flat slotted face on the bed.');
// Two post widths are tapered beneath the pivot. The 2 mm air space
// between ears is occupied by a removable fibre friction disc.
const root=M.hull([slab(7,0,-0.5,34,48,1,6),box(7,0,31,12,24,1)]);
export const post=cut(sum(root,box(7,0,P.axisZ/2,12,24,P.axisZ),rod('x',7,0,P.axisZ,24,12)),
  rod('x',7,0,P.axisZ,P.m6,18));
export const tongue=slab(0,30,-P.floorT/2,148,212,P.floorT,14);
export const low=add(floor,'floor-sled',sum(tongue,post),'4 mm tongue toward the sofa. Pivot faces the room side of the tongue.');
// Saddle bolts pass from above into the OUTBOARD flange of each cheek.
export const boltOffset=27, boltX=42;
export const slotY=g=>g/2+boltOffset;
const deck=slab(0,-P.setback,-P.deckT/2,114,154,P.deckT,10);
const deckSlots=both.flatMap(s=>both.map(t=>capsule('z',
  [s*boltX,-P.setback+t*slotY(P.gap[0]),-4],[s*boltX,-P.setback+t*slotY(P.gap[1]),-4],P.m5,12)));
export const bridge=add(couch,'saddle-bridge',sum(cut(deck,deckSlots),post),'Centre over the seam. The longer half points towards play.');
// Cheek section coordinates = [outward, up]. Flange top is zero.
// The 32 x 6 slot belongs at the bottom, below the cushion pad.
export const slope=a=>Math.tan(rad(a));
export const face=(a,d)=>(d-P.flange)*slope(a);
export const clearWidth=(a,d,g)=>g+2*(face(a,d)-P.liner/Math.cos(rad(a)));
export function cheek(a,trial=false) {
  const t=P.flange,D=P.depth,k=face(a,D), width=trial?3:104;
  const section=[[0,0],[0,-t],[k,-D],[k+6.6,-D],[6.6,-t],[40,-t],[40,0]];
  const blank=yz(section,width);
  if(trial) return blank;
  const strap=capsule('y',[-13,face(a,D-10)+3,-D+10],[13,face(a,D-10)+3,-D+10],6,36);
  return cut(blank,strap,both.map(s=>disc(s*boltX,boltOffset,-4,P.m5,12)));
}
export const cheeks=new Map();
for (const a of P.taper) {
  const solid=cheek(a);
  cheeks.set(a,solid);
  add(couch,'cheek-'+a,solid.rotate([0,-90,0]),a+'° wall with tie slot. Print only the selected slope.',2);
  add(trials,'slope-'+a,cheek(a,true).rotate([0,-90,0]),'Thin '+a+'° profile. Compare with upholstery.');
}
export const cheekAt=(s,g,shape)=>side(shape.translate([0,g/2,0]),s).translate([0,-P.setback,-P.deckT]);
export const liner=a=>box(0,0,0,94,P.liner,80/Math.cos(rad(a))).translate([0,-P.liner/2,0])
  .rotate([a,0,0]).translate([0,face(a,62),-62]);
const testJaw=makeJaw(39);
add(trials,'jaw-test',testJaw,'Full throat and both M4 counterbores. Discard after testing.');
// Small plate prints a vertical slot, a vertical hole and a cross-hole in
// the same orientations as the rail, deck and pivot respectively.
const sample=slab(0,0,4,50,24,8,3);
add(trials,'bolt-test',cut(sum(sample,box(16,0,13,12,20,16)),
  capsule('z',[-18,4,4],[1,4,4],P.m4,12),disc(-9,-5,4,P.m5,12),
  rod('x',16,-4.5,14,P.m6,18),rod('x',16,4.5,14,P.m5,18)),'Try M4 in slot, M5 through plate and ear, M6 across ear.');
const stepHeights=[4,6,8,10,12];
const steps=stepHeights.map((h,i)=>slab(50+10*i,0,h/2,100-20*i,18,h,2));
add(trials,'floor-gap',sum(steps),'Insert thin end first. Five 20 mm steps from 4 to 12 mm.');
export const gauges=upper(api);
specs.push(...gauges.map(g=>({...g,group:'High position · measurement only'})));
export const parts=specs;

