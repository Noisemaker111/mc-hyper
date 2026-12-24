// Headless proof through MC Hyper's public socket; the only server process is mchyper-blood.
const assert = require('node:assert/strict')
const { mkdtempSync, cpSync, rmSync, readFileSync } = require('node:fs')
const { spawn } = require('node:child_process')
const { createHash } = require('node:crypto')
const { once } = require('node:events')
const net = require('node:net')
const { tmpdir, homedir } = require('node:os')
const { join, resolve } = require('node:path')
const { createClient } = require('minecraft-protocol')
const mcData = require('minecraft-data')
const Chunk = require('prismarine-chunk')
const { Vec3 } = require('vec3')
const { addRegistryColumn } = require('./registry-column.cjs')
const correctProtocol = require('./correct-protocol.cjs')
const useWindows = require('./windows.cjs')
const dumpPackets = require('./dump.cjs')
const legacy = require('minecraft-data/minecraft-data/data/pc/common/legacy.json').items
const source = mcData('1.21.1')
const oldStates = require('minecraft-data/minecraft-data/data/pc/common/legacy.json').blocks

const [binary, world, clientJar] = process.argv.slice(2)
if (!binary || !world) throw new Error('Usage: node mchyper.cjs <mchyper-blood> <real 1.21.1 world> [1.21.1 client.jar]')
// What gen/stock.ts recorded from each version's stock Mojang server.
const cache = process.env.REFRACT_CACHE ?? join(homedir(), '.cache/mchyper-refract')
const stockConfig = version => JSON.parse(readFileSync(join(cache, version, 'capture.json'), 'utf8'))
// Every version the generator builds tables for, plus the server's own.
const versions = process.env.REFRACT_VERSIONS?.split(',') ?? ['1.8.9', '1.9', '1.9.2', '1.9.4', '1.10.2', '1.11', '1.11.2', '1.12', '1.12.1', '1.12.2', '1.13', '1.13.1', '1.13.2', '1.14', '1.14.1', '1.14.3', '1.14.4', '1.15', '1.15.1', '1.15.2', '1.16', '1.16.1', '1.16.2', '1.16.3', '1.16.5', '1.17', '1.17.1', '1.18.1', '1.18.2', '1.19', '1.19.2', '1.19.3', '1.19.4', '1.20.1', '1.20.2', '1.20.4', '1.20.6', '1.21.1', '1.21.3', '1.21.4', '1.21.5', '1.21.6', '1.21.8', '1.21.9', '1.21.11', '26.1', '26.2', '26.3', '26.4', '26.4.1']
// Pre-flattening clients address items and blocks by number; clients before 1.17 hold heights 0 to 255.
const numeric = v => mcData(v).version.version <= 340
const lifted = v => mcData(v).version.version < 755
const nbtSlots = v => mcData(v).version.version < 766 && !numeric(v)
// Up to 1.13.1 a slot is a short id, -1 for empty.
const shortSlots = v => mcData(v).version.version < 402
const password = 'local-refract-test'
const host = '127.0.0.1'
const deadline = AbortSignal.timeout(Number(process.env.REFRACT_DEADLINE ?? 600000))

function rcon (port) {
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
  deadline.addEventListener('abort', () => { for (const p of pending.values()) p.reject(new Error('RCON timed out')) })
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

// What stock places when each block item is used on the top of its support, facing south
// (context 13 of blood-server/oracle/placement.cjs).
const placements = []
for (const [, id, support, runs] of readFileSync(join(__dirname, '../../blood-server/mc-proto/placement_1211.blood'), 'utf8').matchAll(/(?:^|r#")P (\d+) (\S+) ([^\n]+)/gm)) {
  const values = runs.split(' ').flatMap(w => w.includes('*') ? Array(Number(w.split('*')[0])).fill(w.split('*')[1]) : [w])
  const [state, ...rest] = values[13].split(':').map(Number)
  const extras = []
  for (let i = 0; i < rest.length; i += 4) extras.push(rest.slice(i, i + 4))
  if (state) placements.push({ id: Number(id), support: support.split(',')[0], state, extras })
}
function translation (data, version) {
  if (version === '1.21.1') return state => state
  const file = readFileSync(join(__dirname, `../tables/maps_${data.version.version}.blood`), 'utf8')
  const map = []
  for (const [, row] of file.matchAll(/(?:^|r#")B ([^\n]+)/gm)) {
    const f = row.trim().split(' ').map(Number)
    for (let i = 0; i < f.length; i += 3) for (let j = 0; j < f[i]; j++) map.push(f[i + 1] + j * f[i + 2])
  }
  return state => map[state]
}

// Every block item, placed by this client with its own packets, seen back in its own block ids.
async function placeAll (client, version, data, admin, at, held, seen, wait, flush) {
  const lift = lifted(version) ? 64 : 0
  const translate = translation(data, version)
  const [x, y, z] = at
  await admin.run(`tp ${client.username} ${x + 0.5} ${y} ${z - 2.5}`)
  const wrong = []
  let sequence = 0
  for (const p of placements) {
    await admin.run(`fill ${x - 1} ${y} ${z - 1} ${x + 1} ${y + 1} ${z + 1} air`)
    await admin.run(`setblock ${x} ${y - 1} ${z} ${p.support === 'farmland' ? 'farmland[moisture=7]' : p.support}`)
    client.write('set_creative_slot', { slot: 36, item: { ...held.get(p.id), itemCount: 1 } })
    client.write('held_item_slot', { slotId: 0 })
    await flush()
    seen.clear()
    const location = { x, y: y - 1 + lift, z }
    client.write('block_place', version === '1.8.9'
      ? { location, direction: 1, heldItem: held.get(p.id), cursorX: 8, cursorY: 16, cursorZ: 8 }
      : mcData(version).version.version < 315
        ? { hand: 0, location, direction: 1, cursorX: 8, cursorY: 16, cursorZ: 8 }
        : { hand: 0, location, direction: 1, cursorX: 0.5, cursorY: 1, cursorZ: 0.5, insideBlock: false, worldBorderHit: false, sequence: ++sequence })
    await flush()
    for (const [dx, dy, dz, state] of [[0, 0, 0, p.state], ...p.extras]) {
      const got = seen.get(`${x + dx},${y + dy + lift},${z + dz}`)
      if (got !== translate(state)) wrong.push(`${source.items[p.id].name}@${dx},${dy},${dz}: ${got} != ${translate(state)}`)
    }
  }
  return { placed: placements.length, wrong }
}

const normalize = groups => Object.fromEntries(groups.filter(g => g.tags).map(({ tagType, tags }) =>
  [tagType, Object.fromEntries(tags.map(({ tagName, entries }) => [tagName, [...entries].sort((a, b) => a - b)]))]))
function packModels (zip) {
  const eocd = zip.length - 22 // generated archives have no ZIP comment
  assert.equal(zip.readUInt32LE(eocd), 0x06054b50)
  let offset = zip.readUInt32LE(eocd + 16)
  const names = new Set()
  for (let i = 0; i < zip.readUInt16LE(eocd + 10); i++) {
    assert.equal(zip.readUInt32LE(offset), 0x02014b50)
    const size = zip.readUInt16LE(offset + 28)
    const file = zip.toString('utf8', offset + 46, offset + 46 + size)
    const item = /^assets\/refract\/models\/item\/(.+)\.json$/.exec(file)
    if (item) names.add(item[1])
    offset += 46 + size + zip.readUInt16LE(offset + 30) + zip.readUInt16LE(offset + 32)
  }
  return names
}
const renames = { short_grass: 'grass', turtle_scute: 'scute', chain: 'iron_chain' }
const oldNames = new Map()
for (const [id, full] of Object.entries(legacy)) {
  const name = full.split('[')[0].slice(10)
  if (!oldNames.has(name)) oldNames.set(name, id.split(':').map(Number))
}

function chatText (value) {
  if (typeof value === 'string') {
    if (!value.startsWith('{') && !value.startsWith('"')) return value
    try { return chatText(JSON.parse(value)) } catch { return value }
  }
  if (value?.type === 'string' || value?.type === 'compound') return chatText(value.value)
  if (value?.text) return chatText(value.text)
  return ''
}

async function verify (version, port, admin, fixture, lane) {
  const name = 'hyper' + version.replaceAll('.', '')
  const client = createClient({ host, port, version, username: name, auth: 'offline' })
  dumpPackets(client, version)
  const data = mcData(version)
  const registries = {}
  const packets = new Set()
  const slots = new Map()
  const itemsOnWire = new Map()
  const seen = new Map()
  let replies = 0
  let reply = ''
  let position, chunk, tags, pack, boss, failure
  let wake = () => {}
  client.on('error', e => { failure = new Error(`${version}: ${e.message.slice(0, 300)}`); wake() })
  client.on('end', why => { failure = new Error(`${version} disconnected: ${why} in ${client.state} after ${[...packets].slice(-6).join(' ')}`); wake() })
  client.on('packet', (p, meta, buf) => {
    packets.add(`${meta.state}/${meta.name}`)
    // Before 1.20.5 one packet carries every registry.
    if (meta.state === 'configuration' && meta.name === 'registry_data') registries[p.id ?? 'codec'] = buf.toString('hex')
    if (meta.state === 'configuration' && meta.name === 'tags') tags = p.tags
    if (meta.state === 'play' && meta.name === 'position') {
      position = p
      // 1.8 has no confirmation packet: Refract answers the server for it.
      if (version !== '1.8.9') client.write('teleport_confirm', { teleportId: p.teleportId })
    }
    if (meta.name === 'map_chunk' && p.x === fixture.x && p.z === fixture.z && !chunk) chunk = p
    if (meta.name === 'block_change') seen.set(`${p.location.x},${p.location.y},${p.location.z}`, p.type)
    if (meta.name === 'resource_pack_send' || meta.name === 'add_resource_pack') pack = p
    if (meta.name === 'boss_bar' && p.action === 0) boss = p
    // 1.8 draws the boss bar from the dragon entity itself.
    if (version === '1.8.9' && meta.name === 'spawn_entity_living' && p.type === 63) boss = { title: 'Ender Dragon', health: 1 }
    if (meta.state === 'play' && meta.name === 'tags') tags = p.tags ?? Object.entries({ blockTags: 'minecraft:block', itemTags: 'minecraft:item', fluidTags: 'minecraft:fluid', entityTags: 'minecraft:entity_type' }).map(([field, tagType]) => ({ tagType, tags: p[field] }))
    if (meta.name === 'system_chat' || meta.name === 'chat') {
      reply = chatText(p.content ?? p.message)
      if (reply.startsWith('Seed:')) replies++
    }
    if (meta.name === 'chunk_batch_finished') client.write('chunk_batch_received', { chunksPerTick: 25 })
    if (meta.name === 'set_slot' && p.windowId === 0) slots.set(p.slot, p.item)
    wake()
  })
  const abort = () => wake()
  deadline.addEventListener('abort', abort)
  async function wait (predicate, text) {
    for (;;) {
      if (failure) throw failure
      if (deadline.aborted) throw new Error(`${version} timed out waiting for ${text}`)
      const got = predicate()
      if (got) return got
      await new Promise(resolve => { wake = resolve })
    }
  }
  try {
    await wait(() => position && chunk, 'play position and a real chunk')
    let packBytes = 0, models
    // 1.8 cannot retexture by tag and 1.13.x has neither way to key a model, so neither has a pack.
    if (clientJar && data.version.version < source.version.version && version !== '1.8.9' && !version.startsWith('1.13')) {
      const offer = await wait(() => pack, 'generated resource pack offer')
      const url = new URL(offer.url)
      assert.equal(url.host, `${host}:${port}`)
      const response = await fetch(url, { signal: deadline })
      assert.equal(response.status, 200)
      assert.equal(response.headers.get('content-type'), 'application/zip')
      const bytes = Buffer.from(await response.arrayBuffer())
      assert.equal(createHash('sha1').update(bytes).digest('hex'), offer.hash)
      assert.equal(bytes.readUInt32LE(0), 0x04034b50, 'ZIP local file signature')
      models = packModels(bytes)
      assert.equal((await fetch(new URL('/missing.zip', url), { signal: deadline })).status, 404)
      packBytes = bytes.length
    }
    if (version !== '1.21.1' && data.version.version >= 764) {
      const stock = stockConfig(version)
      const wires = data.version.version >= 766
        ? Object.fromEntries(Object.entries(stock.registries).map(([id, r]) => [id, r.wire]))
        : { codec: Object.values(stock.registries).find(r => r.wire).wire }
      assert.deepEqual(registries, wires, `${version}: registry packets differ from stock`)
      assert.deepEqual(normalize(tags), normalize(stock.tags), `${version}: tags differ from stock`)
    } else if (!numeric(version) && version !== '1.21.1') {
      // Without Configuration the tags follow the join; dynamic registries number as Refract's codec does.
      const sent = normalize(await wait(() => tags, 'tags after the join'))
      const stock = normalize(stockConfig(version).tags)
      for (const group of ['minecraft:block', 'minecraft:item', 'minecraft:fluid', 'minecraft:entity_type'].filter(g => stock[g])) assert.deepEqual(sent[group], stock[group], `${version}: ${group} tags differ from stock`)
    }
    let items = 0, custom = 0
    const customNames = new Set()
    for (const item of source.itemsArray) {
      if (!item.id) continue // air is the empty stack
      slots.clear()
      const reply = await admin.run(`give ${name} minecraft:${item.name} 1`)
      const match = /^Gave 1x .* slot (\d+)\)?$/.exec(reply) ?? /^Gave 1x .*\(slot (\d+)\)$/.exec(reply)
      assert.ok(match, `${version} ${item.name}: ${reply}`)
      const actual = await wait(() => slots.get(36 + Number(match[1])), item.name)
      assert.equal(actual.itemCount, 1, `${version}: ${item.name} ${JSON.stringify(actual)}`)
      itemsOnWire.set(item.id, actual)
      if (numeric(version)) {
        // A 1.12 name counts only when the flattening didn't give its id to another item.
        const known = id => data.items[id] !== undefined || data.blocks[id] !== undefined
        const namesake = data.itemsByName[item.name]?.id
        const listed = oldNames.get(item.name)
        const old = listed && known(listed[0]) ? listed : (namesake !== undefined && !legacy[`${namesake}:0`] ? [namesake, 0] : undefined)
        if (old) assert.deepEqual([actual.blockId, actual.itemDamage], old, `${version}: ${item.name}`)
        else {
          if (version !== '1.8.9') {
            assert.equal(actual.blockId, data.itemsByName.diamond_hoe.id, item.name)
            assert.ok(actual.itemDamage > 0 && actual.nbtData?.value?.Unbreakable, item.name)
          } else {
            assert.ok(known(actual.blockId) && actual.nbtData?.value?.RefractId, `${version}: ${item.name} ${JSON.stringify(actual)}`)
          }
          assert.equal(actual.nbtData.value.display.value.Name.value, item.displayName)
          customNames.add(item.name)
          custom++
        }
      } else if (data.itemsByName[renames[item.name] ?? item.name] ?? data.itemsByName[item.name]) {
        assert.equal(actual.itemId, (data.itemsByName[item.name] ?? data.itemsByName[renames[item.name]]).id, `${version}: ${item.name}`)
      } else {
        assert.ok(data.items[actual.itemId], item.name)
        if (nbtSlots(version)) {
          assert.ok(actual.nbtData?.value?.CustomModelData, item.name)
          assert.equal(JSON.parse(actual.nbtData.value.display.value.Name.value).text, item.displayName)
        } else {
          const component = type => actual.components.find(c => c.type === type)?.data
          assert.ok(component('custom_model_data'), item.name)
          assert.equal(chatText(component('item_name')), item.displayName)
        }
        customNames.add(item.name)
        custom++
      }
      items++
    }
    if (models) assert.deepEqual(models, customNames, `${version}: model for every missing item`)
    await admin.run(`gamemode creative ${name}`)
    // Ask the running server which craft commands it supports. For each advertised output,
    // use actual vanilla ingredient variants and send only normal client inventory/command packets.
    client.chat('/craft __refract_registry_probe__')
    const usage = await wait(() => reply.includes('Try: ') && reply, 'server craft catalog')
    const recipes = usage.split('Try: ')[1].split(', ')
    const empty = shortSlots(version) ? { itemId: -1 } : nbtSlots(version) ? { present: false } : { itemCount: 0 }
    const recipeGaps = []
    for (const recipe of recipes) {
      const id = source.itemsByName[recipe]?.id
      assert.ok(source.recipes[id]?.length, `missing vanilla recipe for ${recipe}`)
      const registered = source.recipes[id]
      let matches = false
      for (const variant of registered) {
        const counts = new Map()
        for (const input of (variant.ingredients ?? variant.inShape.flat()).filter(Number.isInteger)) {
          counts.set(input, (counts.get(input) ?? 0) + 1)
        }
        const input = [...counts.entries()].map(([itemId, itemCount]) => ({ ...itemsOnWire.get(itemId), itemCount }))
        for (let i = 0; i < 9; i++) client.write('set_creative_slot', { slot: 36 + i, item: input[i] ?? empty })
        reply = ''
        client.chat(`/craft ${recipe}`)
        const text = await wait(() => /^(Crafted|Need) /.test(reply) && reply, `craft result for ${recipe}`)
        if (text.startsWith(`Crafted ${variant.result.count}x ${recipe}`)) { matches = true; break }
      }
      if (!matches) recipeGaps.push(recipe)
    }
    // A command round trip: everything sent before it has been handled when the reply arrives.
    const flush = async () => {
      const before = replies
      client.chat('/seed')
      await wait(() => replies > before, 'command reply')
    }
    const placing = await placeAll(client, version, data, admin, [fixture.x * 16 + 2 + lane * 3, 150, fixture.z * 16 + 8], itemsOnWire, seen, wait, flush)
    const windows = await useWindows({ client, version, data, source, admin, at: [fixture.x * 16 + 2 + lane * 3, 160, fixture.z * 16 + 8], held: itemsOnWire, wait, flush })
    client.chat('/dim end')
    const dragon = await wait(() => boss, 'real Ender Dragon boss bar after the dimension command')
    assert.match(JSON.stringify(dragon.title), /dragon/i)
    assert.ok(dragon.health > 0 && dragon.health <= 1)
    // A packet this client cannot read is a failure even when every later step passes.
    if (failure) throw failure
    return { version, chunk, items, custom, packBytes, recipes: recipes.length - recipeGaps.length, recipeGaps,
      placing, windows, packets: packets.size, registries: Object.keys(registries).length,
      tags: tags?.reduce((n, r) => n + (r.tags?.length ?? 0), 0) ?? 0 }
  } finally {
    deadline.removeEventListener('abort', abort)
    client.end()
  }
}

// Block states count through their properties with the last one fastest.
function stateHalf (block, state) {
  let index = state - block.minStateId
  for (let i = block.states.length - 1; i >= 0; i--) {
    const prop = block.states[i]
    if (prop.name === 'half') return prop.values[index % prop.num_values]
    index = Math.floor(index / prop.num_values)
  }
}

function checkChunk (native, translated, fixture) {
  const { version, chunk } = translated
  const data = mcData(version)
  const old = numeric(version)
  const low = lifted(version)
  const column = new (Chunk(version))({ minY: low ? 0 : -64, worldHeight: low ? 256 : 384 })
  // The old direct palette uses 13 wire bits, not the bit width of minecraft-data's highest
  // registered ID (12). See ViaVersion ChunkSectionType1_9.GLOBAL_PALETTE.
  if (old && version !== '1.8.9') column.maxBitsPerBlock = 13
  const protocol = data.version.version
  if (protocol >= 393 && protocol < 757) column.maxBitsPerBlock = protocol >= 735 ? 15 : 14
  const oracle = new (Chunk('1.21.1'))({ minY: -64, worldHeight: 384 })
  oracle.load(native.chunkData)
  assert.deepEqual([chunk.x, chunk.z], [native.x, native.z], 'compared chunk coordinates')
  column.load(chunk.chunkData, chunk.bitMap, true, chunk.groundUp)
  for (let i = 0; i < source.blocksArray.length; i++) {
    const block = source.blocksArray[i]
    const pos = { x: i & 15, y: fixture.y + (i >> 8), z: (i >> 4) & 15 }
    assert.equal(oracle.getBlockStateId(pos), block.defaultState, `native default state of ${block.name}`)
  }
  const map = []
  if (version !== '1.21.1') {
    const file = readFileSync(join(__dirname, `../tables/maps_${data.version.version}.blood`), 'utf8')
    for (const [, row] of file.matchAll(/(?:^|r#")B ([^\n]+)/gm)) {
      const fields = row.trim().split(' ').map(Number)
      for (let i = 0; i < fields.length; i += 3) {
        for (let j = 0; j < fields[i]; j++) map.push(fields[i + 1] + j * fields[i + 2])
      }
    }
    assert.equal(map.length, source.blocksArray.at(-1).maxStateId + 1, `${version}: full block-state table`)
    for (const id of map) {
      assert.ok(old ? oldStates[`${id >> 4}:${id & 15}`] && data.blocks[id >> 4] : data.blocksByStateId?.[id] ?? data.blocksArray.some(b => id >= b.minStateId && id <= b.maxStateId), `${version}: invalid target state ${id}`)
    }
  }
  // Two-cell doors stay two cells: the old games keep the upper half in the fourth metadata bit.
  if (old) {
    for (const block of source.blocksArray.filter(b => b.name.endsWith('_door'))) {
      for (let s = block.minStateId; s <= block.maxStateId; s++) {
        const upper = stateHalf(block, s) === 'upper'
        assert.equal((map[s] & 15) >= 8, upper, `${version}: ${block.name} state ${s} changes half`)
      }
    }
  }
  const states = new Set()
  const blocks = new Set()
  let cells = 0
  for (let y = -64; y < (low ? 192 : 320); y++) {
    for (let z = 0; z < 16; z++) for (let x = 0; x < 16; x++) {
      const state = oracle.getBlockStateId({ x, y, z })
      const expected = map.length ? map[state] : state
      const at = { x, y: low ? y + 64 : y, z }
      const got = version === '1.8.9' ? column.getBlockType(new Vec3(at.x, at.y, at.z)) << 4 | column.getBlockData(new Vec3(at.x, at.y, at.z)) : column.getBlockStateId(at)
      assert.equal(got, expected, `${version} block at ${x},${y},${z}`)
      states.add(state)
      blocks.add(source.blocksByStateId[state].id)
      cells++
    }
  }
  return `${blocks.size} blocks/${states.size} states (${cells} live chunk cells)`
}

async function main () {
  versions.forEach(correctProtocol)
  const root = mkdtempSync(join(tmpdir(), 'refract-proof-'))
  let server, exited, admin
  try {
    cpSync(world, join(root, 'world'), { recursive: true })
    rmSync(join(root, 'world/playerdata'), { force: true, recursive: true })
    const fixture = addRegistryColumn(join(root, 'world'), source.blocksArray)
    server = spawn(resolve(binary), ['--host', host, '--port', '0', '--rcon-port', '0', '--rcon-password', password,
      '--world', join(root, 'world'), '--radius', '1', '--compress', '256',
      ...(clientJar ? ['--refract-client-jar', resolve(clientJar)] : [])], { cwd: root, stdio: ['ignore', 'pipe', 'inherit'] })
    exited = once(server, 'exit').catch(error => { if (server.pid) throw error })
    const [port, rconPort] = await new Promise((resolve, reject) => {
      let text = ''
      server.once('error', reject)
      server.once('exit', code => reject(new Error(`MC Hyper exited (${code}): ${text}`)))
      server.stdout.on('data', buf => {
        text += buf
        const match = /READY .*?\bport=(\d+) rcon_port=(\d+)/.exec(text)
        if (match) resolve(match.slice(1).map(Number))
      })
      deadline.addEventListener('abort', () => reject(new Error(`No READY: ${text}`)), { once: true })
    })
    admin = rcon(rconPort)
    await admin.login()
    // The fixture column holds every block's default state; a random tick would age a sapling.
    assert.match(await admin.run('gamerule randomTickSpeed 0'), /now set to: 0/)
    const results = await Promise.all(versions.map((v, lane) => verify(v, port, admin, fixture, lane)))
    const native = results.find(r => r.version === '1.21.1')
    assert.ok(native.recipes >= 10, 'native vanilla craft coverage regressed')
    for (const r of results) {
      const blocks = checkChunk(native.chunk, r, fixture)
      console.log(`${r.version}: ${r.windows} block windows opened and used`)
      console.log(`${r.version}: ${r.placing.placed} block items placed, ${r.placing.wrong.length} wrong cells ${r.placing.wrong.slice(0, 8).join('; ')}`)
      assert.equal(r.placing.wrong.length, 0, `${r.version}: placed blocks differ from stock`)
      assert.equal(r.recipes, native.recipes, `${r.version}: live crafting differs from native`)
      assert.deepEqual(r.recipeGaps, native.recipeGaps, `${r.version}: recipe gaps differ from native`)
      console.log(`${r.version}: ${r.items} item stacks (${r.custom} custom), ${blocks}, ${r.recipes} live vanilla crafts (${r.recipeGaps.length} server mismatches: ${r.recipeGaps.join(', ')}), ${r.packets} packet types, ${r.registries} synced registries, ${r.tags} tags${r.packBytes ? `, ${r.packBytes} resource pack bytes` : ''}`)
    }
  } finally {
    admin?.socket.destroy()
    server?.kill('SIGTERM')
    await exited
    rmSync(root, { force: true, recursive: true })
  }
}

main().catch(error => { console.error(error); process.exitCode = 1 })
