// A small perspective renderer. All points stay in world space until the
// orbit transform. Drawing projected capsules keeps this usable without WebGL.
export class Stage {
  constructor(canvas) {
    this.canvas = canvas
    this.ctx = canvas.getContext('2d',{alpha:false})
    this.background = document.createElement('canvas')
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
        const left=Math.max(4,Math.min(w-width-4,here[0]-width/2))
        const y=Math.min(h-25,Math.max(52,here[1]>h-34 ? here[1]-19 : here[1]+18))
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
      const fill=c.createRadialGradient(p[0],p[1],0,p[0],p[1],size)
      fill.addColorStop(0,'rgba(0,4,10,'+opacity+')')
      fill.addColorStop(1,'rgba(0,4,10,0)')
      c.save()
      c.translate(p[0],p[1])
      c.scale(1,.23+.77*rise)
      c.translate(-p[0],-p[1])
      dot(p,size,fill)
      c.restore()
    }
    const parts=[], badges=[]
    function segment(a,b,r,style,fade=false) {
      if (!a || !b) return
      const start=project(a),end=project(b)
      parts.push({start,end,r,style,fade,d:(start[3]+end[3])/2})
    }
    const center = (a,b) => a && b ? a.map((v,i)=>(v+b[i])/2) : a ?? b
    for(const person of frame.players) {
      const k=person.k, s=center(k[11],k[12]), hips=center(k[23],k[24])
      if (!s || !hips) continue
      shadow(hips[0],hips[2],.54,.6)
      const add=(a,b,r,style)=>segment(a,b,r,style,person.faded)
      const head=k[0] ?? [s[0],s[1]+.24,s[2]]
      add(hips,s,.151,1)
      add(k[11],k[12],.083,1)
      add(k[23],k[24],.093,0)
      add(s,head,.062,0)
      add(head,[head[0],head[1]+.045,head[2]],.115,2)
      for(const i of [0,1]) {
        add(k[11+i],k[13+i],.064,1)
        add(k[13+i],k[15+i],.051,2)
        add(k[15+i],k[19+i] ?? k[15+i],.049,0)
        const hip=k[23+i] ?? hips
        const knee=k[25+i] ?? [hip[0]+(i ? -.105 : .105),hip[1]*.52,hip[2]-.03]
        const foot=k[27+i] ?? [knee[0],.07,knee[2]+.04]
        segment(hip,knee,.089,0,person.faded || !k[25+i])
        segment(knee,foot,.065,1,person.faded || !k[27+i])
        const toe=k[31+i] ?? [foot[0],Math.max(.05,foot[1]-.035),foot[2]-.14]
        segment(foot,toe,.055,0,person.faded || !k[31+i])
      }
      badges.push([project([head[0],head[1]+.36,head[2]]),person.id,person.faded,person.views])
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
    // A gap is an occlusion. Never draw a trajectory through it.
    let from=ball
    for(let i=index;i>0 && frame.t-frames[i].t<850;i--) {
      const a=frames[i],b=frames[i-1],prev=frames[i-2]
      if (!a.ball || !b.ball || a.t-b.t>145) break
      const weight=1-(frame.t-a.t)/850
      // Only smooth the trail. Keep the current measurement and every
      // possible contact frame in the underlying replay unchanged.
      const to = prev?.ball && b.t-prev.t<145 ?
        b.ball.map((v,j)=>.5*v+.25*(a.ball[j]+prev.ball[j])) : b.ball
      line(project(from),project(to),'rgba(63,195,255,'+.8*weight+')',1+3*weight)
      from=to
    }
    const colors=[['#b1bece','#738398','#394855'],['#edf4fc','#b1c2d1','#687b90'],['#ffffff','#d5e0ec','#8496ae']]
    for(const part of parts.sort((a,b)=>b.d-a.d)) {
      if(part.ball) {
        const [x,y,scale]=part.ball,r=Math.max(5,.092*scale)
        const gradient=c.createRadialGradient(x-.32*r,y-.38*r,.08*r,x,y,r)
        gradient.addColorStop(0,'#d7faff')
        gradient.addColorStop(.28,'#4de1ff')
        gradient.addColorStop(.75,'#008dde')
        gradient.addColorStop(1,'#0653c4')
        c.shadowBlur=15
        c.shadowColor='#12beff'
        dot(part.ball,r,gradient)
        c.shadowBlur=0
        continue
      }
      const {start:a,end:b,r,style,fade}=part
      const radius=r*(a[2]+b[2])/2
      const [x,y]=a,dx=b[0]-x,dy=b[1]-y
      const length=Math.hypot(dx,dy)
      const vx=length ? dy/length*radius : radius,vy=length ? -dx/length*radius : 0
      const light=vx+vy*.6 > 0 ? 1 : -1
      const gradient=c.createLinearGradient(x-vx*light,y-vy*light,x+vx*light,y+vy*light)
      const palette=colors[style]
      gradient.addColorStop(0,palette[1])
      gradient.addColorStop(.28,palette[0])
      gradient.addColorStop(.74,palette[1])
      gradient.addColorStop(1,palette[2])
      c.globalAlpha=fade ? .3 : 1
      line(a,b,gradient,radius*2)
      c.globalAlpha=1
    }
    c.font='bold 11px Mona, Arial, sans-serif'
    c.textAlign='center'
    c.textBaseline='middle'
    for(const [[x,y],id,faded,views] of badges) {
      if(ball && Math.hypot(projectedBall[0]-x,projectedBall[1]-y)<28) continue
      const radius=Math.max(11,c.measureText(id).width/2+4)
      if (views>1) dot([x,y],radius+1.5,'#74d7fa')
      dot([x,y],radius,faded ? '#131d2580' : '#101820')
      c.fillStyle=faded ? '#94a1aa' : '#ffae6c'
      c.fillText(id,x,y+.5)
    }
  }
}
