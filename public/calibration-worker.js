import { calibrate } from './calibrate.js'

self.onmessage=({data:{id,a,b}})=>{
  self.postMessage({id,fit:calibrate(a,b)})
}
