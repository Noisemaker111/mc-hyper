// MC Hyper's RCON port, for the commands a headless check gives the server.
const net = require('node:net')

module.exports = function rcon (port, host, password, deadline) {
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
