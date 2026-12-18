// Two stored ZIP entries. Preserve the encoder's bytes and the original JSON
// Lines, and keep the large payloads as Blob parts throughout export.
const localSize=30, centralSize=46, endSize=22
const crcTable=Uint32Array.from({length:256},(_,value)=>{
  for (let bit=0;bit<8;bit++) value=(value>>>1)^((value&1) ? 0xedb88320 : 0)
  return value
})

async function checksum(blob) {
  // Blob.stream() can deliver arbitrarily large chunks. Bound each read
  // even when a browser supplies the whole video in a single encoder event.
  const chunk=1024*1024
  let crc=0xffffffff
  for (let start=0;start<blob.size;start+=chunk) {
    const bytes=new Uint8Array(await blob.slice(start,start+chunk).arrayBuffer())
    for (let i=0;i<bytes.length;i++) crc=(crc>>>8)^crcTable[(crc^bytes[i])&255]
  }
  return (crc^0xffffffff)>>>0
}

export async function recordingZip(stamp,video,log) {
  if (!stamp || typeof stamp!=='string' || /[\\/\x00-\x1f]/.test(stamp)) throw new TypeError('Invalid recording stamp')
  const encoder=new TextEncoder()
  const prefix='jonglage-'+stamp
  const ext=/\/mp4(?:\s*;|$)/i.test(video.type) ? '.mp4' : '.webm'
  const entries=[
    {name:encoder.encode(prefix+ext),blob:video},
    {name:encoder.encode(prefix+'.tracking.jsonl'),blob:log}
  ]

  // Check all ZIP32 limits before reading hundreds of MB of recording.
  let directoryOffset=0, directorySize=0
  for (const entry of entries) {
    if (entry.name.length>0xffff) throw new RangeError('Recording name exceeds ZIP limit')
    entry.offset=directoryOffset
    directoryOffset+=localSize+entry.name.length+entry.blob.size
    directorySize+=centralSize+entry.name.length
  }
  if (directoryOffset+directorySize+endSize>=0xffffffff) throw new RangeError('Recording exceeds ZIP32 size limit')

  const body=[], directory=[]
  const now=new Date()
  const time=(now.getHours()<<11)|(now.getMinutes()<<5)|(now.getSeconds()>>1)
  const date=((now.getFullYear()-1980)<<9)|((now.getMonth()+1)<<5)|now.getDate()
  for (const {blob,name,offset} of entries) {
    const local=new Uint8Array(localSize+name.length)
    const header=new DataView(local.buffer)
    header.setUint32(0,0x04034b50,true)
    header.setUint16(4,20,true) // ZIP 2.0
    header.setUint16(6,0x0800,true) // UTF-8 filenames, compression method 0
    header.setUint16(10,time,true)
    header.setUint16(12,date,true)
    header.setUint32(14,await checksum(blob),true)
    header.setUint32(18,blob.size,true)
    header.setUint32(22,blob.size,true)
    header.setUint16(26,name.length,true)
    local.set(name,localSize)
    body.push(local,blob)

    const central=new Uint8Array(centralSize+name.length)
    const record=new DataView(central.buffer)
    record.setUint32(0,0x02014b50,true)
    record.setUint16(4,20,true)
    // Both headers share every field from version needed to extra length.
    central.set(local.subarray(4,localSize),6)
    record.setUint32(42,offset,true)
    central.set(name,centralSize)
    directory.push(central)
  }
  const end=new DataView(new ArrayBuffer(endSize))
  end.setUint32(0,0x06054b50,true)
  end.setUint16(8,entries.length,true)
  end.setUint16(10,entries.length,true)
  end.setUint32(12,directorySize,true)
  end.setUint32(16,directoryOffset,true)
  return new Blob([...body,...directory,end],{type:'application/zip'})
}
