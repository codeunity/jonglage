import {writeFileSync} from 'node:fs';
import {parts} from './phone.mjs';
import {tablet} from './tablet.mjs';
import {check} from './phone-check.mjs';
import {checkTablet} from './tablet-check.mjs';
import {writeParts} from './export.mjs';
import {guide} from './guide.mjs';

const model=tablet();
const all=[...parts,model.part];
const verify=process.argv.includes('--verify');
const {sections,rows}=checkTablet(model);
check(verify);
console.log(writeParts(all,verify));
if(verify)process.exit(0);
const results=rows.map(p=>'| '+p.angle+'° | '+p.low.toFixed(2)+'–'+p.high.toFixed(2)+'° | '+p.margin.toFixed(1)+' mm | '+p.count+' |').join('\n');
writeFileSync('TABLET.md',`# Tablet verification

[Mesh and bed report](PARTS.md). A rigid landscape body was swept 200 mm along each slot. A 6 mm camera bump occupying the outer 35 × 35 mm was checked separately. For the camera, an 80° × 65° rectilinear field cleared the stand looking down and up for lens centres 10–24 mm from both upper and side edges. Actual fields, tabletops and other objects can differ.

One mesh was tested with thicknesses from 6.5 to 11 mm in steps of 0.5 mm, each with square and 2.8 mm rounded lower edges. Five angles give 100 combinations. Insertion clearance used a 265 × 176 mm bounding body covering the 254.3 × 165.8 mm tablet. For each combination, we solved for three simultaneous contacts with the lip, inner ramp and top of the backrest. The resulting tilt varies slightly from the number on the stand.

The angled insertion path cleared. On each rail the model intercepted an outward movement of 2 mm across the groove and a straight vertical sweep of 32 mm at constant tilt. These checks do not guarantee retention against rotation or side loads.

All three contact reactions were positive and balanced static moments for both 165.8 and 176 mm body heights. Assumptions include uniform device mass, no friction, no stand weight credited and a level plane. The margin measures from the projected device centre to a conservative rectangle 5 mm inside the base. No physical load test, wear, surface damage, deflection, sliding, impact or tip test was performed.

${sections} layers sampled every 0.20 mm had no isolated starts above the first layer. Horizontal growth stayed within 0.195 mm per layer. Slicer paths, actual extrusion, dimensional errors and material strength require real checks.

| Mark | Modelled tilt | Minimum footprint margin | Fits checked |\n|---|---|---|---|\n${results}
`);
guide(model);
