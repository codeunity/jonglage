import {readFileSync,writeFileSync} from 'node:fs';
import {seat} from './tablet.mjs';
import {slots as phone,foot,centre} from './phone.mjs';
const png=id=>'data:image/png;base64,'+readFileSync('images/'+id+'.png').toString('base64');
const points=ps=>ps.map(a=>a.map(x=>+x.toFixed(3)).join(',')).join(' ');
export function guide(tablet){
 const modes=['Tablet','Phone'];
 function detail(isPhone,i){
   const p=isPhone?phone[i+1]:tablet.slots[i];
   const sign=isPhone?p.sign:1;
   const prof=isPhone?foot.slice(centre(p.i)+19):tablet.profile;
   const T=isPhone?8.4:6.5;
   const [x,y]=p.point(0,0);
   const shift=([a,b])=>[sign*(a-x),y-b];
   const cross=prof.toPolygons().map(loop=>'<polygon fill="#14796e" points="'+points(loop.map(shift))+'"/>').join('');
   const face=isPhone?[[p.lip,p.h+2.65],[p.lip,p.h],[p.x,p.y],p.local(0,2.4)].map(([a,b])=>[a-p.x,p.y-b]):[p.tip,p.root,p.heel,p.shoulder].map(shift);
   const span=16;
   const dx=0,dy=-span;
   return `<svg viewBox="${isPhone?'-25 -32 56 42':'-22 -35 52 39'}" role="img" aria-label="Section at ${p.deg} degrees. The lower corner rests inside the gold line.">
     ${cross}
     <path d="M${points(face)}" fill="none" stroke="#efb026" stroke-width=".92" stroke-linecap="round" stroke-linejoin="round"/>
     <g class="device" data-x="${dx}" data-y="${dy}">
       <g class="face" transform="rotate(${p.deg})"><rect x="-${T}" y="-105" width="${T}" height="105" rx="${isPhone?1:1.5}" fill="#ec7a65" stroke="#9e3829" stroke-width=".4"/>
       <path d="M-${T/2} -13v8m-1.6 -2l1.6 2 1.6 -2" transform="rotate(${isPhone?-p.deg:0} -${T/2} -9)" stroke="white" fill="none" stroke-width=".65" stroke-linecap="round" stroke-linejoin="round"/></g>
     </g></svg>`;
 }
 const buttons=(id,arr,init)=>'<div id="'+id+'">'+arr.map((value,i)=>'<button aria-pressed="'+(i===init)+'">'+value+'</button>').join('')+'</div>';
 // Origins relative to each groove for the interactive cutaway.
 const poses=tablet.slots.map(p=>Array.from({length:46},(_,j)=>{
   const {origin:[x,y],deg}=seat(p,6.5+j/10,1.5);
   return [x-p.x,p.y-y,deg].map(x=>+x.toFixed(4));
 }));
 const html=`<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
 <title>Jonglage | Seating guide</title>
 <style>
 body{font:15px/1.45 var(--font-sans,system-ui),sans-serif;color:var(--foreground,#123149);margin:0 auto;max-width:860px}
 nav,nav div,label{display:flex;align-items:center;gap:6px}nav{justify-content:space-between;flex-wrap:wrap;margin:4px 0 12px}
 button{background:transparent;color:inherit;font:inherit;border:1px solid var(--border,#b5c5ce);padding:4px 12px;border-radius:20px;cursor:pointer}
 button[aria-pressed=true]{color:var(--primary-foreground,white);background:var(--primary,#126b68);border-color:transparent}
 main{display:grid;grid-template-columns:1fr 1fr;gap:6px}section{border-radius:var(--radius,14px);overflow:hidden;background:#f2f5f6;align-content:center}
 img,svg{width:100%;display:block}input{flex:1;accent-color:var(--primary,#14796e)}output{min-width:58px;text-align:right;font-variant-numeric:tabular-nums}label{margin-top:12px;gap:10px;font-size:14px}
 p{margin:8px 0} [hidden]{display:none}
 @media(max-width:550px){nav{justify-content:center}button{padding:4px 8px}main{grid-template-columns:1fr}img{height:165px;object-fit:contain}svg{height:200px}}
 </style><nav>${buttons('mode',modes,0)}${buttons('angle',[10,20,30,40,50].map(n=>n+'°'),2)}</nav>
 <main><section><img src="${png('tablet')}" alt="Tab S9 FE grooves"><img src="${png('phone')}" alt="Phone grooves" hidden></section>
 <section>${modes.flatMap((_,j)=>tablet.slots.map((_,i)=>detail(j===1,i).replace('<svg ',j===0&&i===2?'<svg ':'<svg hidden '))).join('')}</section></main>
 <label>Raised<input type="range" min="0" max="100" value="100" aria-label="Slide into the groove">Seated</label>
 <label id="fit">Total thickness<input type="range" min="6.5" max="11" step="0.1" value="6.5" aria-label="Tablet including case"><output>6.5 mm</output></label>
 <p>The tapered slots hold the lower edge at different depths depending on thickness. Slide in and out along the tilt.</p>
 <p hidden>Lower the phone behind the raised lip, on the side nearest the upright. Both arrows point to the matching grooves. The side view always puts the upright on the right.</p>
 <script>
 const poses=${JSON.stringify(poses)};
 const q=s=>[...document.querySelectorAll(s)],slider=q('input')[0];let mode=0,angle=2;
 const thickness=q('input')[1];
 function update(){
    for(const s of ['img','p'])q(s).forEach((el,j)=>el.hidden=j!==mode);
    q('svg').forEach((el,j)=>el.toggleAttribute('hidden',j!==mode*5+angle));
    const g=q('.device')[mode*5+angle],a=1-slider.value/100;
    q('#fit')[0].hidden=mode!==0;
    if(mode===0){
      const t=Number(thickness.value);
      q('output')[0].textContent=t.toFixed(1)+' mm';
      const [x,y,deg]=poses[angle][Math.round((t-6.5)*10)];
      const d=deg*Math.PI/180;
      g.setAttribute('transform','translate('+(x+24*a*Math.sin(d))+' '+(y-24*a*Math.cos(d))+') rotate('+deg+')');
      const face=g.querySelector('.face'),r=face.querySelector('rect');
      face.removeAttribute('transform');
      r.setAttribute('x',-t);r.setAttribute('width',t);
      face.querySelector('path').setAttribute('d','M-'+t/2+' -13v8m-1.6 -2l1.6 2 1.6 -2');
    }else g.setAttribute('transform','translate('+a*g.dataset.x+' '+a*g.dataset.y+')');
    for(const [id,index] of [['mode',mode],['angle',angle]])q('#'+id+' button').forEach((b,j)=>b.setAttribute('aria-pressed',j===index));
 }
 q('#mode button').forEach((b,j)=>b.onclick=()=>{mode=j;update()});
 q('#angle button').forEach((b,j)=>b.onclick=()=>{angle=j;update()});
 slider.oninput=thickness.oninput=update;update();
 </script></html>`;
 writeFileSync('Guide.html',html);
}
