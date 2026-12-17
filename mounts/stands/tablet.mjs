import {strict as assert} from 'node:assert';
import {M,C,seatMark} from './common.mjs';

// All dimensions in mm. X runs from the outer toe toward the rear brace.
// Y is vertical, Z runs along the long edge of a landscape tablet.
export function tablet(thickness=6.5){
 assert(thickness>=6.5 && thickness<=12,'Use a measured thickness of 6.5 to 12 mm');
 const gap=thickness+1, cy=96+3*(thickness-6.5), radius=4;
 const depth=14, half=55, centreGap=33, rear=27, base=4.4;
 const slots=[6,8,11,18,24+1.65*(thickness-6.5)].map((y,k)=>{
   const deg=(k+1)*10,a=deg*Math.PI/180,c=Math.cos(a),s=Math.sin(a);
   // The tablet bears against the inside corner and the round crown.
   const run=(cy+radius*s-y)/c;
   const x=radius-radius*c-run*s;
   const point=(u,v)=>[x+u*c+v*s,y-u*s+v*c];
   // Inset the end of the nose. Keep its underside printable from the
   // bottom up. At 50 degrees the opening is narrowest near the root.
   const delta=[1.8,1.8,1.5,.15,-2.4][k];
   const floor=gap+Math.max(delta,0);
   const root=point(-floor,0),tip=point(-floor+delta,depth);
   const slope=(tip[0]-root[0])/(tip[1]-root[1]);
   assert(slope>0 && slope<.94,'lip overhang '+slope);
   const orient=m=>m.rotate([0,0,-deg]).translate([x,y,0]);
   return {i:k+1,deg,c,s,x,y,point,root,tip,floor,run,orient};
 });
 const front=Math.floor(slots.at(-1).root[0]-12);
 const path=[[front,0],[front,base],[front+5.25,base]];
 for(const p of slots.toReversed()){
    const [tx,top]=p.tip, next=slots[p.i];
    if(next){
      const side=(top-next.y)/next.c,peak=next.point(0,side);
      p.neck=tx-peak[0];
      assert(p.neck>3.6 && side>6,'short tooth '+p.deg+' / '+p.neck);
      path.push(next.point(0,side-.75),[peak[0]+.65,top]);
    } else {
      path.push([p.root[0]-7,top-5],[tx-7,top-.8],[tx-6,top]);
    }
    path.push([tx-.6,top+.55],p.tip,p.root,[p.x,p.y]);
 }
 const first=slots[0],heel=first.point(0,11);
 path.push(heel,[0,heel[1]],[0,cy]);
 for(let j=2;j<=180;j+=2){
    const t=j*Math.PI/180;
    path.push([radius-radius*Math.cos(t),cy+radius*Math.sin(t)]);
 }
 path.push([8,cy-9],[rear-3,base],[rear,base],[rear,0]);
 // Round exposed tooth tips while keeping the concave seating corners square.
 const softened=path.flatMap(([x,y],j)=>{
   if(!j || y<=base || y>cy-10)return [[x,y]];
   const arm=([a,b])=>{
     const dx=a-x,dy=b-y,scale=Math.min(.44,1.3/Math.hypot(dx,dy));
     return [dx*scale,dy*scale];
   };
   const [ax,ay]=arm(path[j-1]),[bx,by]=arm(path[j+1]);
   if(ax*by-ay*bx<.001)return [[x,y]];
   return Array.from({length:9},(_,i)=>{
     const u=(1-i/8)**2,v=(i/8)**2;
     return [x+ax*u+bx*v,y+ay*u+by*v];
   });
 });
 const profile=new C([softened.toReversed()]);
 const side=profile.extrude(half-centreGap).translate([0,0,centreGap]);
 // Round the four corners in plan. Keep the two braces connected by a
 // full-width sole and the engraved index in the middle.
 const plan=C.square([rear-front-10,2*half-10],true).offset(5,'Round',2,48)
    .translate([(front+rear)/2,0]);
 const slab=plan.extrude(base).rotate([-90,0,0]);
 const boundary=plan.extrude(cy+6).rotate([-90,0,0]);
 const marks=C.union(slots.map(p=>seatMark(p.i,centreGap)
    .translate([p.tip[0]+gap*.5/p.c,0]))).extrude(1.3).rotate([-90,0,0]).translate([0,base-.8,0]);
 const foot=M.union([slab,side,side.mirror([0,0,1])]).intersect(boundary).subtract(marks);
 const id=thickness===6.5?'tab-s9-fe':'tab-s9-fe-'+thickness.toString().replace('.','p')+'mm';
 const part={id,solid:foot.rotate([90,0,0]),qty:1,group:'Tablet · choose one fit',
    description:'For '+thickness+' mm total thickness. Slide in along the selected tilt.'};
 return {foot,profile,slots,thickness,depth,base,centreGap,front,rear,half,cy,gap,part};
}
