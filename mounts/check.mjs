import {strict as assert} from 'node:assert';
import {writeFileSync} from 'node:fs';
import {M,P,parts,box,rod,rail,bridge,low,pivot,post,clearWidth,rad} from './geometry.mjs';
import {jawSet,holder,phone,camera,cushions,hinge,physical,jawScrews,saddleScrews,
  saddleSet,pads,hardware,nominal,straps} from './assembly.mjs';
import {upperClearance} from './upper.mjs';

const fmt=n=>n.toFixed(2);
let tests=0;
function noClash(a,b,name) {
  const overlap=a.intersect(b);
  assert.equal(overlap.status(),'NoError',name);
  const volume=overlap.volume();
  assert(Math.abs(volume)<1e-4,name+' overlap '+volume+' mm³');
  overlap.delete();
  tests++;
}
function clearOf(shapes,other,msg) {
  for(const [i,s] of shapes.entries()) for(const [j,t] of other.entries())
    noClash(s,t,msg+' '+i+'/'+j);
}
function range(start,end,step=1) {
  return Array.from({length:Math.floor((end-start)/step)+1},(_,i)=>start+i*step);
}
export function check() {
  tests=0;
  let sections=0, unsupported=0;
  for (const {solid,id} of parts) {
    const {min,max}=solid.boundingBox();
    let prev;
    // At nominal layer centres test whether every new island is attached
    // to the previous slice. This deliberately does not assess bridges.
    for(let i=0;min[2]+(i+0.5)*0.20<max[2]-1e-5;i++){
      const section=solid.slice(min[2]+(i+0.5)*0.20);
      assert(section.area()>0,id+' blank slice '+i);
      if(prev) for (const island of section.decompose()){
        const match=island.intersect(prev);
        if(match.area()<=0) unsupported++;
        match.delete(); island.delete();
      }
      prev?.delete(); prev=section; sections++;
    }
    prev?.delete();
  }
  assert.equal(unsupported,0,'floating islands');
  const gauge=parts.find(s=>s.id==='floor-gap').solid;
  for(const [i,h] of [4,6,8,10,12].entries()){
    const column=gauge.intersect(box(10+20*i,0,10,1,1,22));
    assert.equal(column.boundingBox().max[2],h,'floor gauge height '+i);
  }
  console.log('Layer sections',sections);
  // Try actual cylinder and tool envelopes at every whole mm and use
  // conservative solid washers (including their otherwise empty bores).
  for(const L of range(...P.length)) {
    const jaws=jawSet({L});
    noClash(...jaws,'jaw pair '+L);
    clearOf(jaws,[rail],'arm/rail '+L);
    for(const group of jawScrews(L)){
      clearOf(Object.values(group),[rail,...jaws],'M4 '+L);
    }
  }
  let lensGap=100;
  const hingeParts=Object.values(hinge());
  for(const L of P.length) for(const H of P.height) for(const T of P.thickness){
    const f={...nominal,L,H,T};
    const jaws=jawSet(f),fixed=[rail,...jaws,...hardware(jawScrews(L))];
    const c=cushions(f),bands=straps(f),p=phone(f);
    clearOf([p,...c,...bands],fixed,'phone fit '+[L,H,T]);
    clearOf(c,[p,...bands],'liner fit');
    clearOf(bands,[p],'band fit');
    const obstruction=camera(f);
    for(const shape of [...fixed,...bands,...c]){
      lensGap=Math.min(lensGap,obstruction.minGap(shape,100));
    }
  }
  assert(lensGap>0);
  console.log('Jaws and bands. Camera margin',lensGap);
  for(const a of P.taper) for(const g of range(...P.gap,4)){
    const state={a,g};
    const jaws=saddleSet(state), liners=pads(state);
    noClash(...jaws,'cheek pair'); noClash(...liners,'foam pair');
    clearOf(jaws,[bridge],'cheek/bridge');
    clearOf(liners,[bridge,...jaws],'cheek liner');
    for(const screw of saddleScrews(g))
      clearOf(Object.values(screw),[bridge,...jaws,...liners],'M5 '+[a,g]);
  }
  console.log('Saddle and tools');
  const angles=range(P.down,P.up);
  // The maximum-height and thickest rectangular phone bound all smaller
  // cases. Padded end hooks tested at both extremes. Check socket access
  // at zero tilt (remove holder to adjust M4 or saddle bolts).
  let minZ=Infinity,sofaSpace=Infinity,postGap=Infinity;
  for(const L of P.length) {
    const f={...nominal,L,H:P.height[1],T:P.thickness[1]};
    const moving=M.union(holder(f));
    assert.equal(moving.status(),'NoError');
    for(const a of angles) {
      const now=pivot(moving,a);
      assert.equal(now.status(),'NoError');
      minZ=Math.min(minZ,now.boundingBox().min[2]);
      sofaSpace=Math.min(sofaSpace,36-now.boundingBox().max[1]);
      postGap=Math.min(postGap,now.minGap(post,10));
      clearOf([now],[bridge,low,...(a===0?hingeParts:physical(hinge()))],'tilt '+a);
      now.delete();
    }
  }
  clearOf(hingeParts,[bridge,low],'hinge/base');
  assert(postGap>1.8 && sofaSpace>5 && minZ>6.2);
  const over=upperClearance();
  for(const yaw of range(0,90,5)) for(const pitch of range(0,90,5)){
    const box3=box(0,0,0,180,25,95).rotate([pitch,0,yaw]).translate([0,0,-200]);
    const env=upperClearance({pitch,yaw});
    const {min,max}=box3.boundingBox();
    assert(Math.abs(env.lipToCage+100+max[2])<1e-5);
    assert(Math.abs(env.rearWallToCage-100+max[1])<1e-5);
    assert(Math.abs(env.widthAlongFascia-(max[0]-min[0]))<1e-5);
  }
  const sizes=P.taper.map(a=>'| '+a+'° | '+[22,62,102].map(d=>P.gap.map(g=>clearWidth(a,d,g).toFixed(1)).join('–')).join(' | ')+' |');
  writeFileSync('CHECKS.md',[
    '# Jonglage · Digital verification','',
    'Rebuild with `npm test`. See [PARTS.md](PARTS.md) for individual file readback and bed checks. All lengths are mm. Positive angles aim the rear camera up.','',
    '## Passed on the nominal model','',
    '- Floor gauge section heights 4, 6, 8, 10 and 12 mm measured at the centre of each 20 mm step.',
    '- '+sections+' horizontal sections across '+parts.length+' parts, sampled at 0.20 layer centres. Every section had area and each new island overlapped material on the preceding section. This is a geometric test. It does not generate toolpaths, test overhang quality or validate bridge spans.',
    '- '+tests+' pairwise solid intersection checks with a 0.0001 mm³ numerical volume threshold. Contacting faces are allowed. Dimensions and fasteners are nominal.',
    '- Length '+P.length.join('–')+' at 1 mm steps. Both jaw bodies, slots, Ø4 shafts, Ø7 × 4 heads, Ø9 washers, circumscribed nuts and Ø11 socket / Ø6 driver access before loading.',
    '- All eight size extremes of the rectangular phone, including liners and two 10 wide × 1.5 thick wrap envelopes centred at ±max(23, L/2 − 53). Each case included one example 35 × 34 × 4 rear island centred 21 from one end and 19 from the top. Minimum island-to-mount gap '+fmt(lensGap)+'. Actual lenses, field of view and buttons need checking.',
    '- Padded cheek pairs at '+P.taper.join('°, ')+'° for symmetric flange gaps '+P.gap.join('–')+' every 4. Includes four Ø5 shafts, Ø8.5 × 5 heads, Ø15 × 1.2 washers, nut envelopes, Ø13 socket and Ø7 driver access before the phone is fitted.',
    '- Tilt '+P.down+'° to +'+P.up+'° at 1° steps for both length limits at maximum height and thickness. Checked both bases, Ø6 through bolt, Ø18 outer washers, Ø20 friction disc and head/nut. Ø16 socket and Ø8 driver checked at zero tilt.',
    '- Minimum moving assembly height above deck '+fmt(minZ)+' vs 6.20 maximum saddle fastener height. Minimum post gap '+fmt(postGap)+' including the space occupied by the 2 mm friction disc. Minimum moving-part gap to an assumed vertical sofa plane 36 behind pivot '+fmt(sofaSpace)+'.',
    '- At the example upper position the cage has '+fmt(over.lipToCage)+' lip and '+fmt(over.rearWallToCage)+' rear margins. Box dimensions cross-checked against 361 pitch/yaw combinations. See [UPPER.md](UPPER.md) for assumptions.','',
    '## Uncompressed pad-to-pad opening','',
    'Depth is measured vertically below the underside of the bridge. These ranges correspond to the same 18–66 flange separation at each depth. Pick one gap that fits all depths. A 5 mm liner is measured perpendicular to each face. Edges of the liner are idealised as continuing planes.','',
    '| Cheek | At 22 | At 62 | At 102 |','|---|---|---|---|',...sizes,'',
    '## Limits','',
    'The model omits thread forms, soft-part compression, extra strap overlap and surface imperfections. Tool cylinders represent local working space. It cannot certify insertion paths for every tool, real post-print clearances, real upholstery shape, button placement, stability, friction, creep, vibration, heat, impacts or safe working load. The upper mount is a hardware brief and fit gauge only. No slicing, physical printing, load tests or installation have been performed.',''
  ].join('\n'));
  console.log('Checks passed',tests,{minZ,sofaSpace,postGap});
}

