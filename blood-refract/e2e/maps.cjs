// A drop-in world's saved map, held by a client of each version through MC Hyper's one port: the
// client is sent the map's pixels and an item that names it, and the item it sends back keeps the name.
//   node maps.cjs <mchyper-blood binary>    (REFRACT_VERSIONS=1.8.9,26.4.1 narrows the run)
const assert = require('node:assert/strict')
const { createHash } = require('node:crypto')
const { mkdirSync, mkdtempSync, readFileSync, writeFileSync, rmSync } = require('node:fs')
const { spawn } = require('node:child_process')
const { once } = require('node:events')
const { tmpdir } = require('node:os')
const { join, resolve } = require('node:path')
const { gzipSync, gunzipSync } = require('node:zlib')
const nbt = require('prismarine-nbt')
const mcData = require('minecraft-data')
const { createClient } = require('minecraft-protocol')
const correctProtocol = require('./correct-protocol.cjs')

const binary = process.argv[2]
const versions = (process.env.REFRACT_VERSIONS ?? '1.8.9,1.12.2,1.13.2,1.16.5,1.17.1,1.20.4,1.20.6,1.21.1,1.21.4,1.21.5,26.1,26.4.1').split(',')
const MAP = 7
// Colour ids every palette since 1.8 has, so no client's copy is repainted.
const colors = Array.from({ length: 16384 }, (_, i) => i % 140)
const int = value => ({ type: 'int', value })
const byte = value => ({ type: 'byte', value })
const text = value => ({ type: 'string', value })
const compound = value => ({ type: 'compound', value })
const save = (path, value) => writeFileSync(path, gzipSync(nbt.writeUncompressed({ type: 'compound', name: '', value })))

function uuid (name) {
  const h = createHash('md5').update(`OfflinePlayer:${name}`).digest()
  h[6] = (h[6] & 15) | 48
  h[8] = (h[8] & 63) | 128
  return h.toString('hex').replace(/(.{8})(.{4})(.{4})(.{4})(.{12})/, '$1-$2-$3-$4-$5')
}

function seed (dir) {
  const world = join(dir, 'world')
  mkdirSync(join(world, 'data'), { recursive: true })
  mkdirSync(join(world, 'playerdata'), { recursive: true })
  writeFileSync(join(dir, 'eula.txt'), 'eula=true\n')
  writeFileSync(join(dir, 'server.properties'), 'online-mode=false\nlevel-name=world\nwhite-list=false\ngamemode=creative\n')
  save(join(world, `data/map_${MAP}.dat`), {
    data: compound({ dimension: text('minecraft:overworld'), xCenter: int(0), zCenter: int(0), scale: byte(2), locked: byte(1), colors: { type: 'byteArray', value: colors.map(c => (c << 24) >> 24) } }),
    DataVersion: int(3955)
  })
  const held = compound({ Slot: byte(0), id: text('minecraft:filled_map'), count: int(1), components: compound({ 'minecraft:map_id': int(MAP) }) })
  versions.forEach((_, i) => save(join(world, `playerdata/${uuid(`m${i}`)}.dat`), { DataVersion: int(3955), Inventory: { type: 'list', value: { type: 'compound', value: [held.value] } } }))
  return world
}

/** Joins, takes the map and its item, and sends a copy of the item back into the next slot. */
function visit (port, version, username) {
  return new Promise((resolve, reject) => {
    const client = createClient({ host: '127.0.0.1', port, version, username, auth: 'offline', hideErrors: true })
    const got = {}
    const fail = why => { clearTimeout(timer); client.end(); reject(new Error(`${version}: ${why}; got ${Object.keys(got)}`)) }
    const timer = setTimeout(() => fail('timed out'), 20000)
    const settle = () => {
      if (!got.map || !got.item || got.sent) return
      got.sent = true
      // 1.21.5 on sends each component's value as its bytes.
      const item = mcData(version).version.version >= 770
        ? { ...got.item, components: got.item.components.map(c => ({ type: c.type, data: Buffer.from([c.data]) })) }
        : got.item
      client.write('set_creative_slot', { slot: 37, item })
      // The keep-alive round trip that follows puts the write behind us.
      client.once('keep_alive', () => { clearTimeout(timer); client.end(); resolve(got) })
    }
    client.on('error', error => fail(String(error.message).slice(0, 200)))
    client.on('kick_disconnect', p => fail(`kicked ${JSON.stringify(p).slice(0, 200)}`))
    client.on('map', p => { got.map = p; settle() })
    client.on('window_items', p => { if (p.windowId === 0 && p.items[36]) { got.item = p.items[36]; settle() } })
  })
}

function named (version, item) {
  const protocol = mcData(version).version.version
  if (protocol <= 340) return item.itemDamage
  if (protocol < 766) return item.nbtData?.value?.map?.value
  return item.components.find(c => c.type === 'map_id')?.data
}

async function main () {
  if (!binary) throw new Error('usage: maps.cjs <mchyper-blood>')
  versions.forEach(correctProtocol)
  const dir = mkdtempSync(join(tmpdir(), 'refract-maps-'))
  const world = seed(dir)
  const server = spawn(resolve(binary), ['--pack', dir, '--world', world, '--write-world', '--host', '127.0.0.1', '--port', '0', '--rcon-port', '0', '--rcon-password', 'local-refract-test', '--radius', '2', '--mobs', '0', '--max-players', '80'], { cwd: dir, stdio: ['ignore', 'pipe', 'inherit'] })
  const exited = once(server, 'exit')
  try {
    const port = await new Promise((resolve, reject) => {
      let out = ''
      server.stdout.on('data', chunk => {
        out += chunk
        const ready = /READY .*?\bport=(\d+)/.exec(out)
        if (ready) resolve(Number(ready[1]))
      })
      server.once('exit', code => reject(new Error(`MC Hyper exited (${code}): ${out}`)))
    })
    const seen = await Promise.all(versions.map((version, i) => visit(port, version, `m${i}`)))
    server.kill('SIGTERM')
    await exited
    versions.forEach((version, i) => {
      const { map, item } = seen[i]
      assert.equal(map.itemDamage, MAP, `${version}: map packet id`)
      assert.equal(map.scale, 2, `${version}: map scale`)
      assert.deepEqual([...map.data].map(c => c & 255), colors, `${version}: map pixels`)
      assert.equal(named(version, item), MAP, `${version}: the item names its map`)
      const player = nbt.simplify(nbt.parseUncompressed(gunzipSync(readFileSync(join(world, `playerdata/${uuid(`m${i}`)}.dat`)))))
      const back = player.Inventory.find(entry => entry.Slot === 1)
      assert.equal(back?.components?.['minecraft:map_id'], MAP, `${version}: the item sent back names its map`)
      console.log(`${version}: map ${MAP} sent, named by its item, and kept through the client`)
    })
  } finally {
    server.kill('SIGTERM')
    await exited
    rmSync(dir, { recursive: true, force: true })
  }
}

main().catch(error => { console.error(error); process.exitCode = 1 })
