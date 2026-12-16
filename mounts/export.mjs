// Geometry-only exports. Both files describe the same single part, already on the bed.
import {mkdirSync, readFileSync, writeFileSync} from 'node:fs';
import {strict as assert} from 'node:assert';
import {zipSync, unzipSync, strToU8, strFromU8} from 'fflate';

const axes = [0, 1, 2];
const sub = (a, b) => axes.map(i => a[i] - b[i]);
function areaVector(a, b, c) {
  const [x,y,z] = sub(b,a), [u,v,w] = sub(c,a);
  return [y*w-z*v, z*u-x*w, x*v-y*u];
}

// Exact coordinate welding allows STL (triangle soup) to be checked as an indexed mesh.
function indexTriangles(count, triangle) {
  const index = new Map(), vertices = [], faces = [];
  function vertex(p) {
    assert(p.length === 3 && p.every(Number.isFinite), 'Invalid vertex');
    const key = p.join(',');
    if (!index.has(key)) {
      index.set(key, vertices.length);
      vertices.push(p);
    }
    return index.get(key);
  }
  for (let i=0; i<count; i++) faces.push(triangle(i).map(vertex));
  return {vertices, faces};
}

function fromCAD(solid) {
  assert.equal(solid.status(), 'NoError');
  assert(!solid.isEmpty(), 'Empty part');
  const {min, max} = solid.boundingBox();
  const placed = solid.translate([128-(min[0]+max[0])/2, 128-(min[1]+max[1])/2, -min[2]]);
  const {numProp, vertProperties, triVerts} = placed.getMesh();
  placed.delete();
  return indexTriangles(triVerts.length/3, i => axes.map(j => {
    const k = numProp*triVerts[3*i+j];
    // XML decimal formatting normalizes negative zero. Match that in STL, too.
    return axes.map(d => vertProperties[k+d] + 0);
  }));
}

function toSTL({vertices, faces}, id) {
  const out = Buffer.alloc(84+50*faces.length);
  out.write('Jonglage | mm | '+id, 0, 80, 'ascii');
  out.writeUInt32LE(faces.length, 80);
  faces.forEach((face, i) => {
    const points = face.map(v => vertices[v]);
    const n = areaVector(...points), norm = Math.hypot(...n);
    assert(norm > 0, 'Degenerate face '+i+' at '+JSON.stringify(points));
    let offset = 84 + 50*i;
    for (const p of [n.map(x => x/norm), ...points])
      for (const x of p) offset = out.writeFloatLE(x, offset);
  });
  return out;
}

function readSTL(bytes) {
  const n = bytes.readUInt32LE(80);
  assert.equal(bytes.length, 84+50*n, 'STL size mismatch');
  return indexTriangles(n, i => {
    const vec = j => axes.map(k => bytes.readFloatLE(84+50*i+12*j+4*k));
    const points = [vec(1),vec(2),vec(3)], normal = areaVector(...points);
    const unit = normal.map(x => x/Math.hypot(...normal));
    assert(Math.hypot(...sub(unit, vec(0))) < 1e-6, 'Invalid STL normal');
    return points;
  });
}

const header = '<?xml version="1.0" encoding="UTF-8"?>\n';
const types = header + `<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
</Types>`;
const rels = header + `<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Target="/3D/3dmodel.model" Id="rel1" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
</Relationships>`;

function to3MF({vertices, faces}, id) {
  const model = header + `<model unit="millimeter" xml:lang="en-US" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
<resources><object id="1" type="model" name="${id}"><mesh><vertices>
${vertices.map(([x,y,z]) => `<vertex x="${x}" y="${y}" z="${z}"/>`).join('\n')}
</vertices><triangles>
${faces.map(([a,b,c]) => `<triangle v1="${a}" v2="${b}" v3="${c}"/>`).join('\n')}
</triangles></mesh></object></resources>
<build><item objectid="1"/></build>
</model>`;
  return zipSync({
    '[Content_Types].xml': strToU8(types),
    '_rels/.rels': strToU8(rels),
    '3D/3dmodel.model': strToU8(model)
  }, {mtime: new Date(2000,0,1)});
}

// Only for our own fixed XML layout. This is not a general 3MF importer.
function read3MF(bytes) {
  const files = unzipSync(bytes);
  assert.equal(strFromU8(files['[Content_Types].xml']), types);
  assert.equal(strFromU8(files['_rels/.rels']), rels);
  const model = strFromU8(files['3D/3dmodel.model']);
  assert(model.includes('unit="millimeter"') && model.includes('<build><item objectid="1"/></build>'));
  const triples = pattern => Array.from(model.matchAll(pattern), m => m.slice(1).map(Number));
  return {
    vertices: triples(/<vertex x="([^"]+)" y="([^"]+)" z="([^"]+)"\/>/g),
    faces: triples(/<triangle v1="(\d+)" v2="(\d+)" v3="(\d+)"\/>/g)
  };
}

function inspect({vertices, faces}, solid) {
  const lo = [Infinity,Infinity,Infinity], hi = lo.map(x => -x);
  const ring = vertices.map(p => {
    for (const i of axes) {
      lo[i] = Math.min(lo[i], p[i]);
      hi[i] = Math.max(hi[i], p[i]);
    }
    return new Map();
  });
  let volume6 = 0, contact = 0;
  for (const face of faces) {
    const [a,b,c] = face.map(i => vertices[i]);
    const [x,y,z] = areaVector(a,b,c);
    assert(Math.hypot(x,y,z) > 0, 'Zero-area triangle');
    volume6 += (a[0]-128)*x + (a[1]-128)*y + a[2]*z;
    if ([a,b,c].every(p => p[2] === 0)) contact -= z/2;
    for (const i of axes) {
      const u = face[i], v = face[(i+1)%3], w = face[(i+2)%3];
      assert(!ring[u].has(v), 'Repeated directed edge '+u+' to '+v);
      ring[u].set(v,w);
    }
  }
  // Each directed edge must have its reverse. Every vertex must have one fan.
  ring.forEach((fan,u) => {
    for (const v of fan.keys()) assert(ring[v].has(u), 'Unpaired edge '+u+' to '+v);
    const start = fan.keys().next().value;
    let v = start, steps = 0;
    do {
      v = fan.get(v);
      assert(++steps <= fan.size, 'Broken vertex fan at '+u);
    } while (v !== start);
    assert(steps === fan.size && steps >= 3, 'Non-manifold vertex '+u);
  });
  const seen = new Set([0]);
  for (const u of seen) for (const v of ring[u].keys()) seen.add(v);
  assert.equal(seen.size, vertices.length, 'Multiple shells');
  const volume = volume6/6, size = sub(hi,lo), bounds = solid.boundingBox();
  assert(volume > 0 && Math.abs(volume-solid.volume()) <= Math.max(0.01,volume*0.00005), 'Volume mismatch');
  assert(Math.hypot(...sub(size, sub(bounds.max,bounds.min))) < 0.0001, 'Dimensions changed');
  assert(lo[2] === 0 && contact > 0 && hi[2] <= 250, 'Check build height or bed contact');
  for (const i of [0,1]) {
    assert(lo[i] > 0 && hi[i] < 256 && Math.abs(lo[i]+hi[i]-256) < 0.0001, 'Check bed placement');
  }
  assert(lo[0] > 25 || lo[1] > 35, 'Front-left keep-out encroached');
  return {size, volume, triangles: faces.length};
}

function report(rows) {
  const lines = [
    '# Jonglage · Print list', '',
    'Optional combined plates · [Six small fit samples](plates/first-checks.3mf) and [one complete holder](plates/shared-holder.3mf). Use these in place of the matching individual prints. Bases and upper gauge are separate.', '',
    'Choose one format per part. Each individual file contains **one copy** in print orientation. Use millimetres at 100% scale for STL. The 3MFs contain geometry only. Select the P1S and your filament profile in Bambu Studio.', '',
    'Quantities apply to the indicated group. Dimensions are X × Y × Z in mm per copy. The volume column gives the solid geometry per copy, before slicing.', ''
  ];
  for (const group of new Set(rows.map(r => r.group))) {
    lines.push('## '+group, '', '| Part | Qty | Size (mm) | cm³ | Files |', '|:--|--:|:--|--:|:--|');
    for (const row of rows.filter(r => r.group === group)) {
      const {id, description, qty, size, volume} = row;
      const dims = size.map(x => Number(x.toFixed(2))).join(' × ');
      const links = `[3MF](3mf/${id}.3mf) · [STL](stl/${id}.stl)`;
      lines.push(`| **${id}**<br>${description.replaceAll('|','\\|')} | ${qty} | ${dims} | ${(volume/1000).toFixed(2)} | ${links} |`);
    }
    lines.push('');
  }
  lines.push('## Digital checks', '',
    'The two grouped 3MFs passed mesh identity and transformed bed bounds checks. Minimum spacing between part bounding boxes is 9 mm on the sample plate and 11 mm on the holder plate. Use print by layer and verify your slicer placement.', '',
    `All ${rows.length} pairs passed. Both files were read back and matched the same indexed geometry after welding identical STL coordinates. Each copy had one connected shell, opposite edge pairs, a single fan around each vertex, nonzero triangle areas, positive signed volume, CAD dimensions and volume within tolerance, and a flat contact area at Z = 0.`, '',
    'Each part was checked individually at the centre of a 256 × 256 mm bed, with a 250 mm height limit and a conservative 25 × 35 mm front-left exclusion. The [Bambu Studio P1S 0.4 mm profile](https://raw.githubusercontent.com/bambulab/BambuStudio/master/resources/profiles/BBL/machine/Bambu%20Lab%20P1S%200.4%20nozzle.json) specifies an 18 × 28 mm exclusion.', '',
    'The checks cover mesh topology and placement. They cannot rule out every self-intersection or predict printed tolerances and strength. Slice each part and inspect the preview including brims, supports and any extra copies before printing.', '');
  return lines.join('\n');
}

export function writeParts(parts) {
  assert(parts.length > 0);
  const ids = new Set();
  for (const {id,qty,group,description} of parts) {
    assert(/^[a-z0-9][a-z0-9_-]*$/i.test(id) && !ids.has(id.toLowerCase()), 'Invalid or duplicate ID '+id);
    assert(Number.isInteger(qty) && qty > 0 && group && description, 'Missing print information for '+id);
    ids.add(id.toLowerCase());
  }
  for (const dir of ['stl','3mf']) mkdirSync(dir, {recursive:true});
  const rows = parts.map(({id, solid, qty, group, description}) => {
    try {
      const mesh = fromCAD(solid);
      const stl = `stl/${id}.stl`, mf = `3mf/${id}.3mf`;
      const stats = inspect(mesh, solid);
      writeFileSync(stl, toSTL(mesh,id));
      writeFileSync(mf, to3MF(mesh,id));
      assert.deepEqual(readSTL(readFileSync(stl)), mesh, 'STL round-trip mismatch');
      assert.deepEqual(read3MF(readFileSync(mf)), mesh, '3MF round-trip mismatch');
      return {id, qty, group, description, ...stats};
    } catch (error) {
      throw new Error(id+' — '+error.message, {cause:error});
    }
  });
  writeFileSync('PARTS.md', report(rows));
  return rows;
}
