import { readSetting, writeSetting } from './settings.js'

const validId = id => /^[a-f0-9]{32}$/.test(id)
const randomId = () => Array.from(crypto.getRandomValues(new Uint8Array(16)),
  byte => byte.toString(16).padStart(2, '0')).join('')

function cameraId() {
  try {
    const saved = readSetting('camera')
    if (validId(saved)) return saved
  } catch { /* A verified cookie can restore the id without local storage. */ }
  return randomId()
}

function remember(id) {
  try { writeSetting('camera',id) } catch {}
}

async function request(id,signal,authorization) {
  // Same-origin POST supplies the Origin checked by Rust. No secrets in
  // the saved shortcut or the request URL.
  const controller = new AbortController()
  const abort = () => controller.abort()
  const timer = setTimeout(abort,4500)
  signal.addEventListener('abort',abort,{once:true})
  try {
    if (signal.aborted) abort()
    return await fetch('/api/device' + (id ? '?id=' + id : ''), {
      method:'POST', credentials:'same-origin', referrerPolicy:'same-origin',
      signal:controller.signal, headers:authorization ? {Authorization:authorization} : {}
    })
  } finally {
    signal.removeEventListener('abort',abort)
    clearTimeout(timer)
  }
}

// Only a deliberate tap can put a request on the laptop. Each request
// gets a fresh secret that stays in this tab for at most a minute.
async function askLaptop(id,signal) {
  const secret = randomId()
  const until = performance.now() + 58000
  const cancel = () => {
    fetch('/api/device?id=' + id, {
      method:'POST', credentials:'same-origin', referrerPolicy:'same-origin',keepalive:true,
      headers:{Authorization:'Cancel ' + secret}
    }).catch(() => {})
  }
  signal.addEventListener('abort',cancel,{once:true})
  try {
    while (!signal.aborted && performance.now() < until) {
      const reply = await request(id,signal,'Request ' + secret)
      if (reply.status !== 202) return reply
      await new Promise(resolve => setTimeout(resolve,1500))
    }
    if (!signal.aborted) cancel()
  } catch (error) {
    if (!signal.aborted) cancel()
    throw error
  } finally {
    signal.removeEventListener('abort',cancel)
  }
}

export async function phoneLink({invite,join = false,signal}) {
  let id = cameraId(), temporary
  try {
    if (join || invite) {
      const exchange = join ? await askLaptop(id,signal) : await request(id,signal,'Bearer ' + invite)
      if (!exchange || (join && exchange.status === 403)) return {
        state:'join',message:'The request expired or was dismissed. Tap Connect to laptop to try again.'
      }
      if (exchange.status === 429) return {
        state:'join',message:'The laptop is busy. Wait a minute before trying again.'
      }
      if (exchange.status === 204) {
        temporary = join ? exchange.headers.get('X-Jonglage-Session') : invite
        remember(id)
      } else if (exchange.status !== 401) throw Error()
    }

    // Even an expired QR fragment can be a valid bookmark. Check the
    // cookie independently, including after a successful exchange.
    let check = await request(id,signal)
    const approval = check.headers.get('X-Jonglage-Pairing') === 'request'
    if (check.status === 401 && approval && !temporary) {
      check = await request(null,signal)
      if (check.status === 204) {
        id = check.headers.get('X-Jonglage-Camera')
        if (!validId(id)) throw Error()
      }
    }
    if (check.status === 204) {
      remember(id)
      return {state:'ready',id}
    }
    if (check.status !== 401) throw Error()
    if (temporary) return {state:'ready',id,token:temporary}
    if (approval) return {state:'join',message:'Connect once, then tap Allow on the laptop. This browser will remember it.'}
    return {state:'scan',message:'Open Add phone on the laptop and scan its QR code in this browser.'}
  } catch {
    // A verified exchange is enough to start in this tab even if the
    // browser blocks cookies or the verification request was interrupted.
    if (temporary) return {state:'ready',id,token:temporary}
    return {state:'retry',message:'Keep Jonglage open on the laptop and check that both devices are on the same Wi-Fi.'}
  }
}
