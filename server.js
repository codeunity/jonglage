import { randomBytes } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import http from 'node:http';
import https from 'node:https';
import { networkInterfaces } from 'node:os';
import { extname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import forge from 'node-forge';
import qrcode from 'qrcode-generator';
import { WebSocket, WebSocketServer } from 'ws';

const publicDir = fileURLToPath(new URL('./public/', import.meta.url));
const port = Number(process.env.PORT || 4173);
const phonePort = Number(process.env.PHONE_PORT || port + 1);
const token = randomBytes(24).toString('base64url');
const types = {
  '.html': 'text/html; charset=utf-8',
  '.txt': 'text/plain; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.wasm': 'application/wasm',
  '.task': 'application/octet-stream',
  '.mp3': 'audio/mpeg',
  '.css': 'text/css; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.webp': 'image/webp',
  '.jpg': 'image/jpeg',
  '.ico': 'image/x-icon',
  '.woff2': 'font/woff2',
};
let pairing = { token, url: null, qr: null };

function chooseAddress() {
  const local = Object.entries(networkInterfaces()).flatMap(([name, addresses]) =>
    addresses.filter(a => a.family === 'IPv4' && !a.internal)
      .map(a => ({ name, address: a.address })));
  if (process.env.LAN_IP) {
    return local.find(a => a.address === process.env.LAN_IP)?.address;
  }
  const physical = local.filter(a =>
    !/vpn|virtual|vethernet|docker|tailscale|wsl|tunnel|vmware/i.test(a.name) &&
    /^(10\.|192\.168\.|172\.(1[6-9]|2\d|3[01])\.)/.test(a.address));
  return (physical.find(a => /wi-?fi|wlan|wireless/i.test(a.name)) ?? physical[0])?.address;
}

// Phone browsers require a secure origin to open the camera. The private key
// and pairing secret live only for this process.
function certificate(address) {
  const keys = forge.pki.rsa.generateKeyPair(2048);
  const cert = forge.pki.createCertificate();
  cert.publicKey = keys.publicKey;
  cert.serialNumber = '01' + randomBytes(15).toString('hex');
  cert.validity.notBefore = new Date(Date.now() - 300000);
  cert.validity.notAfter = new Date(Date.now() + 30 * 86400000);
  const names = [{ name: 'commonName', value: address }];
  cert.setSubject(names);
  cert.setIssuer(names);
  cert.setExtensions([
    { name: 'basicConstraints', cA: false },
    { name: 'subjectAltName', altNames: [{ type: 7, ip: address }] },
    { name: 'extKeyUsage', serverAuth: true },
  ]);
  cert.sign(keys.privateKey, forge.md.sha256.create());
  return {
    key: forge.pki.privateKeyToPem(keys.privateKey),
    cert: forge.pki.certificateToPem(cert),
  };
}

function serve(role, allowedHosts) {
  return async (req, res) => {
    res.setHeader('Cache-Control', 'no-store');
    res.setHeader('Referrer-Policy', 'no-referrer');
    res.setHeader('X-Content-Type-Options', 'nosniff');
    res.setHeader('X-Frame-Options', 'DENY');
    // Only the laptop scoreboard can ask for device discovery. Phones
    // and all other pages keep microphone access disabled.
    const scoreboard = role === 'laptop' && /^\/(?:index\.html)?(?:\?|$)/.test(req.url);
    res.setHeader('Permissions-Policy', scoreboard ?
      'camera=(self), microphone=(self), speaker-selection=(self)' :
      'camera=(self), microphone=(), speaker-selection=()');
    if (!allowedHosts.has(req.headers.host)) return res.writeHead(403).end();
    if (!['GET', 'HEAD'].includes(req.method)) return res.writeHead(405).end();
    const path = req.url.split('?')[0];
    if (path === '/api/pair' && role === 'laptop') {
      return res.writeHead(200, { 'Content-Type': 'application/json' }).end(JSON.stringify(pairing));
    }
    const home = role === 'laptop' ? '/index.html' : '/phone.html';
    const file = path === '/' ? home : path;
    const type = types[extname(file)];
    if (!type || !/^\/(?:[\w-]+\/)*[\w-][\w.-]*$/.test(file) ||
        (role === 'phone' && file.endsWith('.html') && file !== home)) {
      return res.writeHead(404).end();
    }
    try {
      const body = await readFile(join(publicDir, file));
      if (file.startsWith('/mediapipe/')) res.setHeader('Cache-Control', 'private, max-age=86400');
      res.writeHead(200, { 'Content-Type': type }).end(body);
    } catch {
      res.writeHead(404).end();
    }
  };
}

const phones = new Map();
const phoneNames = new Map();
let laptop;

function send(socket, message) {
  if (socket?.readyState === WebSocket.OPEN) socket.send(JSON.stringify(message));
}

function peer(phone, connected) {
  return { type: 'peer', id: phone.id, name: phone.name, connected };
}

function fraction(n) {
  return Number.isFinite(n) && n >= 0 && n <= 1;
}

// Relay only known fields. The sender's id always comes from its own connection.
function phoneMessage(message, id) {
  const { type, capturedAt, width, height, epoch } = message;
  if (type === 'sampled' && typeof message.ok === 'boolean') return { type, id, ok: message.ok };
  if (type === 'poseStatus') {
    const { state, detail } = message;
    if (!['loading', 'ready', 'error', 'stopped'].includes(state)) return null;
    return { type, id, state, detail: typeof detail === 'string' ? detail.slice(0, 180) : '' };
  }
  if (!Number.isFinite(capturedAt) || !Number.isSafeInteger(epoch) || epoch < 0 ||
      ![width, height].every(n => Number.isInteger(n) && n > 0 && n <= 16384)) return null;
  const frame = { type, id, capturedAt, width, height, epoch };
  if (type === 'frame') {
    if (message.result === null) return { ...frame, result: null };
    const { x, y, r, confidence, hit, hitTime } = message.result;
    if (typeof hit !== 'boolean' || ![x, y, r, confidence].every(fraction)) return null;
    return { ...frame, result: { x, y, r, confidence, hit, hitTime: Number.isFinite(hitTime) ? hitTime : null } };
  }
  if (type !== 'pose' || !Array.isArray(message.players) || message.players.length > 6) return null;
  const players = [];
  for (const { id, landmarks, shirt } of message.players) {
    if (!Number.isSafeInteger(id) || !Array.isArray(landmarks) || landmarks.length !== 33) return null;
    if (!landmarks.every(p => [p.x, p.y, p.visibility].every(fraction))) return null;
    const color = Array.isArray(shirt) && shirt.length === 3 &&
      shirt.every(n => Number.isFinite(n) && n >= 0 && n <= 255) ? shirt : null;
    players.push({ id, shirt: color, landmarks: landmarks.map(({ x, y, visibility }) => ({ x, y, visibility })) });
  }
  return { ...frame, players };
}

function fromPhone(phone, message) {
  if (message.type === 'clock' && Number.isFinite(message.sentAt)) {
    send(phone.ws, { type: 'clock', sentAt: message.sentAt, receivedAt: Date.now() });
    return;
  }
  const packet = phoneMessage(message, phone.id);
  if (!packet) return phone.ws.close(4400, 'Invalid camera data');
  if (packet.type === 'poseStatus') phone.poseStatus = packet;
  if (packet.capturedAt != null) {
    // Drop old observations after a network stall. Pose inference can finish
    // after a newer ball frame, so each stream has its own timestamp.
    const age = Date.now() - packet.capturedAt;
    if (age > 1500 || age < -500 || packet.epoch < phone.epoch) return;
    if (packet.epoch > phone.epoch) {
      phone.epoch = packet.epoch;
      phone.latest = { frame: -Infinity, pose: -Infinity };
    }
    if (packet.capturedAt <= phone.latest[packet.type] || laptop?.bufferedAmount > 64000) return;
    phone.latest[packet.type] = packet.capturedAt;
  }
  send(laptop, packet);
}

function fromLaptop(message) {
  if (message.type === 'recording' && typeof message.active === 'boolean') {
    laptop.recording = message.active;
    for (const phone of phones.values()) send(phone.ws, { type: 'recording', active: message.active });
  } else if (message.type === 'reset') {
    for (const phone of phones.values()) {
      if (message.id == null || phone.id === message.id) send(phone.ws, { type: 'reset' });
    }
  } else if (message.type === 'sample' && fraction(message.x) && fraction(message.y)) {
    send(phones.get(message.id)?.ws, { type: 'sample', x: message.x, y: message.y });
  } else {
    laptop.close(4400, 'Invalid command');
  }
}

// A separate image channel per camera keeps JPEGs out of the scoring queue.
// No image is recorded or replayed, and phones can never view other phones.
function attachPreview(ws, role, id) {
  const phone = phones.get(id);
  if (!phone || laptop?.readyState !== WebSocket.OPEN || phone.ws.readyState !== WebSocket.OPEN) {
    return ws.close(4404, 'Camera unavailable');
  }
  const side = role === 'phone' ? 'camera' : 'viewer';
  phone[side]?.close(4409, 'Connected elsewhere');
  phone[side] = ws;
  ws.on('close', () => {
    if (phone[side] === ws) phone[side] = null;
  });
  ws.on('message', (data, binary) => {
    if (role !== 'phone' || !binary || data[0] !== 0xff || data[1] !== 0xd8) {
      return ws.close(4400, 'Expected JPEG');
    }
    const viewer = phone.viewer;
    if (phone.camera === ws && viewer?.readyState === WebSocket.OPEN && !viewer.bufferedAmount) {
      viewer.send(data);
    }
  });
}

function closePreviews(phone) {
  phone.camera?.close();
  phone.viewer?.close();
  phone.camera = phone.viewer = null;
}

function removePhone(phone) {
  phones.delete(phone.id);
  closePreviews(phone);
  send(laptop, peer(phone, false));
}

function attachPhone(ws, id) {
  if (!/^[a-f0-9]{32}$/.test(id)) return ws.close(4401, 'Invalid camera id');
  const previous = phones.get(id);
  if (previous) {
    previous.ws.close(4409, 'Connected elsewhere');
    removePhone(previous);
  }
  if (!phoneNames.has(id)) phoneNames.set(id, 'Phone ' + (phoneNames.size + 1));
  const phone = { id, name: phoneNames.get(id), ws, epoch: -1 };
  phones.set(id, phone);
  send(ws, peer(phone, laptop?.readyState === WebSocket.OPEN));
  if (laptop?.recording) send(ws, { type: 'recording', active: true });
  send(laptop, peer(phone, true));
  ws.on('close', () => {
    if (phones.get(id) === phone) removePhone(phone);
  });
  listen(ws, message => {
    if (phones.get(id) === phone) fromPhone(phone, message);
  });
}

function attachLaptop(ws) {
  laptop?.close(4409, 'Connected elsewhere');
  laptop = ws;
  for (const phone of phones.values()) {
    closePreviews(phone);
    send(ws, peer(phone, true));
    if (phone.poseStatus) send(ws, phone.poseStatus);
    send(phone.ws, peer(phone, true));
  }
  ws.on('close', () => {
    if (laptop !== ws) return;
    laptop = null;
    for (const phone of phones.values()) {
      closePreviews(phone);
      send(phone.ws, peer(phone, false));
    }
  });
  listen(ws, message => {
    if (laptop === ws) fromLaptop(message);
  });
}

function listen(ws, handle) {
  ws.on('message', (data, binary) => {
    if (binary || data.length > 32768) return ws.close(4400, 'Invalid payload');
    try {
      handle(JSON.parse(data));
    } catch {
      ws.close(4400, 'Invalid message');
    }
  });
}

function attachRelay(server, role, allowedHosts) {
  const relay = new WebSocketServer({ server, path: '/ws', maxPayload: 192 * 1024 });
  relay.on('connection', (ws, req) => {
    ws.on('error', () => ws.terminate());
    const expectedOrigin = (role === 'phone' ? 'https://' : 'http://') + req.headers.host;
    const params = new URLSearchParams(req.url.split('?')[1]);
    if (!allowedHosts.has(req.headers.host) || req.headers.origin !== expectedOrigin ||
        params.get('token') !== token) {
      return ws.close(4401, 'Invalid pairing');
    }
    ws.alive = true;
    ws.on('pong', () => { ws.alive = true; });
    const id = params.get('id');
    if (params.get('preview') === '1') return attachPreview(ws, role, id);
    if (role === 'phone') attachPhone(ws, id);
    else attachLaptop(ws);
  });
  const heartbeat = setInterval(() => {
    for (const ws of relay.clients) {
      if (ws.readyState !== WebSocket.OPEN) continue;
      if (!ws.alive) ws.terminate();
      else {
        ws.alive = false;
        ws.ping();
      }
    }
  }, 10000).unref();
  server.once('close', () => clearInterval(heartbeat));
}

function startLaptop() {
  const hosts = new Set(['localhost:' + port, '127.0.0.1:' + port]);
  const server = http.createServer(serve('laptop', hosts));
  attachRelay(server, 'laptop', hosts);
  server.on('error', error => {
    console.error('Cannot open laptop server:', error.message);
    process.exit(1);
  });
  server.listen(port, '127.0.0.1', () => {
    console.log('Laptop: http://localhost:' + port);
    if (!pairing.url) console.log('Phone unavailable. Join the same LAN and restart, or set LAN_IP.');
    else console.log('Phone: connect to the same network and scan the on-screen QR. The certificate is self-signed for ' + address + '.');
  });
}

const address = chooseAddress();
if (address) {
  const host = address + ':' + phonePort;
  const hosts = new Set([host]);
  const phone = https.createServer(certificate(address), serve('phone', hosts));
  attachRelay(phone, 'phone', hosts);
  phone.once('error', error => {
    console.warn('Cannot start phone connection:', error.message);
    startLaptop();
  });
  phone.listen(phonePort, address, () => {
    const url = 'https://' + host + '/phone.html#' + token;
    const qr = qrcode(0, 'M');
    qr.addData(url);
    qr.make();
    pairing = { token, url, qr: qr.createDataURL(8) };
    startLaptop();
  });
} else {
  startLaptop();
}
