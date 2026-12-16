/**
 * Jonglage | upper fit gauge. Handheld only. Never attach a load to it.
 * XY is a side view, X toward play and Y up. For a 100 mm fascia, (0,0)
 * is its inner lower edge. Z is stock thickness. All dimensions in mm.
 */
export function upper({ Manifold: M, CrossSection: C }) {
  const stock = 3, relief = 0.6;
  const centre = [-40, -100], pitch = 25;
  const rect = (l, b, r, t) => C.square([r-l, t-b]).translate([l,b]);
  const rounded = (l,b,r,t,d=2) =>
    rect(l+d,b+d,r-d,t-d).offset(d, 'Round', 2, 24);
  // A generous straight edge faces the fascia. The 80 x 80 frame is the
  // cavity test. A 5 mm top rail plus the 60 x 40 window represent the
  // maximum section of the fixed hardware, including its fixings.
  const body = C.union([
    rounded(-80,20,0,100), rounded(-55,-27,0,29),
    rounded(-55,-100,-25,0,3), rounded(-55,-120,-4,-82,5)
  ]);
  const arrow = new C([[[9,-1.7],[24,-1.7],[24,-5.7],[33,0],
    [24,5.7],[24,1.7],[9,1.7]]]).rotate(-pitch).translate(centre);
  const plate = C.difference([
    body, rounded(-70,55,-10,95), rounded(-70,27,-10,48),
    rounded(-49,-21,-31,17,5), rounded(-49,-74,-31,-59,5),
    C.circle(5,40).translate(centre), arrow
  ]).simplify();
  // All lettering and graduations are shallow, flat-bottomed recesses.
  // Strokes are at least 1 mm wide, with no loose counters or bridging.
  const marks = [rect(-40.6,96,-39.4,101), rect(-40.6,49,-39.4,54)];
  const glyphs = {
    '0':['1111','1001','1001','1001','1001','1001','1111'],
    '1':['010','110','010','010','010','010','111'],
    '2':['1111','0001','0001','1111','1000','1000','1111'],
    '8':['1111','1001','1001','1111','1001','1001','1111'],
    'F':['1111','1000','1000','1110','1000','1000','1000'],
    'I':['111','010','010','010','010','010','111'],
    'T':['11111','00100','00100','00100','00100','00100','00100'],
    'O':['1111','1001','1001','1001','1001','1001','1111'],
    'N':['10001','11001','11101','10101','10111','10011','10001'],
    'L':['1000','1000','1000','1000','1000','1000','1111'],
    'Y':['10001','10001','11011','01110','00100','00100','00100']
  };
  function label(str, cx, cy) {
    const cells = [...str].map(k => glyphs[k]);
    let x = cx - (cells.reduce((n,g) => n + g[0].length + 2, 0) - 2)/2;
    for (const g of cells) {
      g.forEach((row, i) => {
        for (const m of row.matchAll(/1+/g)) {
          marks.push(rect(x + m.index, cy + 2.5-i,
            x + m.index + m[0].length, cy + 3.5-i));
        }
      });
      x += g[0].length + 2;
    }
  }
  for (let h=80; h<=120; h+=5) {
    const y = 100-h;
    marks.push(rect(h%20===0 ? -9 : h%10===0 ? -6 : -3, y-0.5, 1, y+0.5));
    if (h%20 === 0) label(String(h), -19, y);
  }
  label('FIT', -40,-35);
  label('ONLY',-40,-46);
  const engraving = C.union(marks).simplify().extrude(relief+1)
    .translate([0,0,stock-relief]);
  const solid = M.difference([plate.extrude(stock), engraving]);
  return [{
    id: 'upper-fit-gauge', qty: 1, solid,
    description: 'Handheld fascia and drop gauge only. Remove after measuring.'
  }];
}

/**
 * Rectangular cage bounds in mm. Includes cased handset and independent
 * pouch. Does not include the metal joints, attachments or safety lines.
 * The receiver is assumed centred 40 mm behind the inner fascia face.
 * pitch and yaw are in degrees. Rotation is pitch then yaw, zero roll.
 * Negative margins imply geometry conflicts. No structural assessment.
 */
export function upperClearance({
  length=180, height=95, thickness=25, pitch=25, yaw=30,
  lip=100, depth=100, drop=200, forward=40,
  viewerRange=1200, eyeDrop=900
}={}) {
  const rad = Math.PI/180;
  const p = rad*Math.abs(pitch), a = rad*Math.abs(yaw);
  if (![length,height,thickness,lip,depth,drop,viewerRange,eyeDrop]
          .every(v=>Number.isFinite(v) && v>0) ||
      ![p,a,forward].every(Number.isFinite) || Math.max(p,a)>Math.PI/2 ||
      eyeDrop<45) throw new RangeError('Check dimensions, angles or eye position');
  const halfUp = (height*Math.cos(p) + thickness*Math.sin(p))/2;
  const halfFore = (height*Math.sin(p) + thickness*Math.cos(p))/2;
  const reach = halfFore*Math.cos(a) + length/2*Math.sin(a);
  return {
    frameDepthMargin: depth-80,
    lipToCage: drop-lip-halfUp,
    rearWallToCage: depth-40+forward-reach,
    protrusionFromInnerFace: forward-40+reach,
    widthAlongFascia: length*Math.cos(a)+2*halfFore*Math.sin(a),
    lowestCageDrop: drop+halfUp,
    // Ray from lower rear corner of 60 x 45 receiver to viewer's eye.
    concealedBy: lip-(45 + (eyeDrop-45)*70/(viewerRange+70))
  };
}
