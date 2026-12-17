import { ballStep } from './playback.js'

// The measured ankle sits above the sole. Drawing straight from it to
// the toe tips even a stationary foot forwards. Settle the sole near the
// floor, then let the ankle and toe rotate the shoe freely during kicks.
function shoePose(ankle,toe,fx,fz) {
  const [ax,ay,az]=ankle
  const [tx,ty,tz]=toe ?? [ax+.14*fx,ay-.06,az+.14*fz]
  const swing=Math.min(1,Math.max(0,(ty-.07)/.14,(ay-.21)/.1))
  const heel=Math.max(.058,ay-.044)
  const toeY=Math.max(.045,heel-.14,Math.min(heel+.14,ty-.016*(1-swing)))
  const heelY=(toeY+.013)*(1-swing)+heel*swing
  // Keep the shoe length fixed even when pose depth jitters. A short
  // or reversed toe direction borrows the torso heading near the floor.
  const x=tx-ax,z=tz-az
  const weak=Math.max(0,.11-Math.hypot(x,z),(.035-x*fx-z*fz)*(1-swing))
  const ux=x+fx*weak,uz=z+fz*weak
  const scale=Math.sqrt(.155**2-(heelY-toeY)**2)/Math.max(.025,Math.hypot(ux,uz))
  return {
    joint:[ax,heelY+.044,az],
    back:[ax-.12*scale*ux,heelY,az-.12*scale*uz],
    front:[ax+.88*scale*ux,toeY,az+.88*scale*uz],
    floorGap:Math.min(heelY-.058,toeY-.045)
  }
}

// A small perspective renderer. All points stay in world space until the
// orbit transform. Tapered shapes and unit gradients keep this usable without WebGL.
export class Stage {
  constructor(canvas) {
    this.canvas = canvas
    this.ctx = canvas.getContext('2d',{alpha:false})
    this.background = document.createElement('canvas')
    // Reuse unit-width materials. Each limb gets a transform rather than
    // constructing a new gradient and four colour stops on every refresh.
    const material=([light,base,dark])=>{
      const gradient=this.ctx.createLinearGradient(0,-1,0,1)
      gradient.addColorStop(0,base)
      gradient.addColorStop(.28,light)
      gradient.addColorStop(.74,base)
      gradient.addColorStop(1,dark)
      return gradient
    }
    this.fabric=material(['#f8fafc','#d2dae2','#8594a4'])
    this.shorts=material(['#707e8c','#465261','#202d3b'])
    this.skin=material(['#d0dbe4','#9eafbf','#627385'])
    this.shoe=material(['#bcc8d2','#8394a5','#394958'])
    const shell=(light,mid,dark)=>{
      const gradient=this.ctx.createRadialGradient(-.36,-.52,.04,0,0,1.1)
      gradient.addColorStop(0,light)
      gradient.addColorStop(.64,mid)
      gradient.addColorStop(1,dark)
      return gradient
    }
    this.face=shell('#ffffff','#c2d0e0','#788da8')
    this.crown=shell('#97adc5','#556d88','#314357')
    this.shade=this.ctx.createRadialGradient(0,0,0,0,0,1)
    this.shade.addColorStop(0,'#00040a')
    this.shade.addColorStop(1,'#00040a00')
    this.home()
    let last
    canvas.onpointerdown = e => {
      canvas.setPointerCapture(e.pointerId)
      last = [e.clientX,e.clientY]
    }
    canvas.onpointermove = e => {
      if (!last || !canvas.hasPointerCapture(e.pointerId)) return
      this.yaw += (last[0]-e.clientX)*.009
      this.tilt = Math.min(1.53,Math.max(.04,this.tilt+(e.clientY-last[1])*.007))
      last = [e.clientX,e.clientY]
      this.dirty = true
    }
    canvas.ondblclick = () => this.home()
  }

  home(top=false) {
    this.yaw = top ? 0 : -.39
    this.tilt = top ? 1.53 : .37
    this.dirty = true
  }

  draw(frames,index,frame=frames[index]) {
    const canvas = this.canvas
    // Changing the selected source or learning another camera only changes
    // the floor guides. Keep them out of the per-joint rendering loop.
    const combined=!!frame?.fusion
    if (combined!==this.combined) {
      this.combined=combined
      this.dirty=true
    }
    const w=this.dirty ? canvas.clientWidth : this.w, h=this.dirty ? canvas.clientHeight : this.h
    if (!w || !h) return
    this.w=w
    this.h=h
    const ratio = Math.min(devicePixelRatio || 1,1.65)
    const W=Math.round(w*ratio), H=Math.round(h*ratio)
    if (canvas.width!==W || canvas.height!==H) {
      canvas.width=this.background.width=W
      canvas.height=this.background.height=H
      this.dirty=true
    }
    let c=this.ctx
    const sn=Math.sin(this.yaw), cs=Math.cos(this.yaw)
    const rise=Math.sin(this.tilt), run=Math.cos(this.tilt)
    // Top view includes the floor between the cameras as well as players
    // at the far end. Use a fixed room scale so a missed pose never zooms
    // the whole scene in or out.
    const top=Math.max(0,(rise-.4)/.6)
    const focusZ=3.45+.75*top
    const focus=Math.min(w/(7.25+3.45*top),h/(5.1+6.05*top))*9
    const project = ([x,y,z]) => {
      const along=x*sn+(z-focusZ)*cs
      const d=9+along*run-(y-1.08)*rise
      const scale=focus/Math.max(1,d)
      return [w*.5+(x*cs-(z-focusZ)*sn)*scale,h*.5-((y-1.08)*run+along*rise)*scale,scale,d]
    }
    function line(a,b,color,width=1) {
      c.beginPath()
      c.moveTo(a[0],a[1])
      c.lineTo(b[0],b[1])
      c.strokeStyle=color
      c.lineWidth=width
      c.stroke()
    }
    function dot([x,y],size,color,ratio=1) {
      c.beginPath()
      c.ellipse(x,y,size,size*ratio,0,0,Math.PI*2)
      c.fillStyle=color
      c.fill()
    }
    // The projected floor and camera depend only on size and orbit.
    if (this.dirty) {
      c=this.background.getContext('2d',{alpha:false})
      c.setTransform(ratio,0,0,ratio,0,0)
      const bg=c.createRadialGradient(w*.5,h*.6,1,w*.5,h*.6,w*.65)
      bg.addColorStop(0,'#2b3a47')
      bg.addColorStop(.63,'#18232e')
      bg.addColorStop(1,'#0c141d')
      c.fillStyle=bg
      c.fillRect(0,0,w,h)
      c.lineCap='round'
      for(let i=-16;i<=16;i++) {
        const ink = i%2 ? '#c1e3ff0b' : '#c1e3ff19'
        line(project([i*.5,0,-4]),project([i*.5,0,12]),ink)
        line(project([-8,0,4+i*.5]),project([8,0,4+i*.5]),ink)
      }
      if (!combined) {
        const camera=project([0,.01,0])
        c.setLineDash([6,7])
        for(const side of [-1,1]) line(camera,project([side*5,0,7]),'#ff95483f',1.3)
        c.setLineDash([])
        dot(camera,4,'#ff994a')
      }
      this.dirty=false
      c=this.ctx
    }
    c.resetTransform()
    c.drawImage(this.background,0,0)
    c.setTransform(ratio,0,0,ratio,0,0)
    c.lineCap='round'
    if (!frame) return
    // Draw the estimated camera positions and viewing directions on the
    // floor, behind the players. The reference camera defines the origin.
    if (combined) {
      c.font='600 11px Mona, Arial, sans-serif'
      c.textBaseline='middle'
      c.textAlign='center'
      for (const {name,x,z,yaw} of frame.fusion.cameras) {
        const here=project([x,.02,z])
        if (here[3]<1) continue
        const ink=name===frame.fusion.primary ? '#ffae6c' : '#74d7fa'
        const visible=here[0]>=0 && here[0]<=w && here[1]>=0 && here[1]<=h
        if (visible) for (const offset of [-.42,.42]) {
          const to=project([x-.85*Math.sin(yaw+offset),.02,z+.85*Math.cos(yaw+offset)])
          line(here,to,ink+'85',1.5)
        }
        if (visible) {
          dot(here,6,'#0c1825')
          dot(here,3.8,ink)
        }
        const width=c.measureText(name).width+14
        // Keep the phone name outside the playing area when a nearby
        // player stands in front of the camera marker.
        const side=here[0]<w/2 ? -1 : 1
        const shift=visible && name!==frame.fusion.primary ? side*(width/2+31) : 0
        const left=Math.max(4,Math.min(w-width-4,here[0]+shift-width/2))
        const y=Math.min(h-25,Math.max(52,here[1]>h-34 ? here[1]-19 : here[1]+18))
        if (shift && Math.abs(left+width/2-here[0])>width/2+8) {
          line(here,[left+(side<0 ? width : 0),y],ink+'70',1)
        }
        c.fillStyle='#0a1622d9'
        c.beginPath()
        c.roundRect(left,y-9,width,18,6)
        c.fill()
        c.fillStyle=ink
        c.fillText(name,left+width/2,y+.5)
      }
    }
    const shadow = (x,z,r,opacity) => {
      const p=project([x,0,z]), size=r*p[2]
      c.save()
      c.setTransform(size*ratio,0,0,size*ratio*(.23+.77*rise),p[0]*ratio,p[1]*ratio)
      c.globalAlpha=opacity
      c.fillStyle=this.shade
      c.fillRect(-1,-1,2,2)
      c.restore()
    }
    const parts=[], badges=[]
    function segment(a,b,r,tip,style,fade,shape) {
      if (!a || !b) return
      const start=project(a),end=project(b)
      parts.push({start,end,r,tip,style,fade,shape,d:(start[3]+end[3])/2})
    }
    const between=(a,b,t)=>[a[0]+t*(b[0]-a[0]),a[1]+t*(b[1]-a[1]),a[2]+t*(b[2]-a[2])]
    for(const person of frame.players) {
      const {k,id,faded}=person
      if (!(k[11] || k[12]) || !(k[23] || k[24])) continue
      const {fabric,skin,shorts,shoe}=this
      // Infer the heading from the anatomical left/right order. A profile
      // view sees the depth of the rib cage instead of its full width.
      const side=k[11] && k[12] ? 11 : k[23] && k[24] ? 23 : 0
      const dx=side ? k[side+1][0]-k[side][0] : -1
      const dz=side ? k[side+1][2]-k[side][2] : 0
      const width=Math.max(.08,Math.hypot(dx,dz))
      const fx=-dz/width,fz=dx/width
      const facing=fz*cs+fx*sn,front=Math.abs(facing)
      // Losing one shoulder should not move the sternum onto the other
      // shoulder. Recover the centre using the hips, and vice versa.
      const across=(p,n)=>[p[0]+n*fz,p[1],p[2]-n*fx]
      const center=(j,r)=>k[j] && k[j+1] ? between(k[j],k[j+1],.5) :
        across(k[j] ?? k[j+1],side ? (k[j] ? r : -r) : 0)
      const s=center(11,.18),hips=center(23,.106)
      shadow(hips[0],hips[2],.56,faded ? .21 : .48)
      const head=k[0] ?? [s[0],s[1]+.24,s[2]]
      segment(k[23],k[24],.096,.096,shorts,faded)
      segment(between(s,hips,.035),between(s,hips,.88),.14+.073*front,.111+.043*front,fabric,faded,'shirt')
      segment(between(s,head,.18),head,.059,.055,skin,faded || !k[0])
      const skull=project([head[0],head[1]+.021,head[2]])
      parts.push({skull,facing,side:fx*cs-fz*sn,d:skull[3]-.08,fade:faded || !k[0]})
      for(const i of [0,1]) {
        const sign=i ? 1 : -1
        const shoulder=k[11+i] ?? across(s,.18*sign),wrist=k[15+i]
        const elbow=k[13+i] ?? (wrist && between(shoulder,wrist,.5))
        if (elbow) {
          const fadeArm=faded || !k[11+i] || !k[13+i]
          const cuff=between(shoulder,elbow,.48)
          segment(shoulder,cuff,.076,.064,fabric,fadeArm,'sleeve')
          segment(cuff,elbow,.052,.044,skin,fadeArm)
        }
        segment(elbow,wrist,.051,.033,skin,faded || !k[13+i])
        segment(wrist,k[19+i] ?? wrist,.041,.04,skin,faded)
        const hip=k[23+i] ?? across(hips,.106*sign)
        const toe=k[31+i],ankle=k[27+i] ?? (toe && [toe[0]-.13*fx,toe[1]+.035,toe[2]-.13*fz])
        const knee=k[25+i] ?? (ankle ? between(hip,ankle,.5) : [hip[0],hip[1]*.52,hip[2]])
        const foot=ankle ?? [knee[0],Math.max(.095,knee[1]-.43),knee[2]]
        const {joint,back,front,floorGap}=shoePose(foot,toe,fx,fz)
        const hem=between(hip,knee,.57),calf=between(knee,joint,.35)
        const fadeThigh=faded || !k[23+i] || !k[25+i],fadeShin=faded || !k[25+i] || !k[27+i]
        segment(hip,hem,.097,.083,shorts,fadeThigh)
        segment(hem,knee,.069,.055,skin,fadeThigh)
        segment(knee,calf,.055,.062,skin,fadeShin)
        segment(calf,joint,.061,.036,skin,fadeShin)
        if (floorGap<.34 && ankle && !faded) {
          shadow((back[0]+front[0])*.5,(back[2]+front[2])*.5,.18,.81*(1-floorGap/.34))
        }
        segment(back,front,.058,.045,shoe,faded || !toe || !k[27+i],'shoe')
      }
      const badge=project([head[0],head[1]+.36,head[2]])
      badge[1]=Math.min(badge[1],skull[1]-.12*skull[2]-15)
      badges.push([badge,id,faded,person.views])
    }
    const ball=frame.ball
    const projectedBall=ball && project(ball)
    if (ball) {
      const ground=project([ball[0],0,ball[2]])
      shadow(ball[0],ball[2],.2,.72)
      c.setLineDash([3,5])
      line(ground,projectedBall,'#68dcff99',1.3)
      c.setLineDash([])
      dot(ground,4,'#51d4ff',.4+.6*rise)
      parts.push({ball:projectedBall,d:projectedBall[3]})
    }
    // Stop the trail at gaps, angle changes and implausible target jumps.
    let from=ball
    // In a replay the ball may have advanced past the last sampled point.
    // Keep that point in the trail so a kick doesn't cut across the arc.
    if (ballStep(frames[index],frame)) {
      from=frames[index].ball
      line(projectedBall,project(from),frame.ballEstimated ? '#3fc3ff52' : '#3fc3ffcc',4)
    }
    for(let i=index;from && i>0 && frame.t-frames[i].t<850;i--) {
      const a=frames[i],b=frames[i-1],prev=frames[i-2]
      if (!ballStep(b,a)) break
      const weight=1-(frame.t-a.t)/850
      // Only smooth the trail. Keep the current measurement and every
      // possible contact frame in the underlying replay unchanged.
      const to = ballStep(prev,b) ?
        b.ball.map((v,j)=>.5*v+.25*(a.ball[j]+prev.ball[j])) : b.ball
      const alpha=a.ballEstimated || b.ballEstimated ? .32 : .8
      line(project(from),project(to),'rgba(63,195,255,'+alpha*weight+')',1+3*weight)
      from=to
    }
    for(const part of parts.sort((a,b)=>b.d-a.d)) {
      if(part.ball) {
        const [x,y,scale]=part.ball,r=Math.max(5,.092*scale)
        c.setTransform(ratio,0,0,ratio,0,0)
        c.globalAlpha=frame.ballEstimated ? .54 : 1
        const halo=c.createRadialGradient(x,y,r,x,y,r+11)
        halo.addColorStop(0,'#12beff88')
        halo.addColorStop(1,'#12beff00')
        dot(part.ball,r+11,halo)
        const gradient=c.createRadialGradient(x-.32*r,y-.38*r,.08*r,x,y,r)
        gradient.addColorStop(0,'#d7faff')
        gradient.addColorStop(.28,'#4de1ff')
        gradient.addColorStop(.75,'#008dde')
        gradient.addColorStop(1,'#0653c4')
        dot(part.ball,r,gradient)
        continue
      }
      if (part.skull) {
        const [x,y,scale]=part.skull
        const m=.1*scale*ratio
        c.setTransform(m,0,0,m*(1.22-.22*rise),x*ratio,y*ratio)
        c.globalAlpha=part.fade ? .3 : 1
        dot([0,0],1,this.face)
        // A two-tone shell gives a heading cue without drawing facial
        // features. From overhead most of the crown is in view.
        const side=part.side,band=.09+.51*part.facing+.52*rise
        c.beginPath()
        c.arc(0,0,1,Math.PI,2*Math.PI)
        c.bezierCurveTo(1,band-1.04*side,-1,band+1.04*side,-1,0)
        c.fillStyle=this.crown
        c.fill()
        continue
      }
      const {start:a,end:b,r,tip,style,fade,shape}=part
      const radius=r*(a[2]+b[2])/2
      const [x,y]=a,dx=b[0]-x,dy=b[1]-y
      const length=Math.hypot(dx,dy)
      const u=length ? dx/length : 1,v=length ? dy/length : 0
      const light=-v+u*.6 > 0 ? 1 : -1
      const m=radius*ratio
      c.setTransform(m*u,m*v,-m*v*light,m*u*light,x*ratio,y*ratio)
      c.globalAlpha=fade ? .3 : 1
      const size=length/radius,end=tip/r
      c.fillStyle=style
      c.beginPath()
      if (shape==='shirt') {
        // Cut the jersey close to the waist, with a rounder upper chest.
        c.moveTo(0,-1)
        c.bezierCurveTo(.47*size,-1,.6*size,-end*.91,size,-end)
        c.bezierCurveTo(size+.58,-end,size+.58,end,size,end)
        c.bezierCurveTo(.6*size,end*.91,.47*size,1,0,1)
        c.bezierCurveTo(-.62,1,-.62,-1,0,-1)
      } else if (shape==='shoe') {
        // Blend the instep and flat sole into a round silhouette as the
        // shoe turns towards the lens or the view rotates overhead.
        const side=run*Math.abs(u)*Math.min(1,size*.55)
        const sole=u*light<0 ? -1 : 1
        const instep=sole*(end-.34*side)
        c.moveTo(-1,0)
        c.bezierCurveTo(-1,-.55*sole,-.55,-sole,0,-sole)
        c.bezierCurveTo(.36*size,-sole,.48*size,-instep,size,-instep)
        c.bezierCurveTo(size+.55*end,-instep,size+end,-.55*instep,size+end,0)
        c.bezierCurveTo(size+end,.55*sole*end,size+.55*end,sole*end,size,sole*end)
        c.lineTo(-.46*side,sole)
        c.bezierCurveTo(-.55-.36*side,sole,-1,.55*sole,-1,0)
      } else if (shape==='sleeve') {
        c.arc(0,0,1,Math.PI/2,Math.PI*1.5)
        c.lineTo(size,-end)
        c.quadraticCurveTo(size+.39,0,size,end)
      } else {
        c.arc(0,0,1,Math.PI/2,Math.PI*1.5)
        c.arc(size,0,end,-Math.PI/2,Math.PI/2)
      }
      c.fill()
    }
    c.setTransform(ratio,0,0,ratio,0,0)
    c.globalAlpha=1
    if (ball) {
      // Keep the measured location visible when a rendered leg covers it.
      // A dashed ring distinguishes a prediction from a camera observation.
      const [x,y,scale]=projectedBall
      c.beginPath()
      c.arc(x,y,Math.max(5,.092*scale)+2,0,Math.PI*2)
      if (frame.ballEstimated) c.setLineDash([3,4])
      c.strokeStyle='#03213c99'
      c.lineWidth=2.8
      c.stroke()
      c.strokeStyle='#70ddff'
      c.lineWidth=1.2
      c.stroke()
      c.setLineDash([])
    }
    c.font='bold 11px Mona, Arial, sans-serif'
    c.textAlign='center'
    c.textBaseline='middle'
    for(const [[x,y],id,faded,views] of badges) {
      if(ball && Math.hypot(projectedBall[0]-x,projectedBall[1]-y)<28) continue
      const radius=Math.max(11,c.measureText(id).width/2+4)
      if (views>1) dot([x,y],radius+1.5,'#74d7fa')
      dot([x,y],radius,faded ? '#131d2580' : '#101820')
      c.fillStyle=faded ? '#94a1aa' : '#f1f5f9'
      c.fillText(id,x,y+.5)
    }
  }
}
