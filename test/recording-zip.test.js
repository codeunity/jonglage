import test from 'node:test'
import assert from 'node:assert/strict'
import { crc32 } from 'node:zlib'
import { recordingZip } from '../public/recording-zip.js'

// Follow the directory like a ZIP reader, checking both copies of the
// metadata and comparing each payload against Node's independent CRC.
async function extract(zip) {
  assert.equal(zip.type,'application/zip')
  const bytes=Buffer.from(await zip.arrayBuffer())
  const end=bytes.length-22
  assert.equal(bytes.readUInt32LE(end),0x06054b50)
  assert.equal(bytes.readUInt16LE(end+8),2)
  assert.equal(bytes.readUInt16LE(end+10),2)
  let cursor=bytes.readUInt32LE(end+16)
  assert.equal(cursor+bytes.readUInt32LE(end+12),end)
  const entries=[]
  for (let i=0;i<2;i++) {
    assert.equal(bytes.readUInt32LE(cursor),0x02014b50)
    const offset=bytes.readUInt32LE(cursor+42)
    assert.equal(bytes.readUInt32LE(offset),0x04034b50)
    assert.equal(bytes.readUInt16LE(offset+6),0x0800)
    assert.equal(bytes.readUInt16LE(offset+8),0)
    const length=bytes.readUInt16LE(cursor+28)
    const name=bytes.toString('utf8',cursor+46,cursor+46+length)
    assert.equal(bytes.toString('utf8',offset+30,offset+30+length),name)
    const size=bytes.readUInt32LE(cursor+24)
    assert.equal(bytes.readUInt32LE(cursor+20),size)
    const start=offset+30+length
    const content=bytes.subarray(start,start+size)
    assert.equal(crc32(content),bytes.readUInt32LE(cursor+16))
    assert.deepEqual(bytes.subarray(offset+4,offset+30),bytes.subarray(cursor+6,cursor+32))
    entries.push([name,content])
    cursor+=46+length
  }
  assert.equal(cursor,end)
  return entries
}

test('one archive preserves binary video, UTF-8 tracking rows and the exact recording stamp',async()=>{
  const stamp='2000-01-02T03-04-05'
  const video=Buffer.from([0x1a,0x45,0xdf,0xa3,0,255,1,80,75,3,4])
  const log=Buffer.from('{"name":"Küche"}\n{"type":"stop"}\n')
  const zip=await recordingZip(stamp,new Blob([video],{type:'video/webm;codecs=vp8'}),new Blob([log]))
  assert.deepEqual(await extract(zip),[
    ['jonglage-'+stamp+'.webm',video],
    ['jonglage-'+stamp+'.tracking.jsonl',log]
  ])
})

test('MP4 CRC spans bounded reads and an empty log is valid',async()=>{
  const reads=[]
  class EncoderBlob extends Blob {
    arrayBuffer() { assert.fail('Read the entire video') }
    slice(start,end) {
      reads.push([start,end])
      assert.ok(end-start<=1024*1024)
      return super.slice(start,end)
    }
  }
  const video=Buffer.alloc(2*1024*1024+29,0x86)
  const zip=await recordingZip('Rückblick',new EncoderBlob([video],{type:'video/mp4;codecs=avc1.42E01F'}),new Blob())
  assert.ok(reads.length>=3)
  assert.deepEqual(await extract(zip),[
    ['jonglage-Rückblick.mp4',video],
    ['jonglage-Rückblick.tracking.jsonl',Buffer.alloc(0)]
  ])
})

test('ZIP32 limits account for UTF-8 names, both payloads and headers before reading',async()=>{
  const large={size:0x7ffffff0,slice:()=>assert.fail('Attempted to read a ZIP64 archive')}
  await assert.rejects(recordingZip('test',large,large),/ZIP32/)
  await assert.rejects(recordingZip('ü'.repeat(32768),new Blob(),new Blob()),/name exceeds/)
  await assert.rejects(recordingZip('../../escape',new Blob(),new Blob()),/Invalid recording stamp/)
})
