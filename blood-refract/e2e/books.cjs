// A client of each release on MC Hyper's one port writes a book and quill, signs it, opens it and
// copies the signed stack to another slot as creative mode does. Each must be shown its own words in
// its release's form, and the player the server saves must hold both books with exactly those words.
//   node books.cjs <mchyper-blood binary>    (REFRACT_VERSIONS=1.8.9,26.4.1 narrows the run)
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

const binary = process.argv[2]
const versions = process.env.REFRACT_VERSIONS?.split(',') ?? ['1.8.9', '1.9', '1.9.2', '1.9.4', '1.10.2', '1.11', '1.11.2', '1.12', '1.12.1', '1.12.2', '1.13', '1.13.1', '1.13.2', '1.14', '1.14.1', '1.14.3', '1.14.4', '1.15', '1.15.1', '1.15.2', '1.16', '1.16.1', '1.16.2', '1.16.3', '1.16.5', '1.17', '1.17.1', '1.18.1', '1.18.2', '1.19', '1.19.2', '1.19.3', '1.19.4', '1.20.1', '1.20.2', '1.20.4', '1.20.6', '1.21.1', '1.21.3', '1.21.4', '1.21.5', '1.21.6', '1.21.8', '1.21.9', '1.21.11', '26.1', '26.2', '26.3', '26.4', '26.4.1']

const DRAFT = ['Draft\nline two', 'quotes " and \\ backslash']
const PAGES = ['Once upon a time\nthe end', 'quotes " and \\ backslash', 'é ß 中 🜁', '{"text":"just words"}', '']
const TITLE = 'A Tale 中'

const protocol = v => mcData(v).version.version
const numeric = v => protocol(v) <= 340
const componentSlots = v => protocol(v) >= 766
const save = (path, value) => writeFileSync(path, gzipSync(nbt.writeUncompressed({ type: 'compound', name: '', value })))
const str = value => ({ type: 'string', value })
const list = values => ({ type: 'list', value: { type: 'string', value: values } })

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
  const held = { Slot: { type: 'byte', value: 0 }, id: str('minecraft:writable_book'), count: { type: 'int', value: 1 } }
  versions.forEach((_, i) => save(join(world, `playerdata/${uuid(`b${i}`)}.dat`), { DataVersion: { type: 'int', value: 3955 }, Inventory: { type: 'list', value: { type: 'compound', value: [held] } } }))
  return world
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
    const tag = title === undefined ? { pages: list(pages) } : { pages: list(pages), title: str(title), author: str('someone else') }
    client.write('custom_payload', { channel: title === undefined ? 'MC|BEdit' : 'MC|BSign', data: slotBytes(title === undefined ? 386 : 387, tag) })
  } else if (protocol(version) < 756) {
    const id = mcData(version).itemsByName.writable_book.id
    const tag = { type: 'compound', name: '', value: title === undefined ? { pages: list(pages) } : { pages: list(pages), title: str(title) } }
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
function untrusted (version, item) {
  if (protocol(version) < 770) return item
  const varint = n => { const out = []; do { out.push((n & 127) | (n > 127 ? 128 : 0)); n >>>= 7 } while (n); return Buffer.from(out) }
  const string = s => Buffer.concat([varint(Buffer.byteLength(s)), Buffer.from(s)])
  const content = item.components.find(c => c.type === 'written_book_content').data
  // An NBT string tag; Java writes a character past U+FFFF as two surrogates.
  // The received page is already mangled by the reader above, so the page's own words are sent.
  const tag = s => {
    const bytes = javaBytes(s)
    const head = Buffer.from([8, bytes.length >> 8, bytes.length & 255])
    return Buffer.concat([head, bytes])
  }
  const data = Buffer.concat([string(content.rawTitle), Buffer.from([0]), string(content.author), varint(content.generation), varint(content.pages.length),
    ...PAGES.flatMap(p => [tag(p), Buffer.from([0])]), Buffer.from([content.resolved ? 1 : 0])])
  return { ...item, addedComponentCount: 1, components: [{ type: 'written_book_content', data }] }
}

function visit (port, version, username) {
  return new Promise((resolve, reject) => {
    const client = createClient({ host: '127.0.0.1', port, version, username, auth: 'offline', hideErrors: true })
    dumpPackets(client, version)
    let slot
    let opened = false
    let changed = () => {}
    const fail = why => { clearTimeout(timer); client.end(); reject(new Error(`${version}: ${why}; holding ${JSON.stringify(held(version, slot))}`)) }
    let step = 'joining'
    const timer = setTimeout(() => fail(`timed out ${step}`), 30000)
    const until = (what, test) => new Promise(resolve => {
      step = what
      changed = () => { if (test()) { changed = () => {}; resolve() } }
      changed()
    })
    client.on('error', error => { if (error.name !== 'PartialReadError') fail(String(error.message).slice(0, 300)) })
    client.on('kick_disconnect', p => fail(`kicked ${JSON.stringify(p).slice(0, 200)}`))
    client.on('window_items', p => { if (p.windowId === 0) { slot = p.items[36]; changed() } })
    client.on('set_slot', p => { if (p.windowId === 0 && p.slot === 36) { slot = p.item; changed() } })
    client.on('open_book', () => { opened = true; changed() })
    client.on('custom_payload', p => { if (p.channel === 'MC|BOpen' || p.channel === 'minecraft:book_open') { opened = true; changed() } })
    let placed = false
    client.on('position', () => { placed = true; changed() })
    ;(async () => {
      await until('joining', () => placed && slot)
      client.write('held_item_slot', { slotId: 0 })
      edit(client, version, DRAFT)
      await until('writing', () => held(version, slot).pages?.length === DRAFT.length)
      const draft = held(version, slot)
      edit(client, version, PAGES, TITLE)
      await until('signing', () => held(version, slot).title !== undefined)
      const signed = held(version, slot)
      use(client, version, slot)
      await until('opening', () => opened)
      client.write('set_creative_slot', { slot: 37, item: untrusted(version, slot) })
      // The keep-alive round trip that follows puts the write behind us.
      step = 'copying'
      client.once('keep_alive', () => { clearTimeout(timer); client.end(); resolve({ draft, signed }) })
    })().catch(error => fail(error.message))
  })
}

async function main () {
  if (!binary) throw new Error('usage: books.cjs <mchyper-blood>')
  versions.forEach(correctProtocol)
  const dir = mkdtempSync(join(tmpdir(), 'refract-books-'))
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
    const results = await Promise.allSettled(versions.map((version, i) => visit(port, version, `b${i}`)))
    server.kill('SIGTERM')
    await exited
    const failed = []
    versions.forEach((version, i) => {
      try {
        if (results[i].status === 'rejected') throw results[i].reason
        const { draft, signed } = results[i].value
        assert.deepEqual(draft, { pages: DRAFT }, 'the draft shown')
        // Signed pages travel inside item NBT in every release.
        assert.deepEqual(signed, { title: TITLE, author: `b${i}`, pages: PAGES.map(inNbt) }, 'the signed book shown')
        const raw = gunzipSync(readFileSync(join(world, `playerdata/${uuid(`b${i}`)}.dat`)))
        assert.ok(raw.includes(javaBytes('é ß 中 🜁')), 'the saved page as Java writes it')
        const player = nbt.simplify(nbt.parseUncompressed(raw))
        for (const at of [0, 1]) {
          const entry = player.Inventory.find(e => e.Slot === at)
          assert.equal(entry?.id, 'minecraft:written_book', `slot ${at}`)
          const content = entry.components['minecraft:written_book_content']
          assert.equal(content.title.raw, TITLE, `slot ${at} title`)
          assert.equal(content.author, `b${i}`, `slot ${at} author`)
          assert.deepEqual(content.pages.map(p => JSON.parse(p.raw)), PAGES.map(inNbt), `slot ${at} pages`)
        }
        assert.deepEqual(player.Inventory.find(e => e.Slot === 1).components, player.Inventory.find(e => e.Slot === 0).components, 'the copy is the same book')
        console.log(`${version}: written, signed, opened, copied and saved`)
      } catch (error) {
        failed.push(version)
        console.log(`${version}: FAILED ${String(error.message).slice(0, 700)}`)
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
