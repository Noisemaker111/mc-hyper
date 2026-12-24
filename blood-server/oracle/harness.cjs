// What the block oracles share: a server (stock Mojang jar or MC Hyper binary), RCON and protocol
// bots that build in their own patch of sky. Needs `bun install` in ../../blood-refract/e2e.
const { spawn } = require('node:child_process')
const { writeFileSync } = require('node:fs')
const { join, resolve } = require('node:path')
const { createRequire } = require('node:module')
const net = require('node:net')
const need = createRequire(join(__dirname, '../../blood-refract/e2e/package.json'))
const { createClient } = need('minecraft-protocol')
const data = need('minecraft-data')('1.21.1')
need('./correct-protocol.cjs')('1.21.1')

const Y = 200
const PASSWORD = 'oracle'

function rcon (port) {
  const socket = net.connect(port, '127.0.0.1').setNoDelay(true)
  let buf = Buffer.alloc(0)
  let seq = 0
  const pending = new Map()
  socket.on('data', bytes => {
    buf = Buffer.concat([buf, bytes])
    while (buf.length >= 4 && buf.length >= 4 + buf.readInt32LE()) {
      const size = 4 + buf.readInt32LE()
      const id = buf.readInt32LE(4)
      pending.get(id)?.[0](buf.toString('utf8', 12, size - 2))
      pending.delete(id)
      buf = buf.subarray(size)
    }
  })
  socket.on('close', () => { for (const [, [, reject]] of pending) reject(new Error('server closed RCON')); pending.clear() })
  socket.on('error', () => {})
  const send = (type, text) => new Promise((resolve, reject) => {
    if (socket.destroyed) return reject(new Error('server closed RCON'))
    const b = Buffer.from(text)
    const p = Buffer.alloc(b.length + 14)
    p.writeInt32LE(b.length + 10)
    p.writeInt32LE(++seq, 4)
    p.writeInt32LE(type, 8)
    b.copy(p, 12)
    pending.set(seq, [resolve, reject])
    socket.write(p)
  })
  // Stock reads one packet per read and hangs up on two at once, so commands go one at a time.
  let last = Promise.resolve()
  const run = text => {
    const next = last.then(() => send(2, text))
    last = next.catch(() => {})
    return next
  }
  return { socket, login: () => send(3, PASSWORD), run: async text => { const r = await run(text); if (process.env.TRACE) console.log("rcon", text, "->", r.slice(0, 100)); return r } }
}

const freePort = () => new Promise(resolve => {
  const s = net.createServer().listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => resolve(port)) })
})

// A jar is stock Mojang; anything else is MC Hyper.
async function start (artifact, dir, extra = []) {
  if (artifact.endsWith('.jar')) {
    const port = await freePort()
    const rport = await freePort()
    writeFileSync(join(dir, 'eula.txt'), 'eula=true\n')
    writeFileSync(join(dir, 'server.properties'), [
      `server-port=${port}`, 'server-ip=127.0.0.1', 'online-mode=false', 'enable-rcon=true', `rcon.port=${rport}`,
      `rcon.password=${PASSWORD}`, 'level-type=minecraft\\:flat', 'generate-structures=false', 'gamemode=creative',
      'difficulty=peaceful', 'spawn-protection=0', 'view-distance=3', 'simulation-distance=3', 'max-players=40',
      'allow-flight=true', 'sync-chunk-writes=false', 'broadcast-rcon-to-ops=false'].join('\n') + '\n')
    const proc = spawn('java', ['-Xmx2G', '-jar', resolve(artifact), 'nogui'], { cwd: dir, stdio: ['ignore', 'pipe', 'inherit'] })
    await ready(proc, /RCON running on/)
    return { proc, port, rport, stock: true }
  }
  const proc = spawn(resolve(artifact), ['--host', '127.0.0.1', '--port', '0', '--rcon-port', '0', '--rcon-password', PASSWORD,
    '--radius', '6', '--mobs', '0', '--max-players', '40', ...extra], { cwd: dir, stdio: ['ignore', 'pipe', 'inherit'] })
  const m = await ready(proc, /READY .*?\bport=(\d+) rcon_port=(\d+)/)
  return { proc, port: Number(m[1]), rport: Number(m[2]) }
}

function ready (proc, pattern) {
  return new Promise((resolve, reject) => {
    let text = ''
    proc.once('error', reject)
    proc.once('exit', code => text === null || reject(new Error(`server exited (${code}): ${text.slice(-2000)}`)))
    proc.stdout.on('data', chunk => {
      if (text === null) return
      text += chunk
      const m = pattern.exec(text)
      if (m) { text = null; resolve(m) }
    })
  })
}

async function bot (index, port, admin, stock, tap) {
  const name = `oracle${index}`
  const client = createClient({ host: '127.0.0.1', port, version: '1.21.1', username: name, auth: 'offline' })
  tap?.(client)
  const world = new Map()
  const waiting = []
  const chunks = new Set()
  let ack = 0
  let dead
  const wake = () => { for (let i = waiting.length - 1; i >= 0; i--) if (waiting[i].test()) waiting.splice(i, 1)[0].done() }
  const wait = test => new Promise((resolve, reject) => {
    if (dead) return reject(dead)
    if (test()) return resolve()
    const timer = setTimeout(() => reject(new Error(`${name}: no answer in 20 s for ${test}; ack ${ack}, replies ${replies}`)), 20000)
    waiting.push({ test, done: () => { clearTimeout(timer); resolve() } })
  })
  let replies = 0
  client.on('error', e => { if (e.name !== 'PartialReadError') dead = e })
  client.on('end', why => { dead = new Error(`${name} disconnected: ${why}`) })
  client.on('kick_disconnect', p => { dead = new Error(`${name} kicked: ${JSON.stringify(p)}`) })
  client.on('position', p => { client.write('teleport_confirm', { teleportId: p.teleportId }); ack = Math.max(ack, 0); replies++; wake() })
  client.on('map_chunk', p => { chunks.add(`${p.x},${p.z}`); wake() })
  client.on('chunk_batch_finished', () => client.write('chunk_batch_received', { chunksPerTick: 50 }))
  client.on('block_change', p => { world.set(`${p.location.x},${p.location.y},${p.location.z}`, p.type); wake() })
  client.on('multi_block_change', p => {
    const c = p.chunkCoordinates
    for (const r of p.records) {
      const x = c.x * 16 + ((r >> 8) & 15)
      const z = c.z * 16 + ((r >> 4) & 15)
      const y = c.y * 16 + (r & 15)
      world.set(`${x},${y},${z}`, Math.floor(r / 4096))
    }
    wake()
  })
  client.on('acknowledge_player_digging', p => { ack = p.sequenceId; wake() })
  client.on('system_chat', () => { replies++; wake() })
  await new Promise((resolve, reject) => { client.once('position', resolve); client.once('end', reject); client.once('error', reject) })
  // Far enough apart that bots never touch each other's cells.
  const home = [8 + (index % 4) * 24, Y, 8 + Math.floor(index / 4) * 24]
  await admin.run(`gamemode creative ${name}`)
  await admin.run(`op ${name}`)
  let sequence = 0
  return {
    name,
    home,
    client,
    world,
    async look (yaw, pitch) {
      client.write('position_look', { x: home[0] + 0.5, y: home[1], z: home[2] + 0.5, yaw, pitch, flags: { onGround: false, hasHorizontalCollision: false }, onGround: false })
    },
    // A command round trip: everything sent before it has been handled when the reply arrives.
    command: command => client.write('chat_command', { command }),
    async sync () {
      const seen = replies
      client.write('chat_command', { command: 'seed' })
      await wait(() => replies > seen)
    },
    async tp () {
      const seen = replies
      await admin.run(`tp ${name} ${home[0] + 0.5} ${home[1]} ${home[2] + 0.5}`)
      await wait(() => replies > seen)
      // Stock moves a player's chunk view when the client reports where it is.
      await this.look(0, 0)
      // Stock never announces a change in a chunk it has not sent yet.
      if (stock) await wait(() => [-4, 8].every(dx => [-4, 8].every(dz => chunks.has(`${(home[0] + dx) >> 4},${(home[2] + dz) >> 4}`))))
      client.write('abilities', { flags: 2 })
    },
    hold (id) {
      client.write('set_creative_slot', { slot: 36, item: { itemCount: 1, itemId: id, addedComponentCount: 0, removedComponentCount: 0, components: [], removeComponents: [] } })
      client.write('held_item_slot', { slotId: 0 })
    },
    async click (location, face, half) {
      const n = ++sequence
      client.write('block_place', { hand: 0, location, direction: face, cursorX: 0.5, cursorY: face === 1 ? 1 : face === 0 ? 0 : half ? 0.75 : 0.25, cursorZ: 0.5, insideBlock: false, sequence: n })
      return n
    },
    async dig (location) {
      const n = ++sequence
      client.write('block_dig', { status: 0, location, face: 1, sequence: n })
      return n
    },
    until: wait,
    acked: n => wait(() => ack >= n)
  }
}

// Quiet, deterministic stock settings.
async function calm (admin) {
  for (const rule of ['doDaylightCycle false', 'doWeatherCycle false', 'randomTickSpeed 0', 'doMobSpawning false', 'doTileDrops false', 'sendCommandFeedback true', 'logAdminCommands false', 'announceAdvancements false']) await admin.run(`gamerule ${rule}`)
  await admin.run('tick rate 100')
}

async function stop (server, admin, bots) {
  for (const b of bots) b.client.end()
  admin?.socket.destroy()
  if (server) {
    const gone = new Promise(resolve => server.proc.once('exit', resolve))
    // Stock's shutdown hook can hang on a world nobody will reopen.
    server.proc.kill(server.stock ? 'SIGKILL' : 'SIGTERM')
    await gone
  }
}

module.exports = { data, rcon, start, bot, calm, stop, Y }
