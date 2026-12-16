import {strict as assert} from 'node:assert';
import {writeFileSync} from 'node:fs';
import {P,M,parts,signs,blocks,device,camera,padding,bolts,tray,lid,block,box,fill} from './model.mjs';
function centroid(shape){
  const {numProp:d,vertProperties:v,triVerts:t}=shape.getMesh();
  let volume=0,moment=0;
  for(let i=0;i<t.length;i+=3){
    const a=t[i]*d,b=t[i+1]*d,c=t[i+2]*d;
    const vol=(v[a]*(v[b+1]*v[c+2]-v[b+2]*v[c+1])+v[a+1]*(v[b+2]*v[c]-v[b]*v[c+2])+v[a+2]*(v[b]*v[c+1]-v[b+1]*v[c]))/6;
    volume+=vol;moment+=vol*(v[a]+v[b]+v[c])/4;
  }
  assert(Math.abs(volume-shape.volume())<.05);
  return moment/volume;
}
export function check(){
  let count=0,sections=0;
  function clear(a,b,name) {
    const overlap=a.intersect(b);
    assert.equal(overlap.status(),'NoError');
    const vol=overlap.volume();
    assert(Math.abs(vol)<.0001,name+' overlap '+vol);
    overlap.delete();count++;
  }
  for(const p of parts){
    const {min,max}=p.solid.boundingBox();
    let prev;
    for(let z=min[2]+.1;z<max[2];z+=.2){
      const layer=p.solid.slice(z);
      assert(layer.area()>0);
      if(prev)for(const piece of layer.decompose()){
        const match=piece.intersect(prev);
        assert(match.area()>0,p.id+' unsupported island at '+z);
        match.delete();piece.delete();
      }
      prev?.delete();prev=layer;sections++;
    }
    prev?.delete();
  }
  const hw=bolts();
  const base=[tray,lid];
  clear(tray,lid,'lid');
  for(const item of hw) for(const [name,solid] of Object.entries(item))
    for(const piece of base)clear(solid,piece,name);
  const xT=centroid(tray),xL=centroid(lid);
  assert(xT>P.edge && xL>P.edge && P.length[0]/2>P.edge);
  const under=box(P.edge,230,-100,100,-45,0);
  for(const p of base)clear(under,p,'reference edge');
  for(let L=136;L<=180;L++){
    const bs=blocks(L);
    const f={L,W:90,T:15};
    const filler=padding(f)[3];
    assert(fill(L)>=2&&fill(L)<12);
    for(const [i,s] of bs.entries())for(const other of [...base,device(f),filler,...bs.slice(0,i)])clear(s,other,'spacer '+L);
  }
  let cameraGap=50;
  for(const L of P.length) for(const W of P.width) for(const T of P.thickness){
    const f={L,W,T},pads=padding(f),island=camera(f);
    const assembly=[device(f),island,...pads,...blocks(L)];
    for(const [i,s] of assembly.entries()){
      for(const other of [...base,under,...assembly.slice(0,i)])clear(s,other,'fit '+[L,W,T]+' '+i);
      for(const item of hw)for(const screw of Object.values(item))clear(s,screw,'hardware/device');
    }
    cameraGap=Math.min(cameraGap,island.minGap(tray,50));
  }
  // 3 mm entrance pupil, 50 degree half-angle, 7 mm to bottom plane.
  const R=1.5+P.rear*Math.tan(50*Math.PI/180);
  for(const x of [8,46]) for(const y of [-36,36]){
    const cone=M.cylinder(P.rear,R,1.5,72).translate([x,y,0]);
    clear(tray,cone,'lens field');
    cone.delete();
  }
  const lensMargin=Math.min(8+2,58-46,47-36)-R;
  assert(lensMargin>0);
  const report=[
    '# Downview · CAD checks','',
    'See [PARTS.md](PARTS.md) for readback of both mesh formats, single-shell topology and bed placement.','',
    '- '+sections+' horizontal sections at 0.2 mm layer centres. Every new island overlaps the preceding section. Check counterbore bridges in the slicer.',
    '- '+count+' solid intersection checks, tolerance 0.0001 mm³. Includes the 8 size extremes, a 36 × 35 × 6 camera island centred 21 from the end and 19 from the side, pads, hardware, a level reference edge and end blocks. End block fit also tested for every whole mm length. Nearest example island-to-tray clearance '+cameraGap.toFixed(2)+' mm.',
    '- Four M4 × 30 fasteners. Tested Ø7 × 4 heads, Ø9 × 0.8 washers, Ø8.1 × 5 nut envelopes, Ø6 driver and Ø11.5 socket access. Top of thread is 37 mm above the base. Nominal projection beyond the nut is 2.2 mm.',
    '- The 60 × 94 optical bay clears the tested 50° half-angle cones from a 3 mm pupil at the four corners of x = 8–46 and y = ±36, at z = 7. Minimum theoretical edge clearance '+lensMargin.toFixed(2)+' mm. This narrow worst-case margin requires live testing. The calculation ends at the underside. The real panel, outer enclosure, window, focus, glare and distortion are separate.',
    '- Uniform-solid centroids from signed tetrahedra, measured from the phone’s camera end. Tray '+xT.toFixed(1)+' mm, lid '+xL.toFixed(1)+' mm. A uniform phone would centre at 68–90 mm. Relative to the 55 mm edge mark the smallest uniform phone has 13 mm of static inward margin. This is a geometric comparison only. Real weight distribution, panel motion, cable pull and impacts can override it.',
    '- These are fit checks. No slicing, printing, retention or impact test, material qualification, overhead rating or site approval has been performed.',''
  ].join('\n');
  writeFileSync('CHECKS.md',report);
  console.log({count,sections,xT,xL,cameraGap,lensMargin});
}

