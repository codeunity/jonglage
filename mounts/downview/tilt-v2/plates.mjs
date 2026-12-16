// Group checked, oriented parts on numbered P1S geometry plates.
// Standard 3MF build transforms are rigid, with all objects on Z = 0.
import {readFileSync,writeFileSync,mkdirSync} from 'node:fs';
import {strict as assert} from 'node:assert';
import {zipSync,unzipSync,strFromU8,strToU8} from 'fflate';

const layouts={
  '01-test':[
    ['pin-test',101,128],['trial-wall',154,114],['trial-cap',154,142],['arm-test',190,128],
    ...[90,115,140,165].map(x=>['fe-side',x,170]),
    ...[90,115,140,165].map(x=>['fe-lid',x,88])
  ],
  '04-lid-arms-spacers':[
    ['lid',134,85],['arm-left',81,174,90],['arm-right',81,217,90],
    ['tail-spacer',171,201],['tail-spacer',203,201]
  ]
};
const path='3D/3dmodel.model';
export function plates(){
  mkdirSync('plates',{recursive:true});
  for(const [name,layout] of Object.entries(layouts)){
    const meshes=[],build=[],originals=[];
    let files,header;
    for(const [id,x,y,turn=0] of layout) {
      files=unzipSync(readFileSync('3mf/'+id+'.3mf'));
      const model=strFromU8(files[path]);
      header=model.split('<resources>')[0];
      const resource=model.match(/<object [^]*?<\/object>/)[0];
      originals.push(resource);
      const n=meshes.length+1;
      meshes.push(resource.replace('id="1"','id="'+n+'"'));
      const transform=turn===90?[0,1,0,-1,0,0,0,0,1,x+128,y-128,0]:
        [1,0,0,0,1,0,0,0,1,x-128,y-128,0];
      build.push('<item objectid="'+n+'" transform="'+transform.join(' ')+'"/>');
    }
    files[path]=strToU8(header+'<resources>'+meshes.join('')+'</resources><build>'+build.join('')+'</build></model>');
    const file='plates/'+name+'.3mf';
    writeFileSync(file,zipSync(files,{mtime:new Date(2026,11,16)}));
    const xml=strFromU8(unzipSync(readFileSync(file))[path]);
    const objects=Array.from(xml.matchAll(/<object id="(\d+)"[^]*?<\/object>/g));
    const items=Array.from(xml.matchAll(/<item objectid="(\d+)" transform="([^"]+)"\/>/g));
    assert.equal(objects.length,layout.length);assert.equal(items.length,layout.length);
    const bounds=items.map(([,ref,mat],i)=>{
      const [id,x,y]=layout[i];
      assert.equal(Number(ref),i+1);assert.equal(objects[i][1],ref);
      const obj=objects[i][0];
      assert.equal(obj.replace('id="'+ref+'"','id="1"'),originals[i]);
      const [a,b,c,d,e,f,g,h,k,u,v,w]=mat.split(' ').map(Number);
      assert.equal(a*e-d*b,1);
      assert.deepEqual([c,f,g,h,k,w],[0,0,0,0,1,0]);
      const lo=[256,256,256],hi=[0,0,0];
      for(const [,xx,yy,zz] of obj.matchAll(/<vertex x="([^"]+)" y="([^"]+)" z="([^"]+)"\/>/g)){
        const p=[a*xx+d*yy+u,b*xx+e*yy+v,Number(zz)];
        for(let j=0;j<3;j++){lo[j]=Math.min(lo[j],p[j]);hi[j]=Math.max(hi[j],p[j]);}
      }
      assert(Math.abs(lo[0]+hi[0]-x*2)<.0001 && Math.abs(lo[1]+hi[1]-y*2)<.0001);
      assert(lo[2]===0&&hi[2]<=250&&lo[0]>=6&&lo[1]>=6&&hi[0]<=250&&hi[1]<=250);
      assert(lo[0]>28||lo[1]>38,id+' keep-out');
      return {id,lo,hi};
    });
    let gap=Infinity;
    for(const a of bounds) for(const b of bounds) if(a!==b){
      gap=Math.min(gap,Math.max(...[0,1].map(k=>Math.max(b.lo[k]-a.hi[k],a.lo[k]-b.hi[k]))));
    }
    assert(gap>=8);
    console.log(name,items.length,'objects, minimum box spacing',gap.toFixed(2));
  }
  for(const [name,id] of [['02-stand','index-stand-v2'],['03-tray','tray']]){
    const bytes=readFileSync('3mf/'+id+'.3mf');
    writeFileSync('plates/'+name+'.3mf',bytes);
    assert(readFileSync('plates/'+name+'.3mf').equals(bytes));
  }
}

