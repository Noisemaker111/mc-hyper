// Map oracle: stock Mojang and MC Hyper open the same world's saved maps at a cartography table,
// with paper, a glass pane or an empty map beside each, and take every result. The previews, the
// stacks taken and the map files both servers then save must be equal.
//   node maps.cjs <server-1.21.1.jar> <mchyper-blood binary>
const assert = require('node:assert/strict')
const { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } = require('node:fs')
const { createRequire } = require('node:module')
const { tmpdir } = require('node:os')
const { join } = require('node:path')
const { gzipSync, gunzipSync } = require('node:zlib')
const { data, rcon, start, bot, calm, stop } = require('./harness.cjs')
const nbt = createRequire(join(__dirname, '../../blood-refract/e2e/package.json'))('prismarine-nbt')

const [jar, binary] = process.argv.slice(2)
if (!jar || !binary) throw new Error('usage: maps.cjs <server-1.21.1.jar> <mchyper-blood>')
const EMPTY = { itemCount: 0 }
const id = name => data.itemsByName[name].id
// The saved maps both worlds start with: [scale, locked, xCenter, zCenter].
const MAPS = [[0, 0, 0, 0], [2, 1, 192, -832], [4, 0, 960, 960], [1, 0, -832, 448], [3, 0, -5184, 3008]]
const colors = n => Array.from({ length: 16384 }, (_, i) => (((i * (n + 3)) % 200) << 24) >> 24)

const saved = data => gzipSync(nbt.writeUncompressed({ type: 'compound', name: '', value: { data: { type: 'compound', value: data }, DataVersion: { type: 'int', value: 3955 } } }))
function seed (dir) {
  const at = join(dir, 'world/data')
  mkdirSync(at, { recursive: true })
  MAPS.forEach(([scale, locked, x, z], n) => writeFileSync(join(at, `map_${n}.dat`), saved({
    // Neither server paints a map of a dimension nobody is in, so the pixels stay as written.
    dimension: { type: 'string', value: 'minecraft:the_nether' },
    xCenter: { type: 'int', value: x },
    zCenter: { type: 'int', value: z },
    scale: { type: 'byte', value: scale },
    locked: { type: 'byte', value: locked },
    trackingPosition: { type: 'byte', value: 1 },
    unlimitedTracking: { type: 'byte', value: 0 },
    colors: { type: 'byteArray', value: colors(n) }
  })))
  writeFileSync(join(at, 'idcounts.dat'), saved({ map: { type: 'int', value: MAPS.length - 1 } }))
}
function files (dir) {
  const at = join(dir, 'world/data')
  return Object.fromEntries(readdirSync(at).filter(f => /^(map_\d+|idcounts)\.dat$/.test(f)).sort().map(f => {
    const root = nbt.simplify(nbt.parseUncompressed(gunzipSync(readFileSync(join(at, f))))).data
    if (f === 'idcounts.dat') return [f, root.map]
    const { dimension, xCenter, zCenter, scale, locked, trackingPosition, unlimitedTracking } = root
    const sum = [...root.colors].reduce((n, c, i) => (n * 31 + (c & 255) + i) % 1000000007, 0)
    return [f, { dimension, xCenter, zCenter, scale, locked, trackingPosition, unlimitedTracking, sum }]
  }))
}

const shown = item => item?.itemCount
  ? `${data.items[item.itemId].name}x${item.itemCount}${(item.components ?? []).filter(c => c.type.startsWith('map')).map(c => `{${c.type}=${JSON.stringify(c.data)}}`).sort().join('')}`
  : ''

// Every map with every second item, then the maps just made with each again.
const CASES = []
for (const map of [0, 1, 2, 3, 4]) for (const item of ['paper', 'glass_pane', 'map']) CASES.push([map, item])
for (const map of [5, 6, 7, 8]) for (const item of ['paper', 'glass_pane', 'map']) CASES.push([map, item])

const filledMap = map => ({ itemCount: 1, itemId: id('filled_map'), addedComponentCount: 1, removedComponentCount: 0, components: [{ type: 'map_id', data: map }], removeComponents: [] })

async function answers (artifact) {
  const dir = mkdtempSync(join(tmpdir(), 'maps-'))
  let server, admin, client
  const bots = []
  try {
    seed(dir)
    server = await start(artifact, dir, ['--world', join(dir, 'world'), '--write-world'])
    admin = rcon(server.rport)
    await admin.login()
    await calm(admin)
    const b = await bot(0, server.port, admin, server.stock)
    bots.push(b)
    client = b.client
    let window, slots = [], stateId = 0
    const sent = new Map()
    client.on('open_window', p => { window = p.windowId; slots = [] })
    client.on('window_items', p => { if (p.windowId === window) { slots = [...p.items]; stateId = p.stateId } })
    client.on('set_slot', p => { if (p.windowId === window) { slots[p.slot] = p.item; stateId = p.stateId } })
    client.on('map', p => {
      if (p.columns !== 128) return
      sent.set(p.itemDamage, { scale: p.scale, locked: p.locked, rows: p.rows, sum: [...p.data].reduce((n, c, i) => (n * 31 + c + i) % 1000000007, 0) })
    })
    await b.tp()
    const [x, y, z] = b.home
    const at = { x: x + 2, y, z }
    await admin.run(`setblock ${at.x} ${at.y - 1} ${at.z} stone`)
    await admin.run(`setblock ${at.x} ${at.y} ${at.z} cartography_table`)
    const out = []
    for (const [map, item] of CASES) {
      await admin.run(`clear ${b.name}`)
      const filled = filledMap(map)
      const plain = { itemCount: 3, itemId: id(item), addedComponentCount: 0, removedComponentCount: 0, components: [], removeComponents: [] }
      for (let i = 0; i < 9; i++) client.write('set_creative_slot', { slot: 36 + i, item: [filled, plain][i] ?? EMPTY })
      client.write('held_item_slot', { slotId: 8 })
      window = undefined
      await b.click(at, 4, false)
      await b.sync()
      const press = slot => client.write('window_click', { windowId: window, stateId, slot, mouseButton: 0, mode: 1, changedSlots: [], cursorItem: EMPTY })
      // The table's own three slots, then the inventory with the hotbar last.
      for (const slot of [30, 31]) { press(slot); await b.sync() }
      const preview = shown(slots[2])
      press(2)
      await b.sync()
      out.push(`map ${map} with ${item}: ${preview || 'nothing'} -> ${slots.slice(3).map(shown).filter(Boolean).sort()} table ${slots.slice(0, 3).map(shown)}`)
      client.write('close_window', { windowId: window })
      await b.sync()
    }
    // Every map either world now has, held until the client has been sent its pixels.
    const ids = Array.from({ length: CASES.filter(([, item]) => item !== 'map').length + MAPS.length }, (_, i) => i)
      .filter(i => i < MAPS.length || out.some(line => line.includes(`{map_id=${i}}`)))
    await admin.run(`clear ${b.name}`)
    for (let from = 0; from < ids.length; from += 9) {
      const batch = ids.slice(from, from + 9)
      for (let i = 0; i < 9; i++) client.write('set_creative_slot', { slot: 36 + i, item: i < batch.length ? filledMap(batch[i]) : EMPTY })
      const until = Date.now() + 10000
      while (!batch.every(i => sent.has(i)) && Date.now() < until) await new Promise(resolve => { client.once('update_time', resolve) })
    }
    await admin.run('save-all flush')
    await b.sync()
    if (server.stock) await new Promise(resolve => { client.once('update_time', resolve) })
    return { out, files: files(dir), sent: Object.fromEntries([...sent].sort(([a], [c]) => a - c)) }
  } finally {
    await stop(server, admin, bots)
    rmSync(dir, { recursive: true, force: true })
  }
}

async function main () {
  const stock = await answers(jar)
  const ours = await answers(binary)
  stock.out.forEach((line, i) => { if (line !== ours.out[i]) console.log(`stock ${line}\nours  ${ours.out[i]}`) })
  const same = stock.out.filter((line, i) => line === ours.out[i]).length
  const names = [...new Set([...Object.keys(stock.files), ...Object.keys(ours.files)])]
  const differing = names.filter(f => JSON.stringify(stock.files[f]) !== JSON.stringify(ours.files[f]))
  for (const f of differing) console.log(`${f}\n  stock ${JSON.stringify(stock.files[f])}\n  ours  ${JSON.stringify(ours.files[f])}`)
  console.log(`${same}/${stock.out.length} cartography cases and ${names.length - differing.length}/${names.length} saved files match stock; maps sent to the client: stock ${Object.keys(stock.sent)}, ours ${Object.keys(ours.sent)}`)
  assert.equal(same, stock.out.length)
  assert.equal(differing.length, 0)
  assert.deepEqual(ours.sent, stock.sent)
}

main().catch(error => { console.error(error); process.exitCode = 1 })
