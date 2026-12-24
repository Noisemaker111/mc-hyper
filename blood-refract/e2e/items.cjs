// A client of each release on MC Hyper's one port is handed decorated items and a saved map, checks
// what it is shown and copies every one as creative mode does; it also writes a book and quill, signs
// it, opens it and copies the signed stack. The player the server saves must hold each copy with
// exactly the original's components, and both books with exactly the client's words. It then trades
// with a villager and names a stick on an anvil, and the saved player must hold the bread, the change
// and the named stick.
//   node items.cjs <mchyper-blood binary>    (REFRACT_VERSIONS=1.8.9,26.4.1 picks releases; the default is all)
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
const dumpPackets = require('./dump.cjs')
const rcon = require('./rcon.cjs')

const binary = process.argv[2]
const versions = require('./versions.cjs')

const protocol = v => mcData(v).version.version
const numeric = v => protocol(v) <= 340
const componentSlots = v => protocol(v) >= 766
const save = (path, value) => writeFileSync(path, gzipSync(nbt.writeUncompressed({ type: 'compound', name: '', value })))
const DRAFT = ['Draft\nline two', 'quotes " and \\ backslash']
const PAGES = ['Once upon a time\nthe end', 'quotes " and \\ backslash', 'é ß 中 🜁', '{"text":"just words"}', '']
const TITLE = 'A Tale 中'
const MAP = 7
const EMERALDS = 10
const NAME = 'Cane 中'
// Colour ids every palette since 1.8 has, so no client's copy is repainted.
const colors = Array.from({ length: 16384 }, (_, i) => i % 140)
// Where the originals and their copies sit, as both window slots and saved slots.
const ORIGINAL = 9
const COPY = 20
const str = value => ({ type: 'string', value })
const int = value => ({ type: 'int', value })
const byte = value => ({ type: 'byte', value })
const compound = value => ({ type: 'compound', value })
const list = (type, value) => ({ type: 'list', value: { type, value } })

const ITEMS = [
  ['diamond_sword', { damage: int(100), repair_cost: int(3), custom_name: str('"Blade"'), enchantments: compound({ levels: compound({ 'minecraft:sharpness': int(5), 'minecraft:unbreaking': int(3) }) }) }],
  ['enchanted_book', { stored_enchantments: compound({ levels: compound({ 'minecraft:mending': int(1) }) }) }],
  ['potion', { potion_contents: compound({ potion: str('minecraft:swiftness') }) }],
  ['leather_chestplate', { dyed_color: compound({ rgb: int(0x3366cc) }), trim: compound({ material: str('minecraft:gold'), pattern: str('minecraft:coast') }) }],
  ['shield', { base_color: str('red'), banner_patterns: list('compound', [{ pattern: str('minecraft:stripe_top'), color: str('white') }, { pattern: str('minecraft:creeper'), color: str('black') }]) }],
  ['decorated_pot', { pot_decorations: list('string', ['minecraft:angler_pottery_sherd', 'minecraft:brick', 'minecraft:skull_pottery_sherd', 'minecraft:brick']) }],
  ['suspicious_stew', { suspicious_stew_effects: list('compound', [{ id: str('minecraft:night_vision'), duration: int(100) }]) }],
  ['firework_rocket', { fireworks: compound({ flight_duration: byte(2), explosions: list('compound', [{ shape: str('star'), colors: { type: 'intArray', value: [0xb3312c] }, fade_colors: { type: 'intArray', value: [0x253192] }, has_trail: byte(1) }]) }) }],
  ['firework_star', { firework_explosion: compound({ shape: str('burst'), colors: { type: 'intArray', value: [0xf0f0f0, 0x1e1b1b] }, has_twinkle: byte(1) }) }],
  ['filled_map', { map_id: int(MAP) }]
]

function uuid (name) {
  const h = createHash('md5').update(`OfflinePlayer:${name}`).digest()
  h[6] = (h[6] & 15) | 48
  h[8] = (h[8] & 63) | 128
  return h.toString('hex').replace(/(.{8})(.{4})(.{4})(.{4})(.{12})/, '$1-$2-$3-$4-$5')
}

function seed (dir) {
  const world = join(dir, 'world')
  mkdirSync(join(world, 'playerdata'), { recursive: true })
  writeFileSync(join(dir, 'eula.txt'), 'eula=true\n')
  writeFileSync(join(dir, 'server.properties'), 'online-mode=false\nlevel-name=world\nwhite-list=false\ngamemode=creative\n')
  mkdirSync(join(world, 'data'), { recursive: true })
  save(join(world, `data/map_${MAP}.dat`), {
    data: compound({ dimension: str('minecraft:overworld'), xCenter: int(0), zCenter: int(0), scale: byte(2), locked: byte(1), colors: { type: 'byteArray', value: colors.map(c => (c << 24) >> 24) } }),
    DataVersion: int(3955)
  })
  const held = ITEMS.map(([id, components], i) => ({ Slot: byte(ORIGINAL + i), id: str(`minecraft:${id}`), count: int(1), components: compound(Object.fromEntries(Object.entries(components).map(([k, v]) => [`minecraft:${k}`, v]))) }))
  held.push({ Slot: byte(0), id: str('minecraft:writable_book'), count: int(1) })
  held.push({ Slot: byte(7), id: str('minecraft:stick'), count: int(1) })
  held.push({ Slot: byte(8), id: str('minecraft:emerald'), count: int(EMERALDS) })
  versions.forEach((_, i) => save(join(world, `playerdata/${uuid(`i${i}`)}.dat`), { DataVersion: int(3955), Inventory: list('compound', held) }))
  return world
}

// What a player of the release is shown: the sword's name and enchantment levels, and the shield's
// banner layers.
function shown (version, sword, shield) {
  if (componentSlots(version)) {
    const of = (item, type) => item.components.find(c => c.type === type)?.data
    const written = nbt.simplify(of(sword, 'custom_name'))
    return { name: written.text ?? written, levels: of(sword, 'enchantments').enchantments.map(e => e.level).sort(), layers: of(shield, 'banner_patterns').layers.length }
  }
  const tag = nbt.simplify(sword.nbtData)
  const written = numeric(version) ? tag.display.Name : JSON.parse(tag.display.Name)
  const name = written.text ?? written
  return { name, levels: (tag.ench ?? tag.Enchantments).map(e => e.lvl).sort(), layers: nbt.simplify(shield.nbtData).BlockEntityTag.Patterns.length }
}

// An NBT string is Java's modified UTF-8, which the JavaScript reader decodes as plain UTF-8: a
// character past U+FFFF arrives as the bytes of its two surrogates.
const surrogate = u => Buffer.from([0xed, 0x80 | ((u >> 6) & 63), 0x80 | (u & 63)])
const javaBytes = s => Buffer.concat([...s].map(c => c.codePointAt(0) < 0x10000 ? Buffer.from(c) : Buffer.concat([surrogate(c.charCodeAt(0)), surrogate(c.charCodeAt(1))])))
const inNbt = s => javaBytes(s).toString()

// What the client holds: the pages, and for a signed book its title and author.
function held (version, item) {
  if (!item) return {}
  if (!componentSlots(version)) {
    const tag = item.nbtData?.value
    const pages = tag?.pages?.value.value
    if (!tag?.title) return { pages }
    // A signed page is a JSON component.
    return { title: tag.title.value, author: tag.author.value, pages: pages.map(p => { const c = JSON.parse(p); return typeof c === 'string' ? c : c.text }) }
  }
  const signed = item.components?.find(c => c.type === 'written_book_content')?.data
  if (signed) return { title: signed.rawTitle, author: signed.author, pages: signed.pages.map(p => nbt.simplify(p.content)) }
  return { pages: item.components?.find(c => c.type === 'writable_book_content')?.data.pages.map(p => p.content) }
}

// 1.8 to 1.12.2 send the edited item's own bytes on a plugin channel.
function slotBytes (id, tag) {
  const head = Buffer.alloc(5)
  head.writeInt16BE(id)
  head.writeInt8(1, 2)
  return Buffer.concat([head, nbt.writeUncompressed({ type: 'compound', name: '', value: tag })])
}

function edit (client, version, pages, title) {
  if (numeric(version)) {
    const tag = title === undefined ? { pages: list('string', pages) } : { pages: list('string', pages), title: str(title), author: str('someone else') }
    client.write('custom_payload', { channel: title === undefined ? 'MC|BEdit' : 'MC|BSign', data: slotBytes(title === undefined ? 386 : 387, tag) })
  } else if (protocol(version) < 756) {
    const id = mcData(version).itemsByName.writable_book.id
    const tag = { type: 'compound', name: '', value: title === undefined ? { pages: list('string', pages) } : { pages: list('string', pages), title: str(title) } }
    const book = protocol(version) < 402 ? { itemId: id, itemCount: 1, nbtData: tag } : { present: true, itemId: id, itemCount: 1, nbtData: tag }
    client.write('edit_book', { new_book: book, signing: title !== undefined, hand: 0 })
  } else {
    client.write('edit_book', { hand: 0, pages, title })
  }
}

function use (client, version, item) {
  if (version === '1.8.9') return client.write('block_place', { location: { x: -1, y: -1, z: -1 }, direction: -1, heldItem: item, cursorX: 0, cursorY: 0, cursorZ: 0 })
  client.write('use_item', { hand: protocol(version) >= 775 ? 'main_hand' : 0, sequence: 1, rotation: { x: 0, y: 0 } })
}

// 1.21.5 on sends each component's value as its bytes.
function untrusted (client, version, item) {
  if (protocol(version) < 770 || !item.components) return item
  const components = item.components.map(c => {
    const whole = client.serializer.proto.createPacketBuffer('SlotComponent', c)
    let at = 0
    while (whole[at++] & 128);
    return { type: c.type, data: whole.subarray(at) }
  })
  return { ...item, components }
}

// The villager and the anvil, as a player of the release uses them: the offers must name the server's
// stacks by the client's own item ids, and the client's clicks must move them.
async function stations (client, version, admin, { until, changed, at }) {
  const data = mcData(version)
  const id = name => data.itemsByName[name].id
  const itemId = item => item?.blockId ?? item?.itemId
  const empty = numeric(version) ? { blockId: -1 } : protocol(version) < 402 ? { itemId: -1 } : protocol(version) < 766 ? { present: false } : { itemCount: 0 }
  let open, items, offers, action = 0, sequence = 100
  // A villager sells each offer 16 times, so the players of one run are spread over several.
  const villagers = []
  const crowd = Math.ceil(versions.length / 16)
  const villagerType = (data.entitiesByName.villager ?? data.entitiesByName.Villager).id
  client.on('packet', (p, meta) => {
    if ((meta.name === 'spawn_entity' || meta.name === 'spawn_entity_living') && p.type === villagerType) villagers.push(p.entityId)
    else if (meta.name === 'open_window') { open = p; items = undefined }
    else if (meta.name === 'window_items' && p.windowId === open?.windowId) items = [...p.items]
    else if (meta.name === 'set_slot' && p.windowId === open?.windowId && items) items[p.slot] = p.item
    else if (meta.name === 'trade_list') offers = p.trades.map(o => [itemId(o.inputItem1), o.inputItem1.itemCount, itemId(o.outputItem), o.outputItem.itemCount])
    else if (meta.name === 'custom_payload' && (p.channel === 'MC|TrList' || p.channel === 'minecraft:trader_list')) offers = plainOffers(version, p.data)
    else return
    changed()
  })
  const click = (slot, mode) => client.write('window_click', protocol(version) < 755
    ? { windowId: open.windowId, slot, mouseButton: 0, action: ++action, mode, item: empty }
    : { windowId: open.windowId, stateId: 0, slot, mouseButton: 0, mode, changedSlots: [], cursorItem: protocol(version) < 770 ? empty : undefined })
  const has = (slot, name) => items?.[slot] && itemId(items[slot]) === id(name) && (items[slot].itemCount ?? 0) > 0

  for (let i = 0; i < crowd; i++) await admin.run('spawnmob villager')
  await until('seeing the villager', () => villagers.length >= crowd)
  const villager = villagers[Number(client.username.slice(1)) % crowd]
  client.write('use_entity', protocol(version) >= 775
    ? { target: villager, hand: 'main_hand', location: { x: 0, y: 1, z: 0 }, sneaking: false }
    : { target: villager, mouse: 0, hand: 0, sneaking: false })
  await until('reading the offers', () => open && items && offers)
  assert.deepEqual(offers[0], [id('emerald'), 1, id('bread'), 6], 'the first offer')
  if (numeric(version)) client.write('custom_payload', { channel: 'MC|TrSel', data: Buffer.alloc(4) })
  else client.write('select_trade', { slot: 0 })
  await until('choosing the trade', () => has(2, 'bread'))
  click(2, 1)
  await until('trading', () => items.slice(3).some(i => i && itemId(i) === id('bread') && i.itemCount === 6))
  client.write('close_window', { windowId: open.windowId })

  const [x, y, z] = at
  const lift = protocol(version) < 755 ? 64 : 0
  await admin.run(`setblock ${x} ${y - lift} ${z} anvil`)
  open = undefined
  const location = { x, y, z }
  client.write('block_place', version === '1.8.9'
    ? { location, direction: 4, heldItem: empty, cursorX: 0, cursorY: 8, cursorZ: 8 }
    : { hand: 0, location, direction: 4, cursorX: 0, cursorY: 0.5, cursorZ: 0.5, insideBlock: false, worldBorderHit: false, sequence: ++sequence })
  await until('opening the anvil', () => open && items)
  const stick = items.findIndex((i, n) => n >= 3 && i && itemId(i) === id('stick'))
  click(stick, 1)
  await until('filling the anvil', () => has(0, 'stick'))
  if (numeric(version)) {
    const bytes = Buffer.from(NAME)
    client.write('custom_payload', { channel: 'MC|ItemName', data: Buffer.concat([Buffer.from([bytes.length]), bytes]) })
  } else {
    client.write('name_item', { name: NAME })
  }
  await until('naming', () => has(2, 'stick'))
  click(2, 1)
  await until('taking the named stick', () => !has(2, 'stick') && items.slice(3).some(i => i && itemId(i) === id('stick')))
}

// Offers as clients before 1.14 read them: window, count, then per offer its stacks and use counts.
function plainOffers (version, bytes) {
  const data = Buffer.from(bytes)
  let at = 4
  const count = data[at++]
  const varint = () => { let n = 0; let shift = 0; let b; do { b = data[at++]; n |= (b & 127) << shift; shift += 7 } while (b & 128); return n }
  const stack = () => {
    let id, size
    if (protocol(version) < 402) {
      id = data.readInt16BE(at); at += 2
      if (id === -1) return [id, 0]
      size = data[at++]
      // Before the flattening the damage value sits between.
      if (numeric(version)) at += 2
    } else {
      if (!data[at++]) return [-1, 0]
      id = varint()
      size = data[at++]
    }
    // Trade stacks here carry no tag: one zero byte.
    assert.equal(data[at++], 0, 'an untagged offer stack')
    return [id, size]
  }
  return Array.from({ length: count }, () => {
    const first = stack()
    const made = stack()
    if (data[at++]) stack()
    at += 9
    return [...first, ...made]
  })
}

function visit (port, version, username, admin) {
  return new Promise((resolve, reject) => {
    const client = createClient({ host: '127.0.0.1', port, version, username, auth: 'offline', hideErrors: true })
    dumpPackets(client, version)
    let items
    let slot
    let map
    let placed = false
    let position
    let opened = false
    let changed = () => {}
    let step = 'joining'
    const fail = why => { clearTimeout(timer); client.end(); reject(new Error(`${version} ${step}: ${why}`)) }
    const timer = setTimeout(() => fail(`timed out; holding ${JSON.stringify(held(version, slot))}`), 30000)
    const until = (what, test) => new Promise(resolve => {
      step = what
      changed = () => { if (test()) { changed = () => {}; resolve() } }
      changed()
    })
    client.on('error', error => { if (error.name !== 'PartialReadError') fail(String(error.message).slice(0, 300)) })
    client.on('kick_disconnect', p => fail(`kicked ${JSON.stringify(p).slice(0, 200)}`))
    client.on('window_items', p => { if (p.windowId === 0) { items = p.items; slot = p.items[36]; changed() } })
    client.on('set_slot', p => { if (p.windowId === 0 && p.slot === 36) { slot = p.item; changed() } })
    client.on('map', p => { map = p; changed() })
    client.on('open_book', () => { opened = true; changed() })
    client.on('custom_payload', p => { if (p.channel === 'MC|BOpen' || p.channel === 'minecraft:book_open') { opened = true; changed() } })
    client.on('position', p => { position ??= p; placed = true; changed() })
    ;(async () => {
      await until('joining', () => placed && slot && map)
      const full = items.slice(ORIGINAL, ORIGINAL + ITEMS.length)
      const seen = { shown: shown(version, full[0], full[4]), map, named: named(version, full[ITEMS.length - 1]) }
      full.forEach((item, i) => client.write('set_creative_slot', { slot: COPY + i, item: untrusted(client, version, item) }))
      client.write('held_item_slot', { slotId: 0 })
      edit(client, version, DRAFT)
      await until('writing', () => held(version, slot).pages?.length === DRAFT.length)
      seen.draft = held(version, slot)
      edit(client, version, PAGES, TITLE)
      await until('signing', () => held(version, slot).title !== undefined)
      seen.signed = held(version, slot)
      use(client, version, slot)
      await until('opening', () => opened)
      client.write('set_creative_slot', { slot: 37, item: copyable(client, version, slot) })
      const at = [Math.floor(position.x), Math.floor(position.y), Math.floor(position.z) - 2]
      await stations(client, version, admin, { at, until, changed: () => changed() })
      // The keep-alive round trip that follows puts the writes behind us.
      step = 'copying'
      client.once('keep_alive', () => { clearTimeout(timer); client.end(); resolve(seen) })
    })().catch(error => fail(error.stack.slice(0, 600)))
  })
}

// The signed book as the client sends it back. The reader above mangles a character past U+FFFF, so
// from 1.21.5 the pages' own bytes are sent.
function copyable (client, version, item) {
  if (protocol(version) < 770) return item
  const varint = n => { const out = []; do { out.push((n & 127) | (n > 127 ? 128 : 0)); n >>>= 7 } while (n); return Buffer.from(out) }
  const string = s => Buffer.concat([varint(Buffer.byteLength(s)), Buffer.from(s)])
  const content = item.components.find(c => c.type === 'written_book_content').data
  // An NBT string tag, as Java writes it.
  const tag = s => { const bytes = javaBytes(s); return Buffer.concat([Buffer.from([8, bytes.length >> 8, bytes.length & 255]), bytes]) }
  const data = Buffer.concat([string(content.rawTitle), Buffer.from([0]), string(content.author), varint(content.generation), varint(content.pages.length),
    ...PAGES.flatMap(p => [tag(p), Buffer.from([0])]), Buffer.from([content.resolved ? 1 : 0])])
  return { ...item, addedComponentCount: 1, components: [{ type: 'written_book_content', data }] }
}

// The map the item says it is.
function named (version, item) {
  if (numeric(version)) return item.itemDamage
  if (!componentSlots(version)) return item.nbtData?.value?.map?.value
  return item.components.find(c => c.type === 'map_id')?.data
}

async function main () {
  if (!binary) throw new Error('usage: items.cjs <mchyper-blood>')
  versions.forEach(correctProtocol)
  const dir = mkdtempSync(join(tmpdir(), 'refract-items-'))
  const world = seed(dir)
  const server = spawn(resolve(binary), ['--pack', dir, '--world', world, '--write-world', '--host', '127.0.0.1', '--port', '0', '--rcon-port', '0', '--rcon-password', 'local-refract-test', '--radius', '2', '--mobs', '0', '--max-players', '80'], { cwd: dir, stdio: ['ignore', 'pipe', 'inherit'] })
  const exited = once(server, 'exit')
  try {
    const [port, rconPort] = await new Promise((resolve, reject) => {
      let out = ''
      server.stdout.on('data', chunk => {
        out += chunk
        const ready = /READY .*?\bport=(\d+) rcon_port=(\d+)/.exec(out)
        if (ready) resolve([Number(ready[1]), Number(ready[2])])
      })
      server.once('exit', code => reject(new Error(`MC Hyper exited (${code}): ${out}`)))
    })
    const admin = rcon(rconPort, '127.0.0.1', 'local-refract-test')
    await admin.login()
    const results = await Promise.allSettled(versions.map((version, i) => visit(port, version, `i${i}`, admin)))
    admin.socket.destroy()
    server.kill('SIGTERM')
    await exited
    const failed = []
    versions.forEach((version, i) => {
      try {
        if (results[i].status === 'rejected') throw results[i].reason
        const { shown, map, named, draft, signed } = results[i].value
        assert.deepEqual(shown, { name: 'Blade', levels: [3, 5], layers: 2 }, 'what was shown')
        assert.deepEqual([map.itemDamage, map.scale, named], [MAP, 2, MAP], 'the map sent and named by its item')
        assert.deepEqual([...map.data].map(c => c & 255), colors, 'map pixels')
        assert.deepEqual(draft, { pages: DRAFT }, 'the draft shown')
        // Signed pages travel inside item NBT in every release.
        assert.deepEqual(signed, { title: TITLE, author: `i${i}`, pages: PAGES.map(inNbt) }, 'the signed book shown')
        const raw = gunzipSync(readFileSync(join(world, `playerdata/${uuid(`i${i}`)}.dat`)))
        assert.ok(raw.includes(javaBytes('é ß 中 🜁')), 'the saved page as Java writes it')
        const player = nbt.simplify(nbt.parseUncompressed(raw))
        const at = n => player.Inventory.find(e => e.Slot === n)
        const total = id => player.Inventory.filter(e => e.id === id).reduce((sum, e) => sum + e.count, 0)
        assert.deepEqual([total('minecraft:bread'), total('minecraft:emerald')], [6, EMERALDS - 1], 'the trade as saved')
        const stick = player.Inventory.find(e => e.id === 'minecraft:stick')
        assert.equal(JSON.parse(stick?.components?.['minecraft:custom_name'] ?? 'null'), NAME, 'the named stick as saved')
        for (const n of [0, 1]) {
          assert.equal(at(n)?.id, 'minecraft:written_book', `slot ${n}`)
          const content = at(n).components['minecraft:written_book_content']
          assert.equal(content.title.raw, TITLE, `slot ${n} title`)
          assert.equal(content.author, `i${i}`, `slot ${n} author`)
          assert.deepEqual(content.pages.map(p => JSON.parse(p.raw)), PAGES.map(inNbt), `slot ${n} pages`)
        }
        assert.deepEqual(at(1).components, at(0).components, 'the copy is the same book')
        const lost = []
        ITEMS.forEach(([id], n) => {
          const original = at(ORIGINAL + n)
          const copied = at(COPY + n)
          try {
            assert.deepEqual({ id: copied?.id, components: copied?.components }, { id: original.id, components: original.components })
          } catch {
            lost.push(`${id}: ${JSON.stringify(copied?.components ?? copied ?? null)}`)
          }
        })
        assert.equal(lost.join('; '), '', `copies that differ: ${lost.join('; ')}`)
        console.log(`${version}: ${ITEMS.length} items and a book shown, written and copied whole; traded and named`)
      } catch (error) {
        failed.push(version)
        console.log(`${version}: FAILED ${String(error.message).slice(0, 900)}`)
      }
    })
    console.log(`${versions.length - failed.length}/${versions.length} releases`)
    assert.deepEqual(failed, [])
  } finally {
    server.kill('SIGTERM')
    await exited
    rmSync(dir, { recursive: true, force: true })
  }
}

main().catch(error => { console.error(error.message); process.exitCode = 1 })
