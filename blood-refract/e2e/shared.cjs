// What the headless checks share: the releases they run, MC Hyper's RCON port and a release's sound files.
const { readFileSync } = require('node:fs')
const net = require('node:net')
const { homedir } = require('node:os')
const { join } = require('node:path')

const cache = process.env.REFRACT_CACHE ?? join(homedir(), '.cache/mchyper-refract')
const bare = name => name.replace(/^minecraft:/, '')
// Every connectable release, or those named in REFRACT_VERSIONS.
const versions = process.env.REFRACT_VERSIONS?.split(',') ?? ['1.8.9', '1.9', '1.9.2', '1.9.4', '1.10.2', '1.11', '1.11.2', '1.12', '1.12.1', '1.12.2', '1.13', '1.13.1', '1.13.2', '1.14', '1.14.1', '1.14.3', '1.14.4', '1.15', '1.15.1', '1.15.2', '1.16', '1.16.1', '1.16.2', '1.16.3', '1.16.5', '1.17', '1.17.1', '1.18.1', '1.18.2', '1.19', '1.19.2', '1.19.3', '1.19.4', '1.20.1', '1.20.2', '1.20.4', '1.20.6', '1.21.1', '1.21.3', '1.21.4', '1.21.5', '1.21.6', '1.21.8', '1.21.9', '1.21.11', '26.1', '26.2', '26.3', '26.4', '26.4.1']

function rcon (port, host, password, deadline) {
  const socket = net.connect(port, host).setNoDelay(true)
  let buf = Buffer.alloc(0)
  const pending = new Map()
  let seq = 0
  socket.on('data', bytes => {
    buf = Buffer.concat([buf, bytes])
    while (buf.length >= 4 && buf.length >= 4 + buf.readInt32LE()) {
      const size = 4 + buf.readInt32LE()
      const id = buf.readInt32LE(4)
      pending.get(id)?.resolve(buf.toString('utf8', 12, size - 2))
      pending.delete(id)
      buf = buf.subarray(size)
    }
  })
  socket.on('error', error => { for (const p of pending.values()) p.reject(error) })
  deadline?.addEventListener('abort', () => { for (const p of pending.values()) p.reject(new Error('RCON timed out')) })
  const send = (type, text) => new Promise((resolve, reject) => {
    const b = Buffer.from(text)
    const p = Buffer.alloc(b.length + 14)
    p.writeInt32LE(b.length + 10)
    p.writeInt32LE(++seq, 4)
    p.writeInt32LE(type, 8)
    b.copy(p, 12)
    pending.set(seq, { resolve, reject })
    socket.write(p)
  })
  return { socket, login: () => send(3, password), run: text => send(2, text) }
}

function soundFiles (version) {
  const events = JSON.parse(readFileSync(join(cache, version, 'sounds.json'), 'utf8'))
  const done = new Map()
  function files (name, seen = new Set()) {
    if (done.has(name)) return done.get(name)
    const out = new Set()
    if (!seen.has(name)) {
      seen.add(name)
      for (const s of events[name]?.sounds ?? []) {
        if (typeof s === 'string') out.add(bare(s))
        else if (s.type === 'event') for (const f of files(bare(s.name), seen)) out.add(f)
        else out.add(bare(s.name))
      }
      done.set(name, out)
    }
    return out
  }
  return files
}

module.exports = { versions, rcon, soundFiles }
