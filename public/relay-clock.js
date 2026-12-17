// The phone reports timestamps on the Rust host's current wall clock.
// performance.timeOrigin was fixed when the page loaded. After sleep or a
// system time adjustment, that origin can put phone captures in the future.
// Map both sockets to the laptop's monotonic clock with one shared anchor.
export class RelayClock {
  constructor(wall=Date.now) {
    this.wall=wall
    this.samples=[]
    this.last=-Infinity
  }

  origin(now) {
    if (now-this.last<1000) return this.anchor
    this.last=now
    const sample=this.wall()-now
    if (this.anchor==null) this.anchor=sample
    this.samples.push(sample)
    if (this.samples.length>3) this.samples.shift()
    // Two consistent readings override a bad probe. Leave sub-millisecond
    // timer jitter out of ball velocities and the separate pose stream.
    if (this.samples.length===3) {
      const observed=this.samples.slice().sort((a,b)=>a-b)[1]
      if (Math.abs(observed-this.anchor)>2) this.anchor=observed
    }
    return this.anchor
  }
}
