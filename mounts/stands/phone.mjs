// One support, dimensions in mm. X across the side profile, Y up, Z along phone.
// Two faces of one spine provide space for the five retaining lips.
import {M,C,block,seatMark} from './common.mjs';
export const width=50,offset=28,depth=126,X=64,R=2.4,CY=53.6,H=CY+R,post=5.6;
export const example={L:159.8,W:74.5,T:8.4};
export const bed=15.8,rise=3;
const rad=a=>a*Math.PI/180;
const odd=i=>i%2===1;
export const centre=i=>odd(i)?-offset:offset;
export const slots=[null,...[10,20,30,40,50].map((deg,k)=>{
 const i=k+1,a=rad(deg),c=Math.cos(a),s=Math.sin(a),y=[4,5.6,6.8,9.6,15.2][k];
 const sign=odd(i)?1:-1,axis=odd(i)?X:X+post;
 // Local X increases toward the upright. The phone touches the round crown
 // tangentially and both perpendicular planes of the seat.
 const x=R-(R+(CY-y)*s)/c;
 const run=(CY+R*s-y)/c;
 const local=(u,v)=>[x+u*c+v*s,y-u*s+v*c];
 const map=([xx,yy])=>[axis+sign*xx,yy];
 const point=(u,v)=>map(local(u,v));
 const [lip,h]=local(-bed,0);
 return {i,a,deg,x,y,c,s,run,point,map,local,axis,sign,lip,h,floor:bed};
})];
function bank(index,len){
 const path=[[-len,0],[-len,3.8]];
 for(const i of index){
  const p=slots[i],q=slots[i+2];
  const {lip,h}=p,top=h+rise;
  if(q){
   q.side=(top-q.y)/q.c;
   const peak=q.local(0,q.side);
   if(q.side<3||peak[0]>lip-1.25)throw Error('Insufficient crest width '+i+' '+[q.side,lip-peak[0]]);
   path.push(q.local(0,q.side-.32),[peak[0]+.28,top]);
  }else{
   path.push([lip-2.85,top-3],[lip-2.5,top-.4],[lip-2.1,top]);
  }
  // 3 mm raised toe, with a 0.35 mm clipped edge on the phone side.
  path.push([lip-.35,top],[lip,top-.35],[lip,h],[p.x,p.y]);
 }
 const p=slots[index.at(-1)];
 p.side=4.4;
 const high=p.local(0,p.side);
 path.push(high,[0,high[1]],[0,CY]);
 for(let a=2;a<=90;a+=2)path.push([R-R*Math.cos(rad(a)),CY+R*Math.sin(rad(a))]);
 return path.map(p.map);
}
const outline=[...bank([5,3,1],X),...bank([4,2],depth-X-post).reverse()];
export const profile=new C([outline.reverse()]);
// Staggered seats. Extend only the centre spine between the two bases.
// In portrait-to-landscape rotation the rear camera is on the upper right
// when viewed from behind the device, looking directly at the lenses.
const rough=profile.extrude(width+2*offset).translate([0,0,-width/2-offset]);
const rect=(x0,x1,z0,z1,r)=>C.square([x1-x0-2*r,z1-z0-2*r],true).offset(r,'Round',2,48).translate([(x1+x0)/2,(z1+z0)/2]);
const shape=C.union([rect(0,X+post-.02,offset-width/2,offset+width/2,5),
 rect(X+.02,depth,-offset-width/2,-offset+width/2,5),
 rect(X+.02,X+post-.02,-offset,offset,1)]);
const plan=shape.extrude(80).rotate([-90,0,0]).translate([0,-1,0]);
const b=offset+width/2;
const top=new C([[[-b-.2,-10],[b+.2,-10],[b+.2,32],[b-8,H+1],[-b+8,H+1],[-b-.2,32]]])
 .offset(-2,'Round',2,48).offset(2,'Round',2,48).extrude(depth+5).rotate([0,90,0]).translate([-2,0,0]);
// Lower outside corner of the common spine is visible in steep shots.
// Recess it toward the centre and flare it gradually to retain a wide cap.
const window=new C([[[32,-1],[65,-1],[65,75],[50,75],[50,40],[32,10]]])
 .extrude(13.6).rotate([0,90,0]).translate([60,0,0]);
const cutouts=[window,window.mirror([0,0,1])];
const valley=[block(-1,2.4,-offset-13,X,35,26),block(X+post+1,2.4,offset-13,depth-X-post,35,26)];
// The arrowheads point at the low part of each seat, inside the stops.
const digits=C.union(slots.slice(1).map(p=>seatMark(p.i,13)
 .translate([p.point(-4,0)[0],-centre(p.i)]))).extrude(1).rotate([-90,0,0]).translate([0,1.8,0]);
export const foot=rough.intersect(plan).intersect(top).subtract(M.union([...valley,digits,...cutouts]));
export const parts=[{id:'phone',solid:foot.rotate([90,0,0]),qty:1,group:'One phone',description:'Flat base down. One piece, no assembly.'}];
export const pose=i=>slots[i];
export function orient(m,i){
 const {deg,x,y,sign,axis}=slots[i];
 const local=m.rotate([0,0,-deg]).translate([x,y,0]);
 return (sign<0?local.mirror([1,0,0]):local).translate([axis,0,centre(i)]);
}
export const phone=(i,f=example)=>orient(block(-f.T,0,-f.L/2,f.T,f.W,f.L),i);
