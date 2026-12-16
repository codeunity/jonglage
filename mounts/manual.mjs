// Small offline renderer for the constrained Markdown in this kit.
import {readFileSync,writeFileSync,existsSync} from 'node:fs';
import {strict as assert} from 'node:assert';
import {P,clearWidth} from './geometry.mjs';

const read=file=>readFileSync(file,'utf8').replace(/\r/g,'');
const encode=s=>s.replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;');
const data=id=>'data:image/png;base64,'+readFileSync('images/'+id+'.png').toString('base64');
const links={'README.md':'start','PARTS.md':'parts','UPPER.md':'upper','CHECKS.md':'checks'};
const inline=text=>encode(text).replace(/\*\*([^*]+)\*\*/g,'<b>$1</b>')
  .replace(/\x60([^\x60]+)\x60/g,'<code>$1</code>').replace(/\*([^*]+)\*/g,'<em>$1</em>')
  .replace(/\[([^\]]+)\]\(([^)]+)\)/g,(_,name,href)=>{
    if(!/^https:/.test(href))assert(existsSync(href),'missing '+href);
    return '<a href="'+(links[href]?'#'+links[href]:href)+'">'+name+'</a>';
  }).replaceAll('&lt;br&gt;','<br>');
const photo=(id,title)=>'<figure><img alt="'+title+'" src="'+data(id)+'"><figcaption>'+title+'</figcaption></figure>';
function page(file) {
  const title='<section id="'+links[file]+'">';
  return title+read(file).trim().split(/\n\n+/).map(block=>{
    if(block.startsWith('# ')){
      const header='<h1>'+inline(block.slice(2))+'</h1>';
      if(file==='UPPER.md')return header+'<div class="photos">'+photo('high','Hardware concept · fascia cut away. Separate restraints omitted for clarity.')+photo('gauge','Print only this handheld clearance gauge.')+'</div>';
      return header;
    }
    if(block.startsWith('## ')){
      const idx=block.slice(3,5);
      const tag=idx.match(/^\d\d$/)?' id="s'+idx+'"':'';
      return '<h2'+tag+'>'+inline(block.slice(3))+'</h2>';
    }
    if(block.startsWith('![')){
      return '<div class="photos">'+Array.from(block.matchAll(/!\[([^\]]*)\]\(images\/([^.)]+).png\)/g),m=>photo(m[2],m[1])).join('')+'</div>';
    }
    if(block.startsWith('|')){
      const cells=row=>row.split('|').slice(1,-1).map(s=>inline(s.trim()));
      const [head,,...rows]=block.split('\n');
      const table='<div class="scroll"><table><thead><tr><th>'+cells(head).join('</th><th>')+'</th></tr></thead><tbody>'+
        rows.map(row=>'<tr><td>'+cells(row).join('</td><td>')+'</td></tr>').join('')+'</tbody></table></div>';
      return table+(head.includes('Cheek angle from')?calculator():'');
    }
    if(block.startsWith('\x60\x60\x60'))return '<pre>'+encode(block.split('\n').slice(1,-1).join('\n'))+'</pre>';
    if(block.startsWith('1. ')||block.startsWith('- ')){
      const type=block.startsWith('- ')?'ul':'ol';
      return '<'+type+'>'+block.split('\n').map(s=>'<li>'+inline(s.replace(/^(\d+\. |- )/,''))+'</li>').join('')+'</'+type+'>';
    }
    return '<p>'+inline(block)+'</p>';
  }).join('\n')+'</section>';
}

function candidate(widths,curves) {
  return curves.map(({angle,min})=>{
    const shifts=widths.map((v,i)=>v-min[i]);
    const shift=Math.min(48,Math.max(0,(Math.max(...shifts)+Math.min(...shifts))/2));
    const gap=Math.round((18+shift)*2)/2;
    const predictions=min.map(v=>v+gap-18);
    const error=Math.max(...widths.map((w,i)=>Math.abs(w-predictions[i])));
    return {angle,gap,predictions,error};
  }).sort((a,b)=>a.error-b.error)[0];
}
function fitUI(curves) {
  const target=document.getElementById('estimate');
  const root=document.getElementById('measure');
  const update=()=>{
    const inputs=[...root.querySelectorAll('input')];
    const widths=inputs.map(field=>field.valueAsNumber);
    if(!widths.every(w=>isFinite(w)&&w>0&&w<400)){
      target.textContent='Enter all three measured widths in mm.';
      return;
    }
    if(widths[1]<widths[0]||widths[2]<widths[1]){
      target.textContent='This profile narrows with depth. Check the measurements and try the floor option.';
      return;
    }
    const r=candidate(widths,curves);
    const near='Nearest profile '+r.angle+'° · flange gap '+r.gap.toFixed(1)+' mm. ';
    const sizes='Estimated openings '+r.predictions.map(v=>v.toFixed(1)).join(' / ')+' mm. ';
    const err='Largest width mismatch '+r.error.toFixed(1)+' mm. ';
    target.textContent=near+sizes+err+(r.error>3?'Poor match. Recheck the taper before printing full cheeks.':'Try both profile strips against the sides and check the seam.');
  };
  root.addEventListener('input',update);update();
}
function calculator(){
  const depths=[22,62,102];
  const curves=P.taper.map(angle=>({angle,min:depths.map(d=>clearWidth(angle,d,18))}));
  const test=candidate([22,45,68],curves);
  assert(test.angle===16&&Math.abs(test.gap-24)<=.5);
  assert(candidate([10,12,140],curves).error>3);
  return '<aside id="measure"><h3>Find a starting gap</h3>'+
    '<p>Replace the example widths with measurements below the planned bridge underside.</p>'+
    '<div class="fields">'+depths.map((d,i)=>'<label>At '+d+' mm<input step="0.5" min="1" type="number" value="'+[22,45,68][i]+'"></label>').join('')+'</div>'+
    '<p aria-live="polite" id="estimate"></p><small>The calculator minimises the largest width mismatch and rounds the gap to 0.5 mm. A mismatch over 3 mm triggers a caution. This is a screening aid for a symmetric taper. Check broad contact, piping and compression on site.</small>'+
    '<script>'+candidate.toString()+';('+fitUI.toString()+')('+JSON.stringify(curves)+')</script></aside>';
}
const css='*{box-sizing:border-box}html{scroll-padding-top:72px}body{margin:0;color:#19354a;font:16px/1.57 system-ui,sans-serif}main,nav{max-width:920px;margin:auto;padding:0 20px}header{background:#163646;position:sticky;top:0;z-index:1}nav{display:flex;align-items:center;gap:22px;overflow:auto;white-space:nowrap;height:54px;font-size:14px}nav a{color:#fff;text-decoration:none}nav a:first-child{color:#78e3ca;font-weight:800;letter-spacing:1px}nav a:hover,a:hover{text-decoration:underline}section{margin:34px 0 74px}h1,h2,h3{letter-spacing:-.03em;line-height:1.13;text-wrap:balance}h1{font-size:clamp(30px,5vw,47px)}h2{font-size:1.55em;margin:42px 0 18px;border-top:1px solid #d5e0e6;padding-top:24px}h3{margin:4px 0}p,ul,ol{margin:14px 0}ol,ul{padding-left:1.4em}li{margin:10px 0;padding-left:4px}li::marker{font-weight:bold;color:#0c736a}a{color:#006e6a;text-underline-offset:3px}code{font-size:91%;background:#eef4f3;padding:1px 4px;border-radius:4px;overflow-wrap:anywhere}pre,.scroll{overflow:auto}pre{padding:16px 10px;background:#f2f5f6;border-radius:10px;font-size:13px}table{width:100%;border-collapse:collapse;font-size:14px;text-align:left}th,td{border-bottom:1px solid #d7e2e5;vertical-align:top;padding:10px 9px}th{background:#e8f4f2}td:first-child{font-weight:550;min-width:105px}#parts td:first-child{font-weight:400}#parts td:last-child{white-space:nowrap}#parts td:nth-child(3){min-width:124px}.photos,.fields{display:flex;gap:14px;margin:18px 0;align-items:stretch}figure{margin:0;flex:1;background:#f2f5f6;border-radius:12px;padding:12px;display:flex;flex-direction:column;justify-content:center;min-width:0}figure img{width:100%;max-height:360px;object-fit:contain;flex:1;min-height:0}figcaption{text-align:center;font-size:.81em;margin:10px auto 0;color:#42596a}#s01+.photos img{max-height:245px}aside{background:#e8f4f2;border-radius:12px;padding:20px;margin-top:18px}label{flex:1;font-size:.94em;font-weight:600;min-width:0}input{display:block;width:100%;padding:8px 10px;color:#123543;font-size:1.22em;font-family:inherit;border:1px solid #aacbc6;border-radius:7px;margin-top:6px}#estimate{font-weight:650}small{display:block} @media(max-width:550px){.photos{flex-direction:column}main,nav{padding:0 14px}figure img{max-height:255px}.fields{gap:6px}label{font-size:13px}} @media print{body{font-size:10pt}header{display:none}main{padding:0}h1{font-size:22pt}h2,h3{break-after:avoid}section+section{break-before:page}tr,li,aside,.photos{break-inside:avoid}.photos{flex-direction:row}figure img{max-height:58mm}table{font-size:9pt}pre{white-space:pre-wrap;overflow-wrap:anywhere}.scroll{overflow:visible}}';
function views(){
  const options=[
    ['Mounts',['saddle','sled','high'],['Couch saddle','Floor sled','High position'],['Padded cheeks adjust to the taper.','A 4 mm tongue slides under the sofa.','Removable metal hardware concept.']],
    ['Other side',['back','joint','gauge'],['Sliding jaws','One tilt bolt','Handheld gauge'],['Two screws lock each end.','Move the rail between bases.','Check the recess, then remove.']],
    ['Assembly',['head','jaws','trials'],['Lower shelves','Slide and lock','Test prints'],['Two soft straps close the top.','Four M4 screws secure the jaws.','Check the hardware and sofa first.']]
  ];
  return '<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Jonglage views</title>'+
  '<style>*{box-sizing:border-box}body{margin:0;font:14px/1.38 var(--font-sans,system-ui),sans-serif;color:var(--foreground,#19354a)}nav{display:flex;gap:7px;margin:6px 0 14px}button{background:transparent;color:inherit;font:inherit;border:1px solid var(--border,#ccd9df);padding:6px 12px;border-radius:24px;cursor:pointer}button[aria-pressed=true]{color:var(--primary-foreground,white);background:var(--primary,#17585c);border-color:transparent}.row{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:10px}.row[hidden]{display:none}figure{margin:0}img{background:#f2f5f6;border-radius:14px;padding:5px;width:100%;height:clamp(132px,32vw,350px);object-fit:contain}b{font-size:15px;display:block;margin:4px 0}span,footer{font-size:13px;color:var(--muted-foreground,#4d616d)}footer{margin:15px 0 2px;padding-top:10px;border-top:1px solid var(--border,#d6e0e4)}@media(max-width:520px){.row{gap:7px}b{font-size:13px}span,footer{font-size:12px}button{padding:6px 9px;font-size:13px}img{padding:2px}}</style>'+
  '<nav>'+options.map(([label],i)=>'<button aria-pressed="'+(i===0)+'">'+label+'</button>').join('')+'</nav>'+
  options.map(([,ids,labels,captions],i)=>'<div class="row" '+(i?'hidden':'')+'>'+ids.map((id,k)=>'<figure><img src="'+data(id)+'" alt="'+labels[k]+'"><figcaption><b>'+labels[k]+'</b><span>'+captions[k]+'</span></figcaption></figure>').join('')+'</div>').join('')+
  '<footer>CAD prototypes · The upper view cuts away part of the fascia. The phone and assembly each need an independent restraint, omitted here for clarity.</footer>'+
  '<script>const bs=[...document.querySelectorAll("button")],rs=[...document.querySelectorAll(".row")];bs.forEach((b,i)=>b.onclick=()=>bs.forEach((el,j)=>{el.setAttribute("aria-pressed",j===i);rs[j].hidden=j!==i}))</script></html>';
}
export function manual(){
  const html='<!doctype html><html lang="en"><head><meta charset="UTF-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Jonglage · Print &amp; assembly guide</title><style>'+css+'</style></head>'+
    '<body><header><nav><a href="#start">JONGLAGE</a><a href="#parts">Print files</a><a href="#s02">Hardware</a><a href="#s03">Holder</a><a href="#s04">Saddle fit</a><a href="#s05">Floor</a><a href="#upper">High position</a><a href="#checks">Checks</a></nav></header><main>'+
    Object.keys(links).map(page).join('\n')+'</main></body></html>';
  for(const [,anchor] of html.matchAll(/href="#([^"]+)"/g)) assert(html.includes('id="'+anchor+'"'),'Missing '+anchor);
  assert.equal((html.match(/<img /g)||[]).length,10);
  writeFileSync('Guide.html',html);
  writeFileSync('Views.html',views());
}

