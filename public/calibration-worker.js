import { calibrationReport } from './calibrate.js'

self.onmessage=({data:{id,a,b}})=>{
  self.postMessage({id,...calibrationReport(a,b)})
}
