import {readFileSync as read,writeFileSync as write,readdirSync as ls,existsSync} from 'node:fs';
import {strict as assert} from 'node:assert';
import {zipSync,unzipSync} from 'fflate';
import {kit as parts} from './tilt.mjs';
import {writeParts} from './export.mjs';
import {check} from './checks.mjs';
import {pictures} from './views.mjs';

const rows=writeParts(parts);
console.log('Verified',rows.length,'mesh pairs');
check();
if(process.argv.includes('--test'))process.exit(0);
if(!process.argv.includes('--reuse'))pictures();
const data=id=>'data:image/png;base64,'+read('images/'+id+'.png').toString('base64');
const inline=s=>s.replace(/\*\*(.+?)\*\*/g,'<b>$1</b>').replace(/\x60([^\x60]+)\x60/g,'<code>$1</code>')
  .replace(/\[([^\]]+)\]\(([^)]+)\)/g,(_,name,link)=>{
    assert(/^https:/.test(link)||existsSync(link),link);
    return '<a href="'+(link.endsWith('.md')?'#'+link.split('.')[0]:link)+'">'+name+'</a>';
  });
function size(L,W,T){
  if(!(L>=136&&L<=180&&W>=64&&W<=90&&T>=7&&T<=15))return 'Outside the tested range. Check all three dimensions including the case.';
  const n=Math.floor((180-L)/10),format=v=>Number(v.toFixed(2));
  return n+' tail spacer'+(n===1?'':'s')+' · '+format(182-L-10*n)+' mm tail pad · '+format((94-W)/2)+' mm each side · '+format(17-T)+' mm under the lid. Check camera and controls separately.';
}
function aim(h,d){
  if(!(h>0&&d>=0&&Number.isFinite(d)&&Number.isFinite(h)))return 'Enter a positive height and a nonnegative offset.';
  const ideal=Math.atan(d/h)*180/Math.PI;
  const i=Math.max(0,Math.min(4,Math.round((ideal-25)/10))),a=25+10*i;
  return 'Target '+ideal.toFixed(1)+'° from down. '+(ideal<25||ideal>65?'Outside the range. ':'')+
    'Nearest setting is hole '+(i+1)+' at '+a+'° from down, '+(90-a)+'° below horizontal. This centres the view '+(h*Math.tan(a*Math.PI/180)).toFixed(2)+' m across.';
}
assert(aim(2,2).includes('hole 3'));
assert(aim(2,0).includes('Outside'));
assert(aim(2,4.29).includes('hole 5'));
function init(){
  const fields=[...document.querySelectorAll('input')];
  function update(){
    const [l,w,t,h,d]=fields.map(f=>f.valueAsNumber);
    document.querySelector('#calc').textContent=size(l,w,t);
    document.querySelector('#aim').textContent=aim(h,d);
  }
  fields.forEach(f=>f.addEventListener('input',update));update();
}
assert(size(158,76,12).startsWith('2 tail spacers · 4 mm tail pad · 9 mm each side · 5 mm'));
assert(size(136,64,7).startsWith('4 tail spacers · 6 mm'));
assert(size(180,90,15).startsWith('0 tail spacers · 2 mm'));
assert(size(181,90,15).startsWith('Outside'));
const inputs=(labels,numbers)=>'<div class="fields">'+labels.map((s,i)=>'<label>'+s+'<input type="number" step="any" value="'+numbers[i]+'"></label>').join('')+'</div>';
const calculator='<aside><b>Check your cased phone</b> · mm'+inputs(['Length','Width','Thickness'],[158,76,12])+'<p id="calc" aria-live="polite"></p><b>Aim from either position</b> · metres'+inputs(['Lens above target','Distance across floor'],[2,1.5])+'<p id="aim" aria-live="polite"></p>Replace the example measurements with your own.</aside>';
const header='<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Jonglage · Downview Tilt</title>';
function doc(base){
  const blocks=read(base+'.md','utf8').trim().replace(/\r/g,'').split(/\n\n+/);
  return '<section id="'+base+'">'+blocks.map(s=>{
    if(s.startsWith('!['))return '<div class="photos">'+Array.from(s.matchAll(/!\[(.*?)\]\(images\/(.*?)\.png\)/g),m=>'<figure><img alt="'+m[1]+'" src="'+data(m[2])+'"><figcaption>'+m[1]+'</figcaption></figure>').join('')+'</div>'+(s.includes('tilt-45.png')?calculator:'');
    if(s.startsWith('# '))return '<h1>'+inline(s.slice(2))+'</h1>';
    if(s.startsWith('## '))return '<h2>'+inline(s.slice(3))+'</h2>';
    if(s.startsWith('|'))return '<div class="scroll"><table>'+s.split('\n').filter((_,i)=>i!==1).map(row=>'<tr>'+row.split('|').slice(1,-1).map(col=>'<td>'+inline(col.trim())+'</td>').join('')+'</tr>').join('')+'</table></div>';
    if(s.startsWith('1. ')||s.startsWith('- ')){
      const tag=s.startsWith('1. ')?'ol':'ul';
      return '<'+tag+'>'+s.split('\n').map(l=>'<li>'+inline(l.replace(/^(\d+\. |- )/,''))+'</li>').join('')+'</'+tag+'>';
    }
    return '<p>'+inline(s)+'</p>';
  }).join('\n')+'</section>';
}
const css='body{font:16px/1.53 system-ui,sans-serif;max-width:900px;margin:auto;padding:16px;color:#183346;background:#fff}h1{font-size:clamp(28px,5vw,41px);line-height:1.13;letter-spacing:-.03em}h2{border-top:1px solid #d5e0e5;padding-top:20px;margin-top:30px;line-height:1.2}nav,.photos,.fields{display:flex;gap:14px}nav{flex-wrap:wrap;font-weight:650}a{color:#006d68}figure{background:#f2f5f6;border-radius:12px;padding:12px;margin:0;text-align:center;flex:1;min-width:0}img{width:100%;height:280px;object-fit:contain}figcaption{font-size:.87em}.scroll{overflow:auto}table{border-collapse:collapse;width:100%;font-size:14px}td{padding:10px;border-bottom:1px solid #cfdbdf;vertical-align:top}tr:first-child{background:#e2f1ef;font-weight:bold}td:first-child{min-width:110px}li{margin:12px 0}aside{background:#edf6f5;padding:20px;border-radius:12px;margin-top:16px}label{flex:1;min-width:0;font-size:14px}.fields{margin-top:8px}input{width:100%;box-sizing:border-box;font:inherit;font-weight:bold;padding:8px;border:1px solid #a2c2bf;border-radius:6px;display:block;margin-top:4px}aside p{font-weight:600;color:#006560}section+section{margin-top:50px}@media(max-width:600px){.photos{flex-direction:column}img{height:215px}.fields{gap:6px}}@media print{body{font-size:10pt}nav{display:none}section+section{break-before:page}tr,li,aside,.photos{break-inside:avoid}h2{break-after:avoid}.photos{flex-direction:row}img{height:50mm}.scroll{overflow:visible}}';
const guide=header+'<style>'+css+'</style><body><nav><a href="#README">Downview</a><a href="#PARTS">Print files</a><a href="#CHECKS">CAD checks</a></nav>'+['README','PARTS','CHECKS'].map(doc).join('')+'<script>'+size.toString()+';('+init.toString()+')()</script></body></html>';
write('Guide.html',guide.replace('<script>', '<script>'+aim.toString()+';'));
const choices=[25,35,45,55,65];
const picturesByAngle=choices.map((a,i)=>'<figure '+(a===45?'':'hidden')+'><img src="'+data('tilt-'+a)+'" alt="Stand at '+a+' degrees from straight down"><figcaption><b>Hole '+(i+1)+' of 5</b> · '+(90-a)+'° below horizontal · '+(2*Math.tan(a*Math.PI/180)).toFixed(2)+' m reach at a 2 m drop</figcaption></figure>');
const visual=header+'<style>*{box-sizing:border-box}body{margin:0;color:var(--foreground,#19354a);font:14px/1.45 var(--font-sans,system-ui),sans-serif}nav{display:flex;align-items:center;gap:6px;flex-wrap:wrap;margin:5px 0 12px}button{background:transparent;color:inherit;font:inherit;border:1px solid var(--border,#ccd9df);padding:5px 13px;border-radius:20px;cursor:pointer}button[aria-pressed=true]{color:var(--primary-foreground,white);background:var(--primary,#17585c);border-color:transparent}figure{margin:0}img{background:#f2f5f6;object-fit:contain;width:100%;height:clamp(220px,54vw,394px);border-radius:var(--radius,14px)}figcaption{margin-top:5px}small{color:var(--muted-foreground,#4d616d)}@media(max-width:500px){button{padding:5px 9px}nav b{width:100%}}</style><nav><b>Angle from straight down</b>'+choices.map(a=>'<button aria-pressed="'+(a===45)+'">'+a+'°</button>').join('')+'</nav>'+picturesByAngle.join('')+'<small>Bench prototype · Orange marks the locking bolts.</small><script>const bs=[...document.querySelectorAll("button")],figs=document.querySelectorAll("figure");bs.forEach((b,i)=>b.onclick=()=>bs.forEach((e,j)=>{e.setAttribute("aria-pressed",j===i);figs[j].hidden=j!==i}))</script></html>';
write('Views.html',visual);
const names=[...ls('.').filter(p=>/\.(md|mjs|json|html)$/.test(p)),...['stl','3mf','images'].flatMap(dir=>ls(dir).map(p=>dir+'/'+p))];
const entries=Object.fromEntries(names.map(n=>['Downview-Tilt/'+n,read(n)]));
const file='Downview-Tilt.zip';
write(file,zipSync(entries,{level:7}));
const verify=unzipSync(read(file));
for(const [n,bytes] of Object.entries(entries))assert(bytes.equals(verify[n]),n);
console.log('Archive verified',names.length);
