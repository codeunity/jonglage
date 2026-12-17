import {strict as assert} from 'node:assert';
import {writeFileSync as write} from 'node:fs';
import {M,block} from './common.mjs';
import {foot,parts,pose,X,H,CY,R,orient,example,phone,slots,bed,rise,depth,centre} from './phone.mjs';
function clear(m,label){
 const ov=foot.intersect(m),v=ov.volume();
 assert(ov.status()==='NoError'&&Math.abs(v)<.0001,label+' overlap '+v);
 ov.delete();
}
export function check(verify=false){
 let prev,sections=0;
 for(let h=.1;h<H;h+=.2){
  const layer=parts[0].solid.slice(h);
  if(prev){
    assert(layer.subtract(prev.offset(.15,'Round',2,16)).area()<.001,'overhang '+h);
    for(const a of layer.decompose())assert(a.intersect(prev).area()>.0001,'island '+h);
  }
  assert(layer.area()>0);prev=layer;sections++;
 }
 assert.equal(foot.decompose().length,1);
 const polygons=[[[4,-21],[59,-21],[68,-3],[68,21],[4,21]],
   [[-122,-21],[-74.5,-21],[-66,-3],[-66,21],[-122,21]]];
 for(const i of [1,2]){
   const sign=pose(i).sign;
   for(const [x,z] of polygons[i-1])
    assert(foot.intersect(block(sign*x-.5,0,centre(i)+sign*z-.5,1,1,1)).volume()>.999,'footprint '+[x,z]);
 }
 const fs=[example,{L:144.7,W:70.4,T:8},{L:163,W:77.6,T:8.25}];
 for(const L of [140,180])for(const W of [65,77,89])for(const T of [7,9,10.5,12,15])fs.push({L,W,T});
 const results=[];
 let minX=Infinity,minUpper=Infinity,minLower=Infinity,minSeat=Infinity,minTrial=Infinity;
 for(const i of [1,2,3,4,5]){
  let count=0,lo=90,hi=0;
  for(const f of fs){
   const {L,W,T}=f,p=pose(i,f),{x,y,c,s,deg,run}=p;
   const body=phone(i,f);
   clear(M.hull([body,body.translate([0,95,0])]),'insertion '+JSON.stringify([i,f]));
   const edge=d=>d*p.sign>0?-L/2:L/2-36;
   for(const d of [1,-1]){
     const bump=orient(block(d===1?0:-T-6,W-50,edge(d),6,50,36),i);
     clear(M.hull([bump,bump.translate([0,95,0])]),'camera insertion');
   }
   const cg=(W*s-T*c)/2;
   const globalX=p.axis+p.sign*(x+cg);
   const poly=polygons[p.sign>0?0:1];
   poly.forEach(([xa,za],k)=>{
     const [xb,zb]=poly[(k+1)%poly.length],dx=xb-xa,dz=zb-za;
     minX=Math.min(minX,(-dx*za-dz*(p.sign*globalX-xa))/Math.hypot(dx,dz));
   });
   assert(minX>0);
   // Translate out along the sloped seat. Capture should occur after the
   // unused part of the 15.8 mm floor has been traversed. Check each rail.
   const slide=d=>body.translate([-p.sign*d*c,d*s,0]);
   clear(slide(bed-T-.05),'approach');
   const beyond=slide(bed-T+.65);
   for(const z of [-20,20]){
    const rail=block(-1,-1,centre(i)+z-1,depth+2,H+2,2);
    for(const dy of [0,1,2])assert(foot.intersect(rail).intersect(beyond.translate([0,dy,0])).volume()>.002,'lip missed '+[i,T,dy,z]);
   }
   clear(beyond.translate([0,rise+.5,0]),'lift over shoulder');
   if(i){
    // The local axes are n = (c,-s) across the phone and v = (s,c)
    // up its side. A base reaction +c*v acts at distance u from the corner.
    // Two perpendicular reactions -s*n distributed over heel and top cap.
    const {floor,side,point}=slots[i];
    const [tx,ty]=point(0,run);
    assert(Math.abs((tx-p.axis)*p.sign-R+R*c)<1e-6&&Math.abs(ty-CY-R*s)<1e-6&&run<W);
    const heel=1.2;
    const minU=Math.max(1.2,(s*heel-cg)/c);
    const maxU=Math.min(Math.min(T-1.2,floor-.2),(s*run-cg)/c);
    assert(maxU>minU);
    const u=(minU+maxU)/2;
    const upper=(cg+u*c-s*heel)/(run-heel);
    assert(upper>0&&upper<s);
    assert(Math.abs(cg+u*c-upper*run-(s-upper)*heel)<1e-8);
    minUpper=Math.min(minUpper,upper);minLower=Math.min(minLower,s-upper);
    minSeat=Math.min(minSeat,floor,side);
    minTrial=Math.min(minTrial,maxU-1.2);
    // Verify solid material immediately behind each reaction point, on
    // both support strips. The cap contacts in the middle.
    for(const z of [-19,19]){
      for(const patch of [block(-u-.1,-.15,z,.2,.15,1),block(0,heel-.1,z,.15,.2,1)]){
        assert(orient(patch,i,f).intersect(foot).volume()>.0299);
      }
    }
    assert(orient(block(.02,run-.05,-1,.1,.1,2),i,f).intersect(foot).volume()>.0199);
   }
   count++;lo=Math.min(lo,deg);hi=Math.max(hi,deg);
  }
  const lens=[];
  for(const d of [1,-1]){
   const cone=(ys,zs,h,v,x0)=>orient(M.hull(ys.flatMap(y=>zs.flatMap(distance=>{
      const z=-d*pose(i).sign*distance;
      return [[x0,y,z],...[-1,1].flatMap(a=>[-1,1].map(b=>[x0+d*205,y+a*205*Math.tan(v*Math.PI/360),z+b*205*Math.tan(h*Math.PI/360)]))];
   }))),i);
   clear(cone([example.W-13],[example.L/2-13],70,50,d>0?3:-example.T-3),'example '+d*i);
   clear(cone([52,89],[44,90],80,65,d>0?0:-7),'envelope '+d*i);
   lens.push('clear');
  }
  results.push('| '+i+' | '+count+' | '+pose(i,example).deg.toFixed(1)+'° | '+lo.toFixed(1)+'–'+hi.toFixed(1)+'° | '+lens.join(' / ')+' |');
 }
 console.log({sections,minX,minUpper,minLower,minSeat,minTrial,results});
 if(!verify)write('PHONE.md',`# Phone stand verification

[Mesh and bed report](PARTS.md). ${sections} nonempty layers sampled every 0.20 mm, with no unsupported islands. Each layer above the first falls within 0.15 mm horizontally of material in the preceding layer. Slice again in Studio.

| Seat | Bodies | S20 FE | Sample angles | View down / up |
|---|---|---|---|---|
${results.join('\n')}

All 165 vertical insertion sweeps clear in this rigid model. Checked rectangular bodies 140 and 180 mm long, widths 65, 77 and 89 mm, thicknesses 7, 9, 10.5, 12 and 15 mm, plus nominal Pixel 5, S20 FE and iPhone 16 Pro Max body sizes. The angle calculations assume flat phone faces fully seated at the indicated corner. Each of the two seat faces has at least ${minSeat.toFixed(2)} mm nominal contact length available. Both directions also cleared a separate insertion sweep for a 6 mm camera projection covering 36 × 50 mm in the upper-right corner as seen from the back.

## What the camera sees

For each seat and direction, we checked the full 80° horizontal × 65° vertical rectilinear field against the stand. The solid swept view extends 205 mm, covering the whole base. Lens centres span 52–89 mm above the low edge along the phone face, 44–90 mm from the phone midpoint toward the upper right as viewed from the back. Each phone is centred on the selected group of grooves. Origins start flush on the backrest side when aiming down and 7 mm out on the opposite side when aiming up. A lens projecting farther along the same axis sees a subset of the tested region within reach of the stand. Also checked a 70° × 50° field, 13 mm from the high and side edges and 3 mm proud on an S20 FE sized body. These are geometric assumptions. No physical camera measurement, phone specification for field of view, stabilisation, lens switching, tabletop or other scenery is included.

At each angle the simulated phone slides outward at constant pitch to within 0.05 mm of the new lip without interference. At 0.65 mm past the lip plane both rails block the simulated body at 0, 1 and 2 mm of additional vertical lift. At 3.5 mm lift that same position clears. These are geometry checks, not a required lift distance for all possible motions. The test does not model an impact, rotation, elastic deflection, lateral travel or rolling over a rounded corner.

The phone alone, with centre of mass at the geometric centre, projects at least ${minX.toFixed(1)} mm inside a conservative support polygon beneath the selected grooves. The corners of each polygon were verified against the bottom of the mesh. For each tilted case we found positive contact reactions satisfying two-dimensional equilibrium on the sloped bottom and side of the recess and on the rounded backrest, without requiring friction. Allowed a 1.2 mm exclusion at phone corners for the reaction points. For some bodies the upper or lower reaction approaches zero, so small changes in geometry or weight distribution may cause rocking. These checks assume sharp phone edges, no button interference and a rigid level table. They exclude vibration, edge radii, printer tolerances, cables, impacts, sliding and off-centre devices. The earlier phone print worked for its owner. This revision adds engraved placement arrows. No load test or safety rating.\n`);
}
