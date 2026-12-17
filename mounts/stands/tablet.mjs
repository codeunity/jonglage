import {strict as assert} from 'node:assert';
import {M,C,seatMark} from './common.mjs';

// All dimensions in mm. X runs from the outer toe toward the rear brace.
// Y is vertical, Z runs along the long edge of a landscape tablet.
// Solve the simultaneous contacts at the lip, inner ramp and round crown.
// In the seat frame, u points through the tablet toward the backrest and
// v runs up the tablet at the engraved angle. d is its actual tilt correction.
const rad=Math.PI/180, cos=Math.cos, sin=Math.sin;
export function seat(p,t,r=0){
  assert(t>=6.5 && t<=11 && r>=0 && r<=t/2);
  const {beta,gamma,back,lip,run,radius}=p;
  const ca=cos(beta),sa=sin(beta),cb=cos(gamma),sb=sin(gamma);
  const det=ca*sb+sa*cb;
  function trial(d){
    const c=cos(d),s=sin(d);
    const A=lip*ca+r+(t-2*r)*cos(beta+d),B=back*cb-r;
    const qu=(A*sb+B*sa)/det,qv=(A*cb-B*ca)/det;
    const u=qu+r*(c-s),v=qv-r*(s+c);
    const err=(radius-u)*c-(run-v)*s-radius;
    return {u,v,d,err,contact:(radius-u)*s+(run-v)*c,frontV:qv+(t-2*r)*s-r*sa,backV:qv+r*sb};
  }
  let lo=-beta,hi=gamma;
  for(let n=0;n<45;n++){
    const mid=(lo+hi)/2;
    if(trial(mid).err>0)lo=mid;else hi=mid;
  }
  const f=trial((lo+hi)/2);
  assert(Math.abs(f.err)<1e-8 && f.frontV>0 && f.frontV<p.depth && f.backV>0 && f.backV<p.ramp);
  const deg=p.deg+f.d/rad,origin=p.point(f.u,f.v);
  const orient=m=>m.rotate([0,0,-deg]).translate([...origin,0]);
  return {...f,deg,origin,orient};
}
export function tablet(){
 const cy=115,radius=4,half=55,centreGap=33,rear=22,base=4.4;
 const slots=[6,8,11,18,34].map((y,k)=>{
   const deg=(k+1)*10,a=deg*rad,c=cos(a),s=sin(a);
   // Front wall leans over the edge. The opposite ramp opens toward
   // the backrest so thicker bodies settle higher without a separate insert.
   const beta=Math.max(3,deg-41)*rad,gamma=33*rad;
   const lip=-8.4,back=-4.9,depth=[18,18,18,22,18][k],ramp=k===4?13.5:14.5;
   const run=(cy+radius*s-y)/c;
   const x=radius-radius*c-run*s;
   const point=(u,v)=>[x+u*c+v*s,y-u*s+v*c];
   const root=point(lip,0),tip=point(lip-Math.tan(beta)*depth,depth);
   const heel=point(back,0),shoulder=point(back+Math.tan(gamma)*ramp,ramp);
   const slope=(tip[0]-root[0])/(tip[1]-root[1]);
   assert(slope>0 && slope<.94,'lip overhang '+slope);
   return {i:k+1,deg,c,s,x,y,radius,beta,gamma,lip,back,run,point,tip,root,heel,shoulder,depth,ramp};
 });
 const front=Math.floor(slots.at(-1).root[0]-12);
 const path=[[front,0],[front,base],[front+5.25,base]];
 for(const p of slots.toReversed()){
    const [tx,top]=p.tip, next=slots[p.i];
    if(next){
      const [start,y]=next.shoulder;
      const x=start+[.2,2.4,2.8,0][p.i-1];
      p.neck=tx-x;
      assert(p.neck>3.6 && top-y>.6,'short tooth '+p.deg+' / '+[p.neck,top-y]);
      path.push([x,top-.5],[x+.5,top]);
    } else {
      path.push([p.root[0]-7,top-5],[tx-7,top-.8],[tx-6,top]);
    }
    path.push([tx-.6,top+.55],p.tip,p.root,p.heel,p.shoulder);
 }
 path.push([0,slots[0].shoulder[1]],[0,cy]);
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
    .translate([(p.tip[0]+p.shoulder[0])/2,0]))).extrude(1.3).rotate([-90,0,0]).translate([0,base-.8,0]);
 const foot=M.union([slab,side,side.mirror([0,0,1])]).intersect(boundary).subtract(marks);
 const part={id:'tablet-universal',solid:foot.rotate([90,0,0]),qty:1,group:'Tablet',
    description:'One tapered stand for 6.5–11 mm total thickness. Slide in along the selected tilt.'};
 return {foot,profile,slots,base,centreGap,front,rear,half,cy,part};
}
