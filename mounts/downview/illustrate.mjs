// Orthographic CAD illustrations. Direct triangle projection + depth maps for
// soft shadows. No remote renderer, display server, textures or photo inputs.
import {mkdirSync,writeFileSync} from 'node:fs';
import {deflateSync,crc32} from 'node:zlib';
const word=n=>{const bytes=Buffer.alloc(4); bytes.writeUInt32BE(n); return bytes};
function png(w,h,rgb){
  const chunk=(tag,bytes)=>{
    const data=Buffer.concat([Buffer.from(tag),bytes]);
    return Buffer.concat([word(bytes.length),data,word(crc32(data))]);
  };
  const idat=Buffer.alloc(h*(1+3*w));
  for(let y=0;y<h;y++) rgb.copy(idat,1+y*(1+3*w),y*3*w,(y+1)*3*w);
  return Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),
    chunk('IHDR',Buffer.concat([word(w),word(h),Buffer.from([8,2,0,0,0])])),
    chunk('IDAT',deflateSync(idat,{level:9})),chunk('IEND',Buffer.alloc(0))]);
}
const norm=v=>{const d=Math.hypot(...v)||1;return v.map(x=>x/d)};
const cross=([x,y,z],[a,b,c])=>[y*c-z*b,z*a-x*c,x*b-y*a];
const minus=(p,q)=>p.map((x,j)=>x-q[j]);
const dot=(p,q)=>p[0]*q[0]+p[1]*q[1]+p[2]*q[2];
const projection=(p,basis)=>basis.map(b=>dot(p,b));
function frame(v){
  const z=norm(v),x=norm(cross([0,0,1],z));
  return [x,cross(x,z),z];
}
const hex=color=>color.match(/../g).map(c=>parseInt(c,16));
function dataOf(scene) {
  const vertices=[],faces=[];
  for(const [object,color] of scene) {
    const {vertProperties:vv,triVerts:tt,numProp}=object.getMesh();
    const start=vertices.length, rgb=hex(color);
    for(let i=0;i<vv.length;i+=numProp) vertices.push([vv[i],vv[i+1],vv[i+2]]);
    for(let i=0;i<tt.length;i+=3) {
      const a=tt[i]+start,b=tt[i+1]+start,c=tt[i+2]+start;
      const n=norm(cross(minus(vertices[b],vertices[a]),minus(vertices[c],vertices[a])));
      faces.push({a,b,c,n,rgb});
    }
  }
  return {vertices,faces};
}
function draw(data,basis,w,h,margin,indices) {
  const depth=new Float32Array(w*h).fill(-1e8);
  const pts=data.vertices.map(v=>projection(v,basis));
  const lo=[1e9,1e9],hi=[-1e9,-1e9];
  for (const p of pts) for(let j=0;j<2;j++){
    lo[j]=Math.min(lo[j],p[j]);hi[j]=Math.max(hi[j],p[j]);
  }
  const scale=(1-margin)*Math.min(w/(hi[0]-lo[0]),h/(hi[1]-lo[1]));
  const dx=(w-scale*(hi[0]+lo[0]))/2,dy=(h-scale*(hi[1]+lo[1]))/2;
  for (const p of pts){p[0]=p[0]*scale+dx;p[1]=p[1]*scale+dy}
  for(let i=0;i<data.faces.length;i++){
    const f=data.faces[i],a=pts[f.a],b=pts[f.b],c=pts[f.c];
    const x0=Math.ceil(Math.min(a[0],b[0],c[0])), x1=Math.floor(Math.max(a[0],b[0],c[0]));
    const y0=Math.ceil(Math.min(a[1],b[1],c[1])), y1=Math.floor(Math.max(a[1],b[1],c[1]));
    const ux=b[0]-a[0],uy=b[1]-a[1],vx=c[0]-a[0],vy=c[1]-a[1];
    const den=ux*vy-uy*vx;
    if(den>=-1e-8)continue;
    for(let y=y0;y<=y1;y++)for(let x=x0;x<=x1;x++){
      const u=((x-a[0])*vy-(y-a[1])*vx)/den;
      const v=((y-a[1])*ux-(x-a[0])*uy)/den;
      if(u<-1e-7||v<-1e-7||u+v>1.0000001)continue;
      const z=a[2]+u*(b[2]-a[2])+v*(c[2]-a[2]),k=x+y*w;
      if(z>depth[k]){depth[k]=z;if(indices)indices[k]=i}
    }
  }
  return {scale,dx,dy,depth};
}
export function render(id,scene,view,w=900,h=900,margin=.07,passes=28) {
  const data=dataOf(scene),basis=frame(view),[ex,ey,ez]=basis;
  const W=w*2,H=h*2,N=W*H,idAt=new Int32Array(N).fill(-1);
  const {depth,scale,dx,dy}=draw(data,basis,W,H,margin,idAt);
  const lighting=new Float32Array(N),sampleIndices=[];
  for(let i=0;i<N;i++) if(idAt[i]>=0) sampleIndices.push(i);
  const light=norm([-0.5*ex[0]+.4*ez[0],-.5*ex[1]+.4*ez[1],1]);
  const spec=norm(light.map((v,j)=>v+ez[j]));
  const nfaces=data.faces.length;
  const weights=new Float32Array(nfaces),gloss=new Float32Array(nfaces);
  for(let i=0;i<nfaces;i++){
    const f=data.faces[i];
    gloss[i]=23*Math.pow(Math.max(0,dot(f.n,spec)),20)+
     9*Math.pow(1-Math.max(0,dot(f.n,ez)),3);
  }
  const S=1152;
  for(let j=0;j<passes;j++){
    const z=1-2*(j+.5)/passes,a=j*2.39996323,r=Math.sqrt(1-z*z);
    const sun=frame([r*Math.cos(a),r*Math.sin(a),z]);
    const m=draw(data,sun,S,S,.015,null);
    const k=4/passes*(.50+.33*z+2.25*Math.pow(Math.max(0,dot(sun[2],light)),5));
    const bias=new Float32Array(nfaces);
    for(let i=0;i<nfaces;i++){
      const dotN=dot(data.faces[i].n,sun[2]);
      weights[i]=Math.max(0,dotN)*k;
      bias[i]=.08+.76/(m.scale*Math.max(.01,dotN));
    }
    const [u,v,t]=sun.map(axis=>projection(axis,basis));
    for(let j=0;j<sampleIndices.length;j++){
      const i=sampleIndices[j],idx=idAt[i];
      if(weights[idx]<=0)continue;
      const x=(i%W-dx)/scale,y=(Math.floor(i/W)-dy)/scale,z=depth[i];
      const px=Math.round(m.dx+m.scale*(u[0]*x+u[1]*y+u[2]*z));
      const py=Math.round(m.dy+m.scale*(v[0]*x+v[1]*y+v[2]*z));
      const gap=m.depth[py*S+px]-(t[0]*x+t[1]*y+t[2]*z);
      if(gap<bias[idx])lighting[i]+=weights[idx];
    }
  }
  const rgb=Buffer.alloc(w*h*3), bg=[242,245,246];
  for(let y=0;y<h;y++)for(let x=0;x<w;x++){
    let rr=0,gg=0,bb=0;
    for(let yy=0;yy<2;yy++)for(let xx=0;xx<2;xx++){
      const i=(y*2+yy)*W+(x*2+xx),idx=idAt[i];
      if(idx<0){rr+=bg[0];gg+=bg[1];bb+=bg[2];continue}
      const {rgb:c}=data.faces[idx];
      const k=Math.sqrt(.14+.80*lighting[i]),shine=gloss[idx]*Math.min(1,k);
      rr+=Math.min(255,k*c[0]+shine);gg+=Math.min(255,k*c[1]+shine);bb+=Math.min(255,k*c[2]+shine);
    }
    const j=3*(y*w+x);rgb[j]=rr/4;rgb[j+1]=gg/4;rgb[j+2]=bb/4;
  }
  mkdirSync('images',{recursive:true});
  writeFileSync('images/'+id+'.png',png(w,h,rgb));
  console.log('Rendered',id);
}

