// Signs older releases in through Refract with node-minecraft-protocol (a client that is not ours), against a
// made-up session service in this process. No account, no Mojang service and no live server is touched.
// Usage: NODE_PATH=<folder holding minecraft-protocol 1.68.0> node old_versions.cjs <mchyper-blood> <empty work dir>
const assert = require('node:assert/strict')
const { spawn } = require('node:child_process')
const { writeFileSync } = require('node:fs')
const { createServer } = require('node:http')
const { join } = require('node:path')
const { createClient } = require('minecraft-protocol')

const [binary, dir] = process.argv.slice(2)
const versions = ['1.8.9', '1.12.2', '1.16.5', '1.19.2', '1.20.4', '1.21.1', '1.21.4']
const id = '11111111222233334444555555555555'
const joined = new Map()

const service = createServer((request, response) => {
  const url = new URL(request.url, 'http://service')
  if (url.pathname === '/session/minecraft/join') {
    let body = ''
    request.on('data', part => (body += part))
    request.on('end', () => { joined.set('last', JSON.parse(body).serverId); response.writeHead(204).end() })
    return
  }
  // hasJoined answers only for the hash the client itself sent to join.
  if (url.searchParams.get('serverId') !== joined.get('last')) return response.writeHead(204).end()
  response.end(JSON.stringify({ id, name: url.searchParams.get('username'), properties: [] }))
})

async function main() {
  await new Promise(done => service.listen(0, '127.0.0.1', done))
  const session = `http://127.0.0.1:${service.address().port}`
  writeFileSync(join(dir, 'server.properties'), 'online-mode=true\nview-distance=2\nlevel-type=minecraft:flat\n')
  writeFileSync(join(dir, 'eula.txt'), 'eula=true\n')
  const server = spawn(binary, ['--pack', dir, '--port', '0', '--session-host', session], { stdio: ['ignore', 'pipe', 'inherit'] })
  let failed = 0
  try {
    const port = await new Promise((done, fail) => {
      let out = ''
      server.stdout.on('data', part => {
        out += part
        const ready = /^READY .* port=(\d+) /m.exec(out)
        if (ready) done(Number(ready[1]))
      })
      server.on('exit', code => fail(new Error(`the server stopped with ${code}`)))
    })
    for (const version of versions) {
      joined.clear()
      const client = createClient({
        host: '127.0.0.1', port, username: 'Alex', version, sessionServer: session, disableChatSigning: true,
        haveCredentials: true, accessToken: 'made-up',
        auth: (self, options) => {
          self.session = { accessToken: 'made-up', selectedProfile: { id, name: 'Alex' } }
          self.username = 'Alex'
          options.haveCredentials = true
          options.accessToken = 'made-up'
          options.connect(self)
        },
      })
      try {
        const seen = await new Promise((done, fail) => {
          const late = setTimeout(() => fail(new Error('nothing in 30 s')), 30000)
          const end = (settle, value) => { clearTimeout(late); settle(value) }
          client.on('login', () => end(done, client.uuid))
          client.on('kick_disconnect', packet => end(fail, new Error(JSON.stringify(packet))))
          client.on('disconnect', packet => end(fail, new Error(packet.reason)))
          client.on('error', error => end(fail, error))
          client.on('end', why => end(fail, new Error(why)))
        })
        assert.equal(seen.replaceAll('-', ''), id)
        console.log(`ok    ${version} signs in and reaches the world as the session service's profile`)
      } catch (error) {
        failed++
        console.log(`FAIL  ${version}: ${error.message}`)
      }
      client.end()
      await new Promise(done => setTimeout(done, 500))
    }
  } finally {
    server.kill()
    service.close()
  }
  process.exit(failed ? 1 : 0)
}
main()
