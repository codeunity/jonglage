// Optional Windows check. Requires PowerShell 7 and installed English or
// German speech voices. No microphone, network or audio files are involved.
import { execFileSync } from 'node:child_process'
import { readFile } from 'node:fs/promises'
import { createResetDetector, ResetStream } from '../public/reset-word.js'

const script = `
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Speech
$gen=[System.Speech.Synthesis.SpeechSynthesizer]::new()
$fmt=[System.Speech.AudioFormat.SpeechAudioFormatInfo]::new(16000,'Sixteen','Mono')
$voices=$gen.GetInstalledVoices() | Where-Object {
  $_.Enabled -and $_.VoiceInfo.Culture.TwoLetterISOLanguageName -in @('de','en')
} | ForEach-Object {$_.VoiceInfo.Name}
foreach ($voice in $voices) {
  if ($voice -like '* Desktop' -and ($voice -replace ' Desktop','') -in $voices) { continue }
  $gen.SelectVoice($voice)
  foreach ($rate in @(-1,0,2)) {
    $gen.Rate=$rate
    foreach ($word in @('reset','Reset!','set','ressort','resetten','rest','Hallo','sieben','ready','result',
      'Risiko','Rezept','ersetzen','weiter','stop','rule set','fünf','three set','einundzwanzig',
      'Was ist das','Tisch','the ball is up','bereit','richtig','sit','Hand','jetzt','du bist',
      'was machst du','noch einer','Ole','zurücksetzen')) {
      if ($rate -ne 0 -and $word -ne 'reset') { continue }
      $audio=[System.IO.MemoryStream]::new()
      $gen.SetOutputToAudioStream($audio,$fmt)
      $gen.Speak($word)
      $gen.SetOutputToNull()
      [Console]::WriteLine("$voice|$rate|$word|"+[Convert]::ToBase64String($audio.ToArray()))
      $audio.Dispose()
    }
  }
}
$gen.Dispose()
`
const lines=execFileSync('pwsh.exe',['-NoProfile','-NonInteractive','-Command',script],
  {encoding:'utf8',windowsHide:true,maxBuffer:64*1024*1024}).trim()
if (!lines) throw new Error('No matching speech voices installed')
const file=new URL('../public/voice/reset.task',import.meta.url)
const detector=await createResetDetector(await readFile(file))
const scores={clean:{},noise:{},negative:{}}
const voices=new Set()
let seconds=0
const start=performance.now()
for (const line of lines.split(/\r?\n/)) {
  const [voice,speed,word,base64]=line.split('|')
  voices.add(voice)
  const bytes=Buffer.from(base64,'base64')
  const pcm=new Int16Array(bytes.buffer,bytes.byteOffset,bytes.length/2)
  const positive=/^reset!?$/i.test(word)
  for (const kind of positive ? ['clean','noise'] : ['negative']) {
    const samples=new Float32Array(4000+pcm.length+16000)
    samples.set(Float32Array.from(pcm,x=>x/32768),4000)
    if (kind==='noise') {
      // Reproducible additive white noise with peak amplitude -36 dBFS.
      let seed=111
      for (let i=0;i<samples.length;i++) {
        seed=seed*16807%2147483647
        samples[i]=Math.max(-1,Math.min(1,samples[i]+10**(-36/20)*(seed/1073741824-1)))
      }
    }
    seconds+=samples.length/16000
    detector.reset()
    const stream=new ResetStream(detector)
    let hits=0
    for (let i=0;i<samples.length;i+=800) {
      const block=samples.subarray(i,i+800)
      if (stream.feed({samples:block,rate:16000,end:(i+block.length)/16000})) hits++
    }
    const group=scores[kind]
    group.trials=(group.trials??0)+1
    group.resets=(group.resets??0)+hits
    if (hits!==Number(positive)) console.log(kind,voice,speed,word,'resets',hits)
  }
}
detector.dispose()
console.log([...voices].join(', '))
console.table(scores)
console.log('Seconds of test audio',Math.round(seconds),'elapsed seconds',((performance.now()-start)/1000).toFixed(2))
