// Capture vanilla Configuration in a headless offline-mode session. The protocol client
// declines known packs so all registry payloads are sent in full. No Play packets are saved.
const { createClient } = require('minecraft-protocol')
const { writeFileSync } = require('node:fs')

const [version, port, output] = process.argv.slice(2)
if (!version || !port || !output) throw new Error('Usage: node capture-config.cjs <version> <port> <output.json>')
const client = createClient({ host: '127.0.0.1', port: Number(port), version, username: 'RefractCapture', auth: 'offline' })
const registries = {}
let tags
const deadline = setTimeout(() => { throw new Error('Timed out waiting for vanilla Configuration') }, 10000)
client.on('error', (error) => { throw error })
client.on('packet', (data, meta, buffer) => {
  if (meta.state !== 'configuration') return
  if (meta.name === 'registry_data') {
    if (registries[data.id] || data.entries.some((entry) => entry.value == null)) throw new Error(`Incomplete vanilla registry ${data.id}`)
    registries[data.id] = { entries: data.entries, wire: buffer.toString('hex') }
  }
  if (meta.name === 'tags') tags = data.tags
  if (meta.name === 'finish_configuration') {
    if (!tags?.length || !Object.keys(registries).length) throw new Error('Incomplete vanilla Configuration')
    writeFileSync(output, JSON.stringify({ version, registries, tags }))
    clearTimeout(deadline)
    client.end()
    process.exit(0)
  }
})
