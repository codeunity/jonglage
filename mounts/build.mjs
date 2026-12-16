import {readFileSync,writeFileSync,readdirSync} from 'node:fs';
import {zipSync,unzipSync} from 'fflate';
import {strict as assert} from 'node:assert';
import {parts} from './geometry.mjs';
import {writeParts} from './export.mjs';
import {check} from './check.mjs';
import {plates} from './plates.mjs';
import {illustrations} from './scenes.mjs';
import {manual} from './manual.mjs';

const all=process.argv.includes('--all'), guide=process.argv.includes('--guide');
if(!guide){
  const rows=writeParts(parts);
  plates();
  console.log(rows.length+' models in both formats passed round-trip checks');
  check();
}
if(all) illustrations();
if(all||guide){
  manual();
  const files=[
    ...readdirSync('.').filter(path=>/\.(md|mjs)$/.test(path)),
    'package.json','package-lock.json','Guide.html','Views.html',
    'plates/first-checks.3mf','plates/shared-holder.3mf',
    ...parts.flatMap(({id})=>['stl/'+id+'.stl','3mf/'+id+'.3mf']),
    ...readdirSync('images').filter(f=>f.endsWith('.png')).map(f=>'images/'+f)
  ];
  const entries=Object.fromEntries(files.map(f=>['Jonglage/'+f,readFileSync(f)]));
  const zip='Jonglage-mounts.zip';
  writeFileSync(zip,zipSync(entries,{level:7,mtime:new Date(2026,11,16)}));
  const readback=unzipSync(readFileSync(zip));
  assert.equal(Object.keys(readback).length,files.length);
  for(const [f,v] of Object.entries(entries)) assert(v.equals(readback[f]),f);
  console.log('Verified '+files.length+' files in '+zip);
}

