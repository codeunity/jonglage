import {strict as assert} from 'node:assert';
import {M,C,block} from './common.mjs';

// Static checks for the supported landscape body. No value here is a proof load.
export function checkTablet(model){
 const {thickness:T,slots,foot,half,front,rear,part,cy}=model;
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
   const {i,c,s,x,run,orient}=p;
   let margin=Infinity,low=1,high=0;
   const shift=(u,v)=>[u*c+v*s,-u*s+v*c,0];
   for(const [W,L,t] of T===6.5?[[165.8,254.3,T]]:[[165.8,254.3,T],[176,265,T],[176,265,T-.5]]){
     const phone=orient(block(-t,0,-L/2,t,W,L));
     const sweep=m=>M.hull([m,m.translate(shift(0,200))]);
     assert(overlap(sweep(phone))<.0001,'angled entry '+i);
     for(const d of [1,-1]){
       const camera=orient(block(d>0?0:-t-6,W-35,L/2-35,6,35,35));
       assert(overlap(sweep(camera))<.0001,'camera bump '+i);
       const rays=[];
       for(const y of [W-24,W-10])for(const z of [L/2-24,L/2-10]){
         const u=d>0?0:-t;
         rays.push([u,y,z]);
         for(const a of [-1,1])for(const b of [-1,1])
           rays.push([u+d*300,y+a*300*Math.tan(32.5*Math.PI/180),z+b*300*Math.tan(40*Math.PI/180)]);
       }
       assert(overlap(orient(M.hull(rays)))<.0001,'camera field '+d*i);
     }
     // A rounded edge makes vertical escape easier. Check both rails separately.
     const r=2.8;
     const rounded=C.square([t-2*r,W-2*r],true).offset(r,'Round',2,64).translate([-t/2,W/2]);
     for(const z of [-45,43]){
        const sample=orient(rounded.extrude(2).translate([0,0,z]));
        const outward=sample.translate(shift(-5,0));
        assert(overlap(outward)>.2,'outward stop '+[i,t,z]);
        assert(overlap(M.hull([sample,sample.translate([0,32,0])]))>.01,'vertical escape '+[i,t,z]);
        assert(overlap(sweep(sample))<.0001,'rounded insertion');
     }
     // The idealised sharp-edged tablet rests on its bottom at mid-thickness.
     // Resolve gravity into the seat axes, then balance moments about the heel.
     const heel=3.1,cap=s*(W/2-heel)/(run-heel);
     assert(cap>0 && s-cap>0 && run<W);
     assert(Math.abs(t*c/2+((W*s-t*c)/2)-cap*run-(s-cap)*heel)<1e-7);
     for(const z of [-45,43]){
       for(const patch of [block(-t/2-.1,-.12,z,.2,.12,2),block(0,heel-.1,z,.12,.2,2),block(.01,run-.05,z,.12,.1,2)])
         assert(overlap(orient(patch))>patch.volume()*.99,'bearing patch '+i);
     }
     const cx=x+(W*s-t*c)/2;
     margin=Math.min(margin,cx-front-5,rear-5-cx,half-5);
     low=Math.min(low,s-cap);high=Math.max(high,cap);
     assert(margin>20,'centre of mass');
   }
   rows.push({angle:p.deg,margin,low,high,run});
 }
 return {id:part.id,sections,rows};
}
