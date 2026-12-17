// Temporal pose reconstruction for one shared player. Inputs are in metres,
// in the reference room. Operate on fresh copies from the cameras, never on
// the detector's landmarks or on the referee's observations.
const pairs=[7,11,13,15,19,23,25,27,31]
const parent={13:11,14:12,15:13,16:14,19:15,20:16,25:23,26:24,27:25,28:26,31:27,32:28}
const chain=[0,7,8,11,12,23,24,13,14,15,16,19,20,25,26,27,28,31,32]
const round=x=>Math.round(x*1000)/1000
const mix=(x,y,a)=>x+(y-x)*a
const clamp=(x,lo,hi)=>Math.max(lo,Math.min(x,hi))

function agreement(k,prior,i) {
  const l=k[i],r=k[i+1],a=prior[i],b=prior[i+1]
  if (!l || !r || !a || !b) return
  const x=l[0]-r[0],z=l[2]-r[2],u=a[0]-b[0],v=a[2]-b[2]
  const d=Math.hypot(x,z),e=Math.hypot(u,v)
  if (Math.min(d,e)>.10) return (x*u+z*v)/(d*e)
}

// A near-180 degree flip between adjacent exposures is usually a left/right
// label error. Check both torso axes. Do not infer the side from a crossing
// leg or a single foreshortened shoulder. See Bridgeman et al., CVPRW 2019.
export function orient(k,prior) {
  if (!prior) return
  const s=agreement(k,prior,11),h=agreement(k,prior,23)
  if (s==null && h==null) return
  if ((s ?? h)+(h ?? s)<-1.1) {
    for (const i of pairs) [k[i],k[i+1]]=[k[i+1],k[i]]
  }
}

const alpha=(dt,hz)=>1/(1+1/(2*Math.PI*dt*hz))

// Vector version of the 1€ filter (Casiez, Roussel & Vogel, CHI 2012).
// Estimate the derivative at capture intervals, then share a speed-dependent
// cutoff across axes so a diagonal kick keeps its measured direction.
function smooth(state,i,v,dt,cutoff,beta) {
  const old=state[i]
  if (!old || !dt) {
    state[i]={v,out:v,speed:[0,0,0]}
    return v
  }
  const d=alpha(dt,2)
  const speed=v.map((x,j)=>mix(old.speed[j],(x-old.v[j])/dt,d))
  const a=alpha(dt,cutoff+beta*Math.hypot(...speed))
  const out=v.map((x,j)=>mix(old.out[j],x,a))
  state[i]={v,out,speed}
  return out
}

export class Athlete {
  filters=[]
  lengths=[]

  update(k,t) {
    if (t<=this.t) return this.k
    const dt=t-this.t<=220 ? (t-this.t)/1000 : 0
    if (dt) orient(k,this.k)
    else this.lengths=[]
    const l=k[23] ?? k[24],r=k[24] ?? l
    const center=l.map((x,i)=>(x+r[i])/2)
    const root=smooth(this.filters,33,center,dt,1.8,1.7)
    for (const i of chain) {
      if (!k[i]) {
        this.filters[i]=null
        continue
      }
      // Separate body translation from joint motion. The individual Room
      // already denoises image coordinates, so respond quickly to an actual
      // kick and avoid averaging feet from different instants.
      const rel=k[i].map((x,j)=>x-center[j])
      const limb=parent[i]
      const offset=smooth(this.filters,i,rel,dt,limb ? 3.8 : 2.6,limb ? 5 : 2)
      const point=offset.map((x,j)=>x+root[j])
      const base=k[limb]
      if (base && i!==19 && i!==20 && i<31) {
        // A camera switch should not stretch the shin. Estimate each
        // segment slowly, softly penalize length changes, and bound the
        // correction so short projected limbs cannot cause large jumps.
        const length=Math.hypot(...point.map((x,j)=>x-base[j]))
        const target=this.lengths[i] ?? length
        const delta=clamp(length-target,-.09,.09)
        this.lengths[i]=target+delta*.14
        if (length>.12) {
          for (let j=0;j<3;j++) point[j]-=.70*delta*(point[j]-base[j])/length
        }
      }
      // Vertical ankle motion comes from the image. Protect the apex of a
      // kick from lag in the noisier estimates of range and bone length.
      if (i===27 || i===28) {
        const lift=clamp((k[i][1]-.2)*3,0,.8)
        point[1]=mix(point[1],k[i][1],lift)
      }
      point[1]=Math.max(.03,point[1])
      k[i]=point.map(round)
    }
    this.t=t
    return this.k=k
  }
}
