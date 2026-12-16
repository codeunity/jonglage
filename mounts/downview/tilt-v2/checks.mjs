import {strict as assert} from 'node:assert';
import {kit,turn,axleParts,solids,settings,base as frame,closure,left,right,H,rad,backings} from './tilt.mjs';
import {writeFileSync} from 'node:fs';
import {P,M,parts,signs,blocks,device,camera,padding,tray,lid,block,box,fill} from './model.mjs';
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
  for(const p of kit){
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
  const hw=closure();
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
  const devices=P.length.flatMap(L=>P.width.flatMap(W=>P.thickness.map(T=>({L,W,T}))));
  devices.push({L:159.8,W:74.5,T:8.4});
  for(const f of devices){
    const {L,W,T}=f,pads=padding(f),island=camera(f);
    if(L===159.8){
      for(const [i,pad] of pads.entries()){
        if(i<4)continue;
        const {min,max}=pad.boundingBox(),x=(min[0]+max[0])/2,y=(min[1]+max[1])/2;
        const s=Math.sign(y);
        const rigid=i<8?backings[0].solid.rotate([90*s,0,0]).translate([x,s*47,11.2]):
          backings[1].solid.translate([x,y,17.6]);
        const outside=rigid.subtract(pad);
        assert(Math.abs(outside.volume())<.0001,'backing outside pad');
        clear(rigid,device(f),'FE soft facing gap');
        assert(rigid.minGap(device(f),5)>=2.14);
      }
    }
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
  const arms=[left,right];
  for(const s of arms)for(const p of [tray,lid,...hw.flatMap(o=>Object.values(o))])clear(s,p,'cross arm');
  const moving=M.union([tray,lid,...arms,...solids(hw)]);
  const panel=box(-120,330,-51,310,-40,0);
  let gap=99,minZ=999,maxZ=0;
  for(let a=0;a<=135;a++){
    const tilted=turn(moving,a);
    gap=Math.min(gap,tilted.minGap(frame,10));
    minZ=Math.min(minZ,tilted.boundingBox().min[2]);maxZ=Math.max(maxZ,tilted.boundingBox().max[2]);
    clear(tilted,frame,'frame '+a);
    clear(tilted,panel,'edge '+a);
    if(settings.includes(a)){
      const fasteners=axleParts(a);
      for(const set of fasteners)for(const [key,p] of Object.entries(set)){
        clear(p,frame,key+' frame '+a);
        clear(p,tilted,key+' holder '+a);
      }
    }
    tilted.delete();
  }
  assert(gap>.49);
  // Rectangular pinhole frustum from the active lens. Slope edges are
  // specified along two perpendicular image axes, in the phone frame.
  const frustum=(a,x,y,z,h,v)=>{
    const points=[[x,y,z]];
    for(const i of signs)for(const j of signs)points.push([
      x+500*i*Math.tan(rad(h/2)),y+500*j*Math.tan(rad(v/2)),z-500]);
    return turn(M.hull(points),a);
  };
  const hits=(scene,p)=>{
    const o=scene.intersect(p);
    assert.equal(o.status(),'NoError');
    const hit=o.volume()>1e-5;
    o.delete();
    return hit;
  };
  const views=[];
  for(const a of settings){
    const staticParts=M.union([frame,...solids(axleParts(a))]);
    const obstruction=M.union([staticParts,turn(moving,a)]);
    for(const x of [10,44])for(const y of [-35,-10])for(const z of [1,7]){
      const ray=frustum(a,x,y,z,1,1);
      clear(obstruction,ray,'axis '+a);
      if(a>0)clear(panel,ray,'edge axis '+a);
      ray.delete();
    }
    const image=frustum(a,13,-26,1,70,50);
    const frameHit=hits(obstruction,image),panelHit=hits(panel,image);
    const m=a<90 ? 20/Math.cos(rad(a))+H*Math.tan(rad(a))-51 : Infinity;
    views.push('| '+(a-90)+'° | '+a+'° | '+(a<90?m.toFixed(1):'—')+' | '+(frameHit?'crop':'clear')+' | '+(panelHit?'crop':'clear')+' |');
    console.log(views.at(-1));
    assert(a===0||m>0);image.delete();obstruction.delete();staticParts.delete();
  }
  const report=[
    '# Downview Tilt V2 · CAD checks','',
    '0° is horizontal. Negative angles look down, positive angles look up. Distances are in mm. See [PARTS.md](PARTS.md) for per-file mesh checks and bed dimensions. The two grouped plates were also re-read and tested for unchanged meshes, transforms, bed bounds and separation.','',
    '- '+sections+' horizontal sections at 0.20 mm centres. Each new island overlaps the preceding section. Inspect bridges in the slicer, especially the screw seats and horizontal holes.',
    '- '+count+' solid intersection checks with a 0.0001 mm³ numerical volume threshold. All eight phone envelope extremes and the Galaxy S20 FE 5G body envelope were checked with pads, a generic 36 × 35 × 6 camera island, spacers, tray, lid and M4 hardware. Actual button and camera locations remain unverified. Example bump to tray gap '+cameraGap.toFixed(1)+'. End bar fit also checked at every whole mm length.',
    '- All eight rigid S20 FE backing pieces fit within their modelled pad envelopes and leave at least 2.14 mm to the nominal bare phone for soft material and adhesive.',
    '- M4 × 40 cap heads Ø7 × 4, Ø9 × 0.8 washers, Ø8.1 × 5 nut envelopes. M5 × 55 cap heads Ø8.5 × 5, Ø12 × 1.2 washers, Ø9.25 × 5 nut envelopes. Tested local tool diameters 6 / 11.5 for M4 and 7 / 13 for M5. Pivot and index seats checked at every setting.',
    '- Tilted shell, brackets and closure hardware swept at 1° steps from −90° through +45°. Closest frame gap '+gap.toFixed(2)+' at the sleeve ends. Height above bench '+minZ.toFixed(1)+' to '+maxZ.toFixed(1)+' across that sweep. The stand alone is about 154 high. Nominal fit leaves limited clearance for warp.',
    '- Optical check through tray alone with a 3 mm pupil at x = 8–46 and lateral ±36, z = 7. A 50° half-angle leaves just '+lensMargin.toFixed(2)+' theoretical margin at the worst corner. Check the real lens and case.','',
    '## Sightline at a low test edge','',
    'The feet are flush with a 40 thick test board. A central 1° cone cleared the frame at all settings at the eight corners of the lens range x = 10–44 from the short end, 10–35 toward play from the centreline and 1–7 above the underside. The centre also clears the board except at −90°, which needs an opening beneath the lens. The third column is the smallest calculated outward distance of a downward centre ray past the edge at bench level. Level and upward rays do not meet that plane.','',
    '| Elevation | From down | Edge margin | Stand | Board |','|---|---|---|---|---|',...views,'',
    'The final two columns test a sample 70° × 50° rectangular field at x = 13, 26 toward play and 1 above the underside. A crop means part of the frame is obscured, even with its centre clear. Actual lenses, head position, panel geometry and outer enclosure change the result.','',
    'These calculations do not validate grip, stability, sag, impact, sliced toolpaths, strength or overhead use. No physical tests or hardware approval.',''
  ];
  writeFileSync('CHECKS.md',report.join('\n'));
  console.log({sections,count,minZ,maxZ,gap,cameraGap});
}
