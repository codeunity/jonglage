import {writeFileSync} from 'node:fs';
import {parts} from './phone.mjs';
import {tablet} from './tablet.mjs';
import {check} from './phone-check.mjs';
import {checkTablet} from './tablet-check.mjs';
import {writeParts} from './export.mjs';
import {guide} from './guide.mjs';

const models=[6.5,9,11].map(tablet);
const all=[...parts,...models.map(m=>m.part)];
const verify=process.argv.includes('--verify');
const reports=models.map(checkTablet);
check(verify);
console.log(writeParts(all,verify));
if(verify)process.exit(0);
const results=reports.map(({id,sections,rows})=>'## '+id+'\n\n'+sections+' layer samples\n\n'+
 '| Tilt | Contact height along device | Minimum footprint margin | Peak crown reaction / weight |\n|---|---|---|---|\n'+
 rows.map(p=>'| '+p.angle+'° | '+p.run.toFixed(1)+' mm | '+p.margin.toFixed(1)+' mm | '+p.high.toFixed(3)+' |').join('\n'));
writeFileSync('TABLET.md',`# Tablet verification

[Mesh and bed report](PARTS.md). A rigid landscape body was swept 200 mm along each slot. A 6 mm camera bump occupying the outer 35 × 35 mm was checked separately. For the camera, an 80° × 65° rectilinear field cleared the stand looking down and up for lens centres 10–24 mm from both upper and side edges. Actual fields, tabletops and other objects can differ.

Bare body 254.3 × 165.8 × 6.5 mm. Each case option uses the bare length and width at the named thickness and 265 × 176 mm at both the named thickness and 0.5 mm thinner. For each pose we checked both rails with a 2.8 mm bottom edge radius. The path along the tilted face cleared. An outward displacement of 5 mm across the seat collided with the hook, as did a straight vertical sweep of 32 mm at constant tilt. These checks show the lip intercepts those motions. They do not measure free play or guarantee retention under other motions.

Support at the mid-thickness of the bottom edge, 3.1 mm up the heel and at the round crown gave positive reactions and balanced static moments in the ideal model. Uniform device mass, no friction, no stand weight credited, level plane. The margin measures from the projected device centre to a conservative rectangle 5 mm inside the base. Reaction is the combined normal force at the two upper contacts as a fraction of device weight. No dynamic, stress, surface damage, deflection, sliding or tip test was performed.

Layers sampled every 0.20 mm had no isolated starts above the first layer. Horizontal growth stayed within 0.195 mm per layer. Slicer paths, actual extrusion, dimensional errors and material strength require real checks.

${results.join('\n\n')}
`);
guide(models[0]);
