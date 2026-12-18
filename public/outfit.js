// Only small patches on the clothing are read. Keep median RGB values, never
// the camera pixels, and use the same capture as the landmarks.
export function patchColor(ctx, x, y, radius) {
  const size = Math.min(17, 2 * Math.floor(radius) + 1)
  x = Math.round(x - size / 2)
  y = Math.round(y - size / 2)
  if (x < 0 || y < 0 || x + size > ctx.canvas.width || y + size > ctx.canvas.height) return null
  const pixels = ctx.getImageData(x, y, size, size).data
  const channel = new Uint8Array(size * size)
  return [0, 1, 2].map(c => {
    for (let i = 0; i < channel.length; i++) channel[i] = pixels[4*i + c]
    return channel.sort()[Math.floor(channel.length / 2)]
  })
}

const clamp = (x,lo,hi) => Math.min(hi,Math.max(lo,x))
const sum = rgb => rgb[0]+rgb[1]+rgb[2]
const visible = p => p?.visibility >= .55
const median = colors => [0,1,2].map(i=>colors.map(rgb=>rgb[i]).sort((a,b)=>a-b)[colors.length>>1])

// A toe often lands on the floor a few pixels past a sock. Look along
// the instep and prefer the patch that stands out from its surroundings.
function footwear(ctx,ankle,toe,scale) {
  if (!(ankle?.visibility>=.72 && toe?.visibility>=.72)) return
  const {width:w,height:h}=ctx.canvas
  const dx=(toe.x-ankle.x)*w,dy=(toe.y-ankle.y)*h
  if (Math.hypot(dx,dy)<.08*scale || toe.y*h>h-.05*scale) return
  const x=ankle.x*w+dx*.6,y=ankle.y*h+dy*.6
  const read=(x,y)=>patchColor(ctx,x,y,.032*scale)
  const sides=[read(x-.21*scale,y),read(x+.21*scale,y)].filter(Boolean)
  if (!sides.length) return
  let best,contrast=45
  for (const t of [0,.21,-.24]) {
    const color=read(x+t*dx,y+t*dy)
    if (!color) continue
    const distance=Math.min(...sides.map(bg=>Math.hypot(...color.map((v,i)=>v-bg[i]))))
    if (distance>contrast) {
      best=color
      contrast=distance
    }
  }
  return best
}

// Allow shadow across the elbow or knee. Ignore ambiguous transitions and
// require agreement from both sides or repeated observations on one side.
function coverage(garment, limb) {
  if (!garment || !limb) return 0
  const light = clamp((sum(limb)+1)/(sum(garment)+1),.72,1.3)
  const distance = Math.hypot(...garment.map((v,i)=>v*light-limb[i]))
  return distance < 35 ? 1 : distance > 65 ? -1 : 0
}

// Relative to the torso scale used by Room. Restrict breadth estimates to
// broadside shoulders and stature to nearly straight supporting legs. Neither
// is an absolute measurement or an input to player matching.
function proportions(out, k, w, h, scale) {
  if (![11,12,23,24].every(i=>visible(k[i])) ||
      (k[23].y+k[24].y-k[11].y-k[12].y)*h < 1.86*scale) return
  const update = (key,n,lo,hi) => {
    const v = clamp(n,lo,hi)
    out[key] = Math.round(1000*(out[key] == null ? v : .85*out[key]+.15*v))/1000
  }
  if (Math.abs(k[11].x-k[12].x)*w > .47*scale && Math.abs(k[11].y-k[12].y)*h < .22*scale) {
    const span = (a,b) => Math.hypot((a.x-b.x)*w/scale,
      a.z != null && b.z != null ? (a.z-b.z)/.51 : 0)
    const shoulders = span(k[11],k[12])/.65, hips = span(k[23],k[24])/.39
    update('build',.7*shoulders+.3*hips,.82,1.2)
  }
  let leg = 0
  for (const i of [23,24]) {
    const hip=k[i], knee=k[i+2], ankle=k[i+4]
    if (!visible(knee) || !visible(ankle)) continue
    const straight = (a,b) => (b.y-a.y)*h > .5*scale && Math.abs(a.x-b.x)*w < .28*scale
    if (straight(hip,knee) && straight(knee,ankle)) leg = Math.max(leg,(ankle.y-hip.y)*h/scale)
  }
  // An upright pose typically spans ~1.5 torso lengths from hip to ankle
  // and another ~1.6 for the torso, head and distance below the ankle.
  if (leg > 1.15 && leg < 1.95) update('height',(leg+1.6)/3.1,.9,1.1)
}

export class Outfit {
  next = -Infinity
  samples = {}
  votes = { longSleeves:0, longPants:0 }

  // Use a short history per track so a passing ball, another player's arm
  // or a brief view of the floor doesn't recolour the whole outfit.
  color(out,key,values) {
    const recent = this.samples[key] ??= []
    const colors = values.filter(Boolean)
    if (!colors.length) return
    // Collapse the torso patches before temporal filtering so a single
    // obstructed frame can't outvote several earlier observations.
    if (key === 'shirt') recent.push(median(colors))
    else recent.push(...colors)
    if (recent.length > 9) recent.splice(0,recent.length-9)
    out[key] = median(recent)
  }

  vote(out,key,vote) {
    const score = this.votes[key] = clamp(this.votes[key]+vote,-4,4)
    if (Math.abs(score)>=2) out[key] = score>0
  }

  update(ctx,k,scale,shirt,time) {
    if (time < this.next) return this.value
    this.next = time+180
    const {width:w,height:h} = ctx.canvas
    // Earlier replay frames can keep referencing their previous snapshot.
    const out = {...this.value}
    const tops = [shirt]
    // Sample above and below the central shirt patch used by player matching.
    // Offset to either side to limit the effect of a logo or crossing arm.
    if (scale >= 16 && [11,12,23,24].every(i=>visible(k[i]))) {
      for (const t of [.28,.72]) for (const f of [.2,.67]) {
        const across = (i,key) => (1-t)*k[i][key]+t*k[i+1][key]
        const at = key => (1-f)*across(11,key)+f*across(23,key)
        tops.push(patchColor(ctx,w*at('x'),h*at('y'),scale*.06))
      }
    }
    this.color(out,'shirt',tops)
    if (scale >= 16) {
      const sample = (a,b,t,r) => {
        if (!visible(a) || !visible(b)) return
        const dx=(b.x-a.x)*w, dy=(b.y-a.y)*h
        if (Math.hypot(dx,dy)<2*r*scale) return
        return patchColor(ctx,a.x*w+t*dx,a.y*h+t*dy,r*scale)
      }
      const pants=[], shoes=[]
      for (const i of [0,1]) {
        const thigh = sample(k[23+i],k[25+i],.35,.065)
        const shin = sample(k[25+i],k[27+i],.34,.045)
        const arm = sample(k[13+i],k[15+i],.48,.04)
        pants.push(thigh)
        shoes.push(footwear(ctx,k[27+i],k[31+i],scale))
        this.vote(out,'longPants',coverage(thigh,shin))
        this.vote(out,'longSleeves',coverage(out.shirt,arm))
      }
      this.color(out,'pants',pants)
      this.color(out,'shoes',shoes)
      proportions(out,k,w,h,scale)
    }
    return this.value = out
  }
}
