// The office-dashboards-3d plan measures east and south from the NW corner.
// Here x = south - 6.70 and z = east - 12.52, in metres. The clock corner,
// glass and desk in the recordings set the laptop offset and angle. Only
// the scenery uses this transform. The pose and ball coordinates stay put.
const angle=.48
const left=-6.45,right=3.05,front=-12.27,back=6.58,high=3,glass=1.205
export function officeCoordinates({x=0,z=0,yaw=0,scale=1}={}) {
  const c=Math.cos(yaw),s=Math.sin(yaw)
  const dx=.1-x,dz=5.45-z
  const ox=(c*dx+s*dz)/scale,oz=(c*dz-s*dx)/scale
  const u=Math.cos(angle+yaw),v=Math.sin(angle+yaw)
  const point=(x,y,z)=>[ox+(x*u+z*v)/scale,y,oz+(z*u-x*v)/scale]
  return {
    point,
    center:point((left+right)/2,0,(front+back)/2),
    yaw:angle+yaw,
    width:(right-left)/scale,
    depth:(back-front)/scale,
    eye:([x,y,z])=>[scale*((x-ox)*u-(z-oz)*v),y,scale*((z-oz)*u+(x-ox)*v)]
  }
}

// Cached by Stage until the orbit, viewport or reference changes. Paint
// walls only from the room side, leaving a cutaway towards the observer.
export function drawOffice(ctx,project,eye,room,print) {
  const [ex,ey,ez]=room.eye(eye)
  const p=(x,y,z)=>project(room.point(x,y,z))
  const flat=(x,z)=>p(x,0,z)
  const overhead=ey>9.6
  // Clip the floor and walls at the same bay when the near end extends
  // behind the orbit camera. Keep the whole footprint for the plan view.
  const start=!overhead && ez<-7.5 ? -7.5 : front
  const end=!overhead && ez>glass ? glass : back
  const gradient=(a,b,...colors)=>{
    const g=ctx.createLinearGradient(a[0],a[1],b[0],b[1])
    colors.forEach((color,i)=>g.addColorStop(i/(colors.length-1),color))
    return g
  }
  function face(color,...points) {
    ctx.beginPath()
    ctx.moveTo(points[0][0],points[0][1])
    for (let i=1;i<points.length;i++) ctx.lineTo(points[i][0],points[i][1])
    ctx.closePath()
    ctx.fillStyle=color
    ctx.fill()
  }
  function line(a,b,color,size=.012) {
    ctx.beginPath()
    ctx.moveTo(a[0],a[1])
    ctx.lineTo(b[0],b[1])
    ctx.lineWidth=Math.max(.6,size*(a[2]+b[2])/2)
    ctx.strokeStyle=color
    ctx.stroke()
  }
  function panel(x,z,u,v,lo,hi,color) {
    const a=p(x,lo,z),b=p(x,hi,z)
    face(Array.isArray(color) ? gradient(a,b,...color) : color,a,b,p(u,hi,v),p(u,lo,v))
  }
  function top(x,z,u,v,y,color) {
    face(color,p(x,y,z),p(u,y,z),p(u,y,v),p(x,y,v))
  }
  function box(x,z,u,v,lo,hi,base,side,cap) {
    if (ez<z || ez>v) {
      const end=ez<z ? z : v
      panel(x,end,u,end,lo,hi,base)
    }
    if (ex<x || ex>u) {
      const end=ex<x ? x : u
      panel(end,z,end,v,lo,hi,side)
    }
    if (ey>hi) top(x,z,u,v,hi,cap)
  }
  function shadow(x,z,rx,rz,opacity=.4) {
    const a=flat(x,z),b=flat(x+rx,z),d=flat(x,z+rz)
    ctx.save()
    ctx.transform(b[0]-a[0],b[1]-a[1],d[0]-a[0],d[1]-a[1],a[0],a[1])
    const g=ctx.createRadialGradient(0,0,0,0,0,1)
    g.addColorStop(0,'#2d160b')
    g.addColorStop(1,'#2d160b00')
    ctx.globalAlpha=opacity
    ctx.fillStyle=g
    ctx.fillRect(-1,-1,2,2)
    ctx.restore()
  }

  // Stagger the short oak boards. Repeat the same grain on every orbit.
  let seed=1217
  const random=()=>((seed=seed*16807%2147483647)/2147483647)
  // The dining area continues east through the glass. Clip the boards at
  // the solid partition, leaving the other rooms out of the replay.
  ctx.save()
  ctx.beginPath()
  for (const [x,z] of [[left,start],[right,start],[right,end],[0,end],[0,0],[-3.9,0],[-3.9,1.43],[left,1.43]]) {
    const [u,v]=flat(x,z)
    ctx.lineTo(u,v)
  }
  ctx.closePath()
  ctx.clip()
  top(left,start,right,end,0,gradient(flat(0,-7),flat(0,back),'#997051','#ca9664','#e0b67e','#aa825d'))
  for (let x=left;x<right;x+=.155) {
    const u=Math.min(right,x+.155)
    for (let z=front,v;z<back;z=v) {
      v=Math.min(back,z+(z===front ? .1 : .86)+random()*1.04)
      top(x,z,u,v,0,random()>.5 ? '#673a1712' : '#ffe4b81a')
      const grain=x+(u-x)*random()
      line(flat(grain,z),flat(grain,v),'#60320c0d',.01)
      line(flat(x,v),flat(u,v),'#502f171e',.007)
      line(flat(x,z),flat(x,v),'#54290925',.007)
    }
  }
  const light=flat(1.35,.8)
  const glow=ctx.createRadialGradient(light[0],light[1],0,light[0],light[1],light[2]*4.3)
  glow.addColorStop(0,'#fff9e854')
  glow.addColorStop(1,'#fff9e800')
  top(left,start,right,end,.001,glow)
  top(-3.9,-.42,0,0,0,gradient(flat(0,0),flat(0,-.42),'#46260866','#46260800'))
  top(right-.5,start,right,end,0,gradient(flat(right,0),flat(right-.5,0),'#4825085e','#48250800'))
  ctx.restore()

  const ivory=['#c9bfb0','#f4f0e7','#e4dfd5']
  const cool=['#a8aeb0','#e3e7e7','#cfd7db']
  const wall=(x,z,u,v,color)=>{
    panel(x,z,u,v,0,high,color)
    panel(x,z,u,v,0,.065,'#f1f0e9')
    line(p(x,high,z),p(u,high,v),'#fffdf3',.055)
  }
  function windows(x,z,u,v) {
    panel(x,z,u,v,.9,2.4,['#d3e2e7','#fbffff','#c0d6df'])
    for (let i=0;i<=4;i++) {
      const a=x+(u-x)*i/4,b=z+(v-z)*i/4
      line(p(a,.9,b),p(a,2.4,b),'#f8f6ef',.045)
    }
    for (let y=1.96;y<2.45;y+=.055) line(p(x,y,z),p(u,y,v),'#8e9ba8aa',.022)
    line(p(x,.9,z),p(u,.9,v),'#ffffff',.045)
  }
  if (!overhead && ez<glass) {
    panel(0,back,right,back,0,high,['#c7c5bd','#fcfdfc','#d2dfe5'])
    if (ex>0) wall(0,glass,0,back,cool)
    wall(left,1.43,-3.9,1.43,cool)
    panel(left+.18,1.43,left+1.23,1.43,0,2.4,['#b1bfc1','#fafcf4','#dbeaf2'])
    if (ex<-3.9) wall(-3.9,0,-3.9,1.43,ivory)
  }
  if (!overhead && ex>left) {
    wall(left,start,left,1.43,cool)
    for (const [a,b] of [[-12.22,-7.92],[-7.47,-3.47],[-3.02,-.37]]) if (a>=start) windows(left,a,left,b)
  }
  if (!overhead && ex<right) {
    wall(right,start,right,end,ivory)
    // The bay with the framed print is covered in the camera views.
    for (const [a,b] of [[-12.22,-7.92],[-7.47,-3.47],[1.43,5.58]]) if (a>=start && b<=end) windows(right,a,right,b)
    // Narrow, dark-framed geometric print opposite the lounge divider.
    const art=(a,b,y,h,color)=>panel(right,a,right,b,y,h,color)
    art(-3.23,-2.39,1.09,2.16,'#282a2c')
    art(-3.2,-2.42,1.12,2.13,'#faf5e8')
    art(-3.1,-2.52,1.29,1.99,'#4a5056')
    face('#bf493b',p(right,1.29,-3.1),p(right,1.65,-2.52),p(right,1.29,-2.52))
    art(-2.87,-2.7,1.49,1.82,'#e1c4a0')
  }
  if (!overhead && ez>-7.52) {
    wall(left,front,right,front,['#916e57','#bd9877','#b28d70'])
    for (let x=left;x<right;x+=.14) line(p(x,0,front),p(x,high,front),'#53301c22')
  }

  function plant(x,z,h) {
    shadow(x,z,.44,.38,.55)
    box(x-.17,z-.17,x+.17,z+.17,0,.39,'#2e302e','#1e2324','#45463c')
    for (let i=0;i<24;i++) {
      const a=i*2.4,r=.14+random()*.23
      const dx=r*Math.cos(a),dz=r*Math.sin(a),y=h*(.51+random()*.45)
      const base=p(x,.35,z),tip=p(x+dx,y,z+dz)
      const bend=p(x+dx*.32,y+.18,z+dz*.32)
      ctx.beginPath()
      ctx.moveTo(base[0],base[1])
      ctx.quadraticCurveTo(bend[0],bend[1],tip[0],tip[1])
      ctx.quadraticCurveTo(bend[0]+base[2]*.105*Math.sin(a),bend[1]+base[2]*.12,base[0],base[1])
      ctx.fillStyle=['#294c39','#68844a','#356044','#456c43'][i%4]
      ctx.fill()
    }
  }
  // Two rows of coloured dining chairs, seen end-on through the open slider.
  if (ez<glass || overhead) {
    shadow(1.6,4.83,1.32,2.1)
    const chairs=side=>{
      const x=1.6+side*.72
      for (const [z,color] of [[5.96,'#cb5135'],[5.21,'#e17d38'],[4.46,'#cc4333'],[3.71,side>0 ? '#f3c728' : '#dc5034']]) {
        for (const s of [-1,1]) for (const t of [-1,1]) {
          line(flat(x+.19*s,z+.19*t),p(x+.1*s,.45,z+.12*t),'#464343',.018)
        }
        box(x-.21,z-.2,x+.21,z+.2,.42,.465,color,color,color)
        const edge=x+.2*side
        panel(edge,z-.2,edge,z+.2,.45,.86,color)
      }
    }
    const near=ex>1.6 ? 1 : -1
    chairs(-near)
    for (const x of [1.15,2.05]) for (const z of [3.38,6.28]) {
      line(flat(x,z),p(x,.75,z),'#b2b4af',.045)
    }
    box(1.1,3.33,2.1,6.33,.704,.75,'#dedace','#b6c4c8','#f7f5eb')
    chairs(near)
    if (!overhead) {
      for (const [x,u] of [[0,.6],[1.7,right]]) {
        panel(x,glass,u,glass,0,high,['#cae6ef14','#bde3ed38','#ecfcff78'])
        panel(x,glass,u,glass,.88,1.78,'#d8e6e9bc')
        for (const edge of [x,u]) line(flat(edge,glass),p(edge,high,glass),'#67758099',.017)
        face('#ffffff26',p(x,.06,glass),p(x+.08,.06,glass),p(x+.55,high,glass),p(x+.47,high,glass))
      }
      line(p(0,high,glass),p(right,high,glass),'#637078',.036)
      line(p(1.75,.81,glass),p(1.75,1.29,glass),'#717a7b',.028)
    }
  }
  line(flat(0,glass),flat(.6,glass),'#858883',.025)
  line(flat(1.7,glass),flat(right,glass),'#858883',.025)
  plant(2.76,.76,1.01)
  plant(-4.22,-.22,1.55)
  if (!overhead && ex>0 && ez<glass) wall(0,0,0,glass,cool)
  if (!overhead && ez<0) {
    wall(-3.9,0,0,0,ivory)
    panel(-3.9,0,0,0,2.55,high,'#edeae1')
    panel(-3.9,0,0,0,2.43,2.55,['#65533d00','#65533d35'])
    // The existing scoreboard artwork echoes the blue forest print.
    const a=p(-2.81,1.94,0),b=p(-1.36,1.94,0),d=p(-2.81,.97,0)
    panel(-2.82,0,-1.35,0,.96,1.95,'#223041')
    if (print?.naturalWidth) {
      ctx.save()
      ctx.transform(b[0]-a[0],b[1]-a[1],d[0]-a[0],d[1]-a[1],a[0],a[1])
      ctx.drawImage(print,0,0,Math.min(print.naturalWidth,print.naturalHeight*1.5),print.naturalHeight,0,0,1,1)
      ctx.restore()
    }
    box(-2.102,-.252,-1.298,0,2.202,2.5,['#dad5c9','#fffdf3'],'#d1cbc0','#fffef7')
    line(p(-2.05,2.23,-.252),p(-1.35,2.23,-.252),'#98948d',.025)
    const clock=(x,y)=>p(-.53+x,1.99+y,0)
    const rim=Array.from({length:36},(_,i)=>clock(.151*Math.cos(i*Math.PI/18),.151*Math.sin(i*Math.PI/18)))
    face('#f2f1e9',...rim)
    ctx.strokeStyle='#888985'
    ctx.lineWidth=Math.max(1,rim[0][2]*.016)
    ctx.stroke()
    for (const [x,y] of [[-.072,.042],[.045,.102]]) line(clock(0,0),clock(x,y),'#383c40',.011)
    for (const y of [.93,1.01,1.09,1.17]) panel(-.19,0,-.11,0,y,y+.067,['#bab9af','#fffef6'])
    box(-3,-.31,-2.56,0,0,.24,'#33312a','#1d2222','#48473b')
  } else {
    top(-3.9,0,0,.1,.02,'#efe8d9')
    top(-.1,0,0,glass,.02,'#efe8d9')
  }

  // Each pair shares a long edge. Look at the monitor faces from the
  // chair side, and omit the bank between the observer and the playing area.
  function desk(x,join,width,side) {
    const z=join+side*.45,end=join+side*1.17
    shadow(x,z,width*.65,.74)
    for (const s of [-1,1]) for (const t of [-1,1]) {
      const px=x+s*(width/2-.16)
      line(flat(px,z+t*.36),p(px,.67,z+t*.36),'#383736',.033)
    }
    const display=()=>{
      const screen=join+side*.19
      line(p(x,.68,screen),p(x,.99,screen),'#272c31',.055)
      box(x-.42,screen-.03,x+.42,screen+.03,.8,1.3,'#22262d','#292f37','#424b53')
      if ((ez-screen)*side>0) panel(x-.39,screen,x+.39,screen,.83,1.27,['#1f3450','#426b93','#131f31'])
      top(x-.25,z-.065,x+.25,z+.065,.687,'#24272d')
    }
    const chair=()=>{
      shadow(x,end,.46,.39)
      for (const s of [-1,1]) for (const t of [-1,1]) {
        line(p(x,.12,end),p(x+.21*s,.04,end+t*.21),'#393a3b',.038)
      }
      line(p(x,.07,end),p(x,.49,end),'#2d3237',.055)
      box(x-.22,end-.24,x+.22,end+.24,.42,.49,'#272b30','#1f2429','#3a4146')
      const rest=end+.23*side
      box(x-.2,rest-.04,x+.2,rest+.04,.48,1.02,['#20262b','#434a50'],'#212426','#51565b')
    }
    const near=(ez-z)*side>0
    if (!near) chair()
    box(x-width/2,z-.45,x+width/2,z+.45,.65,.685,'#595456','#4d4743','#625e5e')
    display()
    if (near) chair()
  }
  function partition(x,z,u,v) {
    if (!overhead) {
      panel(x,z,u,v,0,high,['#bde3ed32','#ecfcff44'])
      line(flat(x,z),p(x,high,z),'#6b777d',.02)
      line(p(x,high,z),p(u,high,v),'#6b777d',.024)
    }
    line(flat(x,z),flat(u,v),'#647682',.035)
  }
  if (ez>-7.52 || overhead) {
    for (const x of [-4.54,-3.66]) for (const z of [-12.2,-9.32]) {
      line(flat(x,z),p(x,.74,z),'#a6a7a4',.05)
    }
    box(-4.6,-12.26,-3.6,-9.26,.71,.75,'#b3b1a9','#a4a8a7','#e4ded0')
    partition(left,-7.69,-1.85,-7.69)
    partition(-1.7,-12.27,-1.7,-7.9)
  }
  const banks=[]
  if (ex>-4.45 || overhead) banks.push([-5.45,-5.64,2],[-5.65,-1.42,1.6])
  if (ez>-4.35 || overhead) {
    for (const join of [-10.1,-5.25]) for (const x of [.05,2.05]) banks.push([x,join,2])
  }
  const distance=([x,z])=>Math.hypot(x-ex,z-ez)
  for (const [x,join,width] of banks.sort((a,b)=>distance(b)-distance(a))) {
    const near=ez>join ? 1 : -1
    desk(x,join,width,-near)
    desk(x,join,width,near)
  }

  // Central posts and the Vitra Alcove Plus Work, open towards the aircon.
  const post=z=>box(-1.85,z,-1.55,z+.4,0,overhead ? .1 : high,ivory,cool,'#fdfaf2')
  if (start===front) post(-7.9)
  if (ez>=-3.04) post(-3.44)
  shadow(-1.7,-2.55,1.12,.84,.6)
  for (const x of [-2.26,-1.14]) for (const z of [-2.89,-2.21]) {
    line(flat(x,z),p(x,.39,z),'#7a7770',.032)
  }
  box(-2.33,-2.97,-1.07,-2.13,.14,.43,'#ded0b8','#d7c6ab','#f5e8d0')
  const cushion=['#d5c2a3','#f6ebd6','#e8d9c0']
  box(-2.33,-2.97,-1.07,-2.85,.15,1.36,cushion,'#cebc9f','#fff2dd')
  for (const x of [-2.33,-1.19]) box(x,-2.85,x+.12,-2.13,.15,1.36,cushion,cushion,'#fff1d9')
  for (let i=1;i<10;i++) {
    const y=.15+i*.121,z=ez<-2.85 ? -2.97 : -2.85
    if (ez<-2.97 || (ez>-2.85 && y>.43 && ex>-2.33 && ex<-1.07)) {
      line(p(-2.33,y,z),p(-1.07,y,z),'#a18c6b6b')
    }
    if (ex>-1.07) line(p(-1.07,y,-2.97),p(-1.07,y,-2.13),'#a18c6b75')
  }
  if (ex>-1.07) {
    line(p(-1.06,.56,-2.93),p(-1.06,.56,-2.23),'#948675',.021)
    line(p(-1.06,.56,-2.23),flat(-1.06,-2.23),'#948675',.021)
  }
  if (ez>-2.13 || overhead) box(-1.6,-2.54,-1.18,-2.13,.68,.705,'#9b795a','#82604a','#c4a175')
  if (ez<-3.04 && (overhead || ex>-.8)) post(-3.44)
}
