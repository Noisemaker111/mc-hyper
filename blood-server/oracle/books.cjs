// Book oracle: stock Mojang and MC Hyper are given the same edits, signings and copies, then each
// serves the other's saved player. Every stack sent back and every saved component must be equal.
//   node books.cjs <server-1.21.1.jar> <mchyper-blood binary>
const assert = require('node:assert/strict')
const { mkdtempSync, readFileSync, readdirSync, rmSync } = require('node:fs')
const { createRequire } = require('node:module')
const { tmpdir } = require('node:os')
const { join } = require('node:path')
const { gunzipSync } = require('node:zlib')
const { data, rcon, start, bot, calm, stop } = require('./harness.cjs')
const nbt = createRequire(join(__dirname, '../../blood-refract/e2e/package.json'))('prismarine-nbt')

const [jar, binary] = process.argv.slice(2)
if (!jar || !binary) throw new Error('usage: books.cjs <server-1.21.1.jar> <mchyper-blood>')
const EMPTY = { itemCount: 0 }
const id = name => data.itemsByName[name].id
const plain = (name, count = 1) => ({ itemCount: count, itemId: id(name), addedComponentCount: 0, removedComponentCount: 0, components: [], removeComponents: [] })

const PAGES = ['First page\nsecond line', 'quotes " and \\ backslash', '', 'é ß 中 🜁', '{"text":"not a component"}', 'x'.repeat(1024)]
// Each edit is sent for the hotbar slot it names, holding a fresh book and quill.
const EDITS = [
  { pages: PAGES },
  { pages: [] },
  { pages: Array.from({ length: 101 }, (_, i) => `page ${i}`) },
  { pages: PAGES, title: 'A Tale' },
  { pages: [], title: '' },
  { pages: ['one'], title: 'Ünïcode 中 title 🜁' },
  { pages: Array.from({ length: 100 }, () => 'long book'), title: 'x'.repeat(32) }
]

const shown = item => item?.itemCount
  ? `${data.items[item.itemId].name}x${item.itemCount}${(item.components ?? []).filter(c => c.type.includes('book')).map(c => ` ${c.type}=${JSON.stringify(c.data)}`).join('')}`
  : ''

// The saved inventory's book stacks, by slot, without the key order.
function saved (dir) {
  const at = join(dir, 'world/playerdata')
  const file = readdirSync(at).find(f => f.endsWith('.dat'))
  const root = nbt.simplify(nbt.parseUncompressed(gunzipSync(readFileSync(join(at, file)))))
  const sorted = v => Array.isArray(v) ? v.map(sorted) : v && typeof v === 'object' ? Object.fromEntries(Object.keys(v).sort().map(k => [k, sorted(v[k])])) : v
  return (root.Inventory ?? []).filter(s => s.id.includes('book')).map(s => sorted(s)).sort((a, b) => a.Slot - b.Slot)
}

async function session (artifact, dir, script) {
  console.log(`-- ${artifact.endsWith(".jar") ? "stock" : "MC Hyper"}`)
  let server, admin
  const bots = []
  try {
    server = await start(artifact, dir, ['--pack', dir])
    admin = rcon(server.rport)
    await admin.login()
    if (server.stock) await calm(admin)
    // The first window_items is the join's: what the saved player holds.
    let joined
    const inventory = []
    const tap = client => client.on('window_items', p => { if (p.windowId === 0 && !joined) joined = p.items.map(shown) })
    const b = await bot(0, server.port, admin, server.stock, tap)
    bots.push(b)
    const out = await script(b, admin, server, inventory)
    await new Promise(resolve => setTimeout(resolve, 0))
    if (server.stock) await admin.run('save-all flush')
    const gone = new Promise(resolve => b.client.once('end', resolve))
    b.client.end()
    await gone
    // A command round trip after the leave: the player file is written by then.
    await admin.run('list')
    if (server.stock) await admin.run('save-all flush')
    return { out, joined }
  } finally {
    await stop(server, admin, [])
  }
}

async function write (b, admin) {
  const client = b.client
  let window = 0
  let slots = []
  let stateId = 0
  let opened = 0
  client.on('open_window', p => { window = p.windowId; slots = [] })
  client.on('window_items', p => { if (p.windowId === window) { slots = [...p.items]; stateId = p.stateId } })
  client.on('set_slot', p => { if (p.windowId === window) { slots[p.slot] = p.item; stateId = p.stateId } })
  client.on('open_book', () => { opened++ })
  // Resolves once the stacks above satisfy `test`; registered after the handlers that fill them.
  const stacks = test => new Promise((resolve, reject) => {
    if (test()) return resolve()
    const timer = setTimeout(() => reject(new Error(`no stack change in 20 s for ${test}`)), 20000)
    const check = () => {
      if (!test()) return
      clearTimeout(timer)
      client.off('set_slot', check)
      client.off('window_items', check)
      resolve()
    }
    client.on('set_slot', check)
    client.on('window_items', check)
  })
  await b.tp()
  await admin.run(`clear ${b.name}`)
  await b.sync()
  const out = []
  for (const [n, edit] of EDITS.entries()) {
    client.write('set_creative_slot', { slot: 36, item: plain('writable_book') })
    client.write('held_item_slot', { slotId: 0 })
    await b.sync()
    client.write('edit_book', { hand: 0, pages: edit.pages, title: edit.title })
    // Stock filters the text off its main thread, so the change arrives on a later tick. No pages
    // and no title leaves the book as it was.
    if (edit.pages.length || edit.title !== undefined) await stacks(() => shown(slots[36]) !== 'writable_bookx1')
    await b.sync()
    out.push(`edit ${n}: ${shown(slots[36])}`)
    const before = opened
    client.write('use_item', { hand: 0, sequence: 100 + n, rotation: { x: 0, y: 0 } })
    await b.sync()
    out.push(`use ${n}: ${opened - before} open_book`)
    client.write('set_creative_slot', { slot: 36, item: EMPTY })
  }
  // Copies at a crafting table: an original, a copy of it, and a copy of that copy.
  const [x, y, z] = b.home
  const at = { x: x + 2, y, z }
  await admin.run(`setblock ${at.x} ${at.y - 1} ${at.z} stone`)
  await admin.run(`setblock ${at.x} ${at.y} ${at.z} crafting_table`)
  client.write('set_creative_slot', { slot: 36, item: plain('writable_book') })
  client.write('held_item_slot', { slotId: 0 })
  await b.sync()
  client.write('edit_book', { hand: 0, pages: ['copy me'], title: 'Original' })

  await stacks(() => shown(slots[36]).startsWith('written_book'))
  for (let i = 1; i <= 6; i++) client.write('set_creative_slot', { slot: 36 + i, item: plain('writable_book') })
  client.write('held_item_slot', { slotId: 8 })
  await b.sync()
  await b.click(at, 4, false)
  await b.sync()
  assert.notEqual(window, 0, 'the crafting table opened')
  const press = async slot => {
    client.write('window_click', { windowId: window, stateId, slot, mouseButton: 0, mode: 1, changedSlots: [], cursorItem: EMPTY })
    await b.sync()
  }
  const holding = () => slots.slice(10).map((s, i) => shown(s) && `${i + 10}:${shown(s).split(" ")[0]}`).filter(Boolean)
  const find = name => 10 + slots.slice(10).findIndex(s => shown(s).includes(name))
  // Twice from the original, then once from a copy (generation 1), then try a copy of a copy.
  for (const [n, source] of ['"generation":0', '"generation":1', '"generation":2'].entries()) {
    await press(find(source))
    await press(find('writable_bookx1'))
    await press(find('writable_bookx1'))
    out.push(`copy ${n} preview: ${shown(slots[0]) || 'nothing'}`)
    await press(0)
    out.push(`copy ${n} taken: ${slots.slice(0, 10).map(shown).join('|')} holding ${holding()}`)
    for (let slot = 1; slot < 10; slot++) if (slots[slot]?.itemCount) await press(slot)
  }
  client.write('close_window', { windowId: window })
  window = 0
  await b.sync()
  return out
}

async function main () {
  const stockDir = mkdtempSync(join(tmpdir(), 'books-stock-'))
  const oursDir = mkdtempSync(join(tmpdir(), 'books-ours-'))
  try {
    const stock = await session(jar, stockDir, write)
    const stockSaved = saved(stockDir)
    // MC Hyper reads what stock saved, and saves it again.
    const read = await session(binary, stockDir, async (b, admin) => { await b.sync(); return [] })
    const resaved = saved(stockDir)
    // Stock reads what MC Hyper saved.
    const back = await session(jar, stockDir, async (b, admin) => { await b.sync(); return [] })
    // The same session on MC Hyper alone, over the world stock generated.
    rmSync(join(stockDir, 'world/playerdata'), { recursive: true, force: true })
    rmSync(oursDir, { recursive: true, force: true })
    require('node:fs').cpSync(stockDir, oursDir, { recursive: true })
    const ours = await session(binary, oursDir, write)
    const oursSaved = saved(oursDir)

    let same = 0
    stock.out.forEach((line, i) => {
      if (line === ours.out[i]) same++
      else console.log(`stock ${line.slice(0, 400)}\nours  ${String(ours.out[i]).slice(0, 400)}`)
    })
    console.log(`${same}/${stock.out.length} edit, use and copy results match stock; ${stockSaved.length} saved book stacks: ` +
      `ours ${oursSaved.length}; MC Hyper shows stock's save as ${read.joined.filter(Boolean).length} stacks, stock reads MC Hyper's as ${back.joined.filter(Boolean).length}`)
    assert.equal(same, stock.out.length)
    assert.ok(stockSaved.length > 3, 'stock saved books')
    assert.deepEqual(oursSaved, stockSaved, 'saved components')
    assert.deepEqual(read.joined, back.joined, 'stock and MC Hyper show one save alike')
    assert.deepEqual(resaved, stockSaved, 'MC Hyper keeps what stock saved')
  } finally {
    rmSync(stockDir, { recursive: true, force: true })
    rmSync(oursDir, { recursive: true, force: true })
  }
}

main().then(() => process.exit(0), e => { console.error(e); process.exit(1) })
