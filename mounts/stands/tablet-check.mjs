import {strict as assert} from 'node:assert';
import {M,C,block} from './common.mjs';

import {seat} from './tablet.mjs';

function reactions(p,pose,t,r,W){
  // In the device frame the two lower contacts act through the edge
  // radius centres. Set gravity to one and balance the three normals.
  const a=p.beta+pose.d,b=p.gamma-pose.d;
  const ca=Math.cos(a),sa=Math.sin(a),cb=Math.cos(b),sb=Math.sin(b);
  const c=Math.cos(pose.deg*Math.PI/180),s=Math.sin(pose.deg*Math.PI/180);
  function at(hook){
    const ramp=(c-hook*sa)/sb;
    const crown=s+hook*ca-ramp*cb;
    const torque=(t*c-W*s)/2-hook*((t-r)*sa+r*ca)+ramp*r*(cb-sb)+pose.contact*crown;
    return {hook,ramp,crown,torque};
  }
  const m=at(0).torque;
  return at(m/(m-at(1).torque));
}

// Static checks for the supported landscape body. No value here is a proof load.
export function checkTablet(model){
 const {slots,foot,half,front,rear,part,cy}=model;
 const rows=[];
 const overlap=m=>{
   const v=foot.intersect(m);
   assert.equal(v.status(),'NoError');
   return Math.abs(v.volume());
 };
 assert.equal(foot.decompose().length,1);
 for(const x of [front+5,rear-5])for(const z of [-half+5,half-5])
   assert(overlap(block(x-.5,0,z-.5,1,1,1))>.999,'footprint');
 let prev,sections=0;
 for(let h=.1;h<cy+4-1e-5;h+=.2){
   const layer=part.solid.slice(h);
   assert(layer.area()>0);
   if(prev){
     assert(layer.subtract(prev.offset(.195,'Round',2,16)).area()<.001,'overhang at '+h);
     for(const a of layer.decompose())assert(a.intersect(prev).area()>.0001,'island '+h);
   }
   prev=layer;sections++;
 }
 for(const p of slots){
   let margin=Infinity,low=Infinity,high=0,count=0;
   const {i}=p;
   for(let t=6.5;t<=11;t+=.5)for(const r of [0,2.8]){
     const pose=seat(p,t,r),{origin:[x],orient,deg}=pose;
     const c=Math.cos(deg*Math.PI/180),s=Math.sin(deg*Math.PI/180);
     low=Math.min(low,deg);high=Math.max(high,deg);
     const shift=(u,v)=>[u*c+v*s,-u*s+v*c,0];
     const sweep=m=>M.hull([m,m.translate(shift(0,200))]);
     const label=[i,t,r].join('/');
     const W=176,L=265;
     const shape=r?C.square([t-2*r,W-2*r],true).offset(r,'Round',2,96).translate([-t/2,W/2]):C.square([t,W]).translate([-t,0]);
     const body=orient(shape.extrude(L).translate([0,0,-L/2]));
     assert(overlap(sweep(body))<.0001,'angled entry '+label);
     for(const d of [1,-1]){
       const camera=orient(block(d>0?0:-t-6,165.8-35,254.3/2-35,6,46,41));
       assert(overlap(sweep(camera))<.0001,'camera bump '+i);
       const rays=[];
       for(const y of [165.8-24,W-10])for(const z of [254.3/2-24,L/2-10]){
         const u=d>0?0:-t;
         rays.push([u,y,z]);
         for(const a of [-1,1])for(const b of [-1,1])
           rays.push([u+d*300,y+a*300*Math.tan(32.5*Math.PI/180),z+b*300*Math.tan(40*Math.PI/180)]);
       }
       assert(overlap(orient(M.hull(rays)))<.0001,'camera field '+d*i);
     }
     for(const z of [-45,43]){
        const sample=orient(shape.extrude(2).translate([0,0,z]));
        assert(overlap(sample.translate(shift(-2,0)))>.2,'outward stop '+label);
        assert(overlap(M.hull([sample,sample.translate([0,32,0])]))>.01,'vertical escape '+label);
        // Probe behind each predicted bearing point, including rounded edges.
        for(const [u,v] of [[p.lip-Math.tan(p.beta)*pose.frontV-.06,pose.frontV],
             [p.back+Math.tan(p.gamma)*pose.backV+.06,pose.backV]]){
           const [a,b]=p.point(u,v);
           assert(overlap(block(a-.005,b-.005,z,.01,.01,2))>.00019,'lower contact '+label);
        }
        assert(overlap(orient(block(.02,pose.contact-.05,z,.1,.1,2)))>.0199,'crown '+label);
     }
     for(const height of [165.8,W]){
       const {hook,ramp,crown,torque}=reactions(p,pose,t,r,height);
       assert(hook>0 && ramp>0 && crown>0 && Math.abs(torque)<1e-7 && pose.contact<height,label);
       const cx=x+(height*s-t*c)/2;
       margin=Math.min(margin,cx-front-5,rear-5-cx,half-5);
       assert(margin>20,'centre of mass '+label);
     }
     count++;
   }
   rows.push({angle:p.deg,margin,low,high,count});
 }
 return {id:part.id,sections,rows};
}
