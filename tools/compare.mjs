import fs from 'node:fs'

const [before,after,file]=process.argv.slice(2)
if (!file || !/\.html$/i.test(file)) throw new Error('node tools/compare.mjs before.json after.json report.html')
const [a,b]=[before,after].map(path=>JSON.parse(fs.readFileSync(path,'utf8')))
if (!a.input || a.version!==1 || b.version!==1 || a.input!==b.input || a.labels!==b.labels)
  throw new Error('Use the same tracking log and touch labels for both runs')

const esc=v=>String(v).replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;')
const time=t=>Math.floor(t/60)+':'+(t%60).toFixed(1).padStart(4,'0')
const value=(n,unit)=>n==null ? '—' : esc(n)+unit
function row(label,get,unit='',max=0) {
  const x=get(a),y=get(b)
  const scale=max || 1.05*Math.max(x,y,1)
  const width=n=>Math.min(100,Math.max(0,100*n/scale))
  return '<div class="row"><span>'+label+'</span><div class="bars" aria-hidden="true">'+
    '<i style="width:'+width(x)+'%"></i><i style="width:'+width(y)+'%"></i></div>'+
    '<span>'+value(x,unit)+'</span><b>'+value(y,unit)+'</b></div>'
}
const pair=(get,unit='')=>value(get(a),unit)+' → '+value(get(b),unit)
const header='<div class="row key"><span>Measure</span><span></span><span>Before</span><b>After</b></div>'
const scoring=b.touches ? [
  row('Scoring touches found',r=>r.touches.matches,' / '+Number(b.touches.expected),b.touches.expected),
  row('Missed touches',r=>r.touches.missed.length),
  row('Touch recall',r=>r.touches.recall,'%',100),
  row('Ball near player at touch¹',r=>r.contacts.within50cm,' / '+Number(b.contacts.tested),b.contacts.tested),
  '<p>'+Number(b.touches.windows)+' hand-labelled stretches · ±'+Number(b.touches.toleranceMs)+' ms · extra points '+
  pair(r=>r.touches.extra.length)+'. '+(b.touches.missed.length ? 'Remaining misses at '+
    b.touches.missed.map(time).join(', ')+'.' : '')+'</p>'
].join('') : '<p>No touch labels supplied. The total number of calls cannot establish scoring accuracy.</p>'
const landings=b.landings && a.landings ? [
  row('Floor calls on time',r=>r.landings.matches,' / '+Number(b.landings.expected),b.landings.expected),
  row('Missed landings',r=>r.landings.missed.length),
  row('Extra floor calls',r=>r.landings.extra.length),
  '<p>Reviewed intervals only · ±'+Number(b.landings.toleranceMs)+' ms. '+
    (b.landings.missed.length ? 'Remaining misses at '+b.landings.missed.map(time).join(', ')+'.' : '')+'</p>'
].join('') : ''
const html=`<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Jonglage · Tracking comparison</title>
<style>
*{box-sizing:border-box}
body{margin:0;color:var(--foreground,#263144);font:14px/1.45 var(--font-sans,system-ui,sans-serif);font-variant-numeric:tabular-nums}
main{max-width:800px;margin:auto}
.key,.key b{font-weight:600}
.row{display:grid;grid-template-columns: minmax(160px,1.35fr) minmax(62px,1fr) 82px 82px;gap:14px;align-items:center;padding:6px 0}
.row>:nth-child(n+3){text-align:right}
.key{border-bottom:1px solid var(--border,#d4dde7);margin-top:5px}
.key>:nth-child(3){color:var(--muted-foreground,#606d7a)}
.key>:nth-child(n+3):before{content:'';display:inline-block;width:8px;height:8px;border-radius:2px;margin-right:6px;background:var(--muted-foreground,#8191a4)}
.key>b:last-child:before,.bars i:last-child{background:var(--chart-2,#008879)}
.bars{display:grid;gap:3px}
.bars i{height:6px;display:block;background:var(--muted-foreground,#8191a4);border-radius:0 3px 3px 0}
.bars i:first-child{opacity:.6}
p,small,summary{font-size:13px;color:var(--muted-foreground,#526278)}
p{margin:6px 0 11px}h2{font-size:15px;margin:17px 0 3px;border-top:1px solid var(--border,#d4dde7);padding-top:12px}
summary{cursor:pointer;font-weight:600;padding:7px 0}
@media(max-width:550px){.row{grid-template-columns:1fr 67px 67px;gap:3px 7px;padding:5px 0}.bars{grid-column:1/-1;grid-row:2}.bars i{height:4px}.key>span:nth-child(2){display:none}body{font-size:13px}}
@media print{.bars{print-color-adjust:exact}}
</style></head>
<body><main>
<small>${esc(b.source)} · ${Number(b.durationSec)} seconds</small>
${header}
${scoring}
${landings}
<h2>Ball motion</h2>
${row('Live velocity change · p95',r=>r.live.jumpP95,' m/s')}
${row('Replay velocity change · p95',r=>r.replay.jumpP95,' m/s')}
${row('Live steps above 12 m/s',r=>r.live.stepsOver12)}
${row('Hidden positions within 20 cm',r=>r.holdout.within20cmPct,'%',100)}
<p>Live play is simulated from packet times. Smaller velocity changes indicate steadier motion. We hid ${Number(b.holdout.tested)} ball observations and compared the reconstructions with the withheld positions.</p>
<h2>Players</h2>
${row('Frames showing four people',r=>r.players.fourPlayersPct,'%',100)}
${row('More than four people',r=>r.players.extraPlayersPct,'%',100)}
${row('Hip jitter · p95',r=>r.players.pelvisJitterP95Cm,' cm')}
${row('Limb length change · p95',r=>r.players.limbVariationP95Cm,' cm')}
${row('Abrupt shoulder flips',r=>r.players.shoulderFlips)}
<p>Figures include faded tracks. Interpret these counts against the group size in the video.</p>
<details><summary>More measurements and limitations</summary>
${header}
${row('Live ball visible',r=>r.live.visiblePct,'%',100)}
${row('Live playhead delay',r=>Math.round(r.live.lagMedianMs),' ms')}
${row('Replay ball speed · p95',r=>r.replay.speedP95,' m/s')}
${row('Hidden positions recovered',r=>r.holdout.recoveryPct,'%',100)}
${row('Median error on recoveries',r=>r.holdout.medianErrorCm,' cm')}
${row('Ankles visible',r=>r.players.anklesSeenPct,'%',100)}
${row('Raised leg',r=>r.players.raisedLegPct,'%')}
${b.touches ? row('Touch F1',r=>r.touches.f1,'%',100)+row('Median gap at touch¹',r=>r.contacts.medianGapCm,' cm') : ''}
<p>Each pair starts at zero and shares its own scale. The 95th percentile (p95) describes the upper end of motion. Some jumps are genuine impacts. The median recovery error covers only successful reconstructions, so the two sets can differ.</p>
</details>
<p>${b.touches?'¹ Within 50 cm of a visible body landmark at the marked time. Nearby players can be bystanders. ':''}These are estimates from camera data, without independent motion capture. Some labels infer hidden returns from the visible trajectory.</p>
</main></body></html>`
fs.writeFileSync(file,html)
