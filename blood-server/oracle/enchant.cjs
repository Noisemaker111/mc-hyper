// Enchanting table oracle: clients with the same enchantment seeds put every enchantable item into
// tables with 0 to 15 bookshelves on stock Mojang and on MC Hyper. All ten numbers the window
// shows, and what the top offer then puts on the item, must be equal.
//   node enchant.cjs <server-1.21.1.jar> <mchyper-blood binary>
// Needs `bun install` in ../../blood-refract/e2e.
const { mkdirSync, mkdtempSync, rmSync, writeFileSync } = require('node:fs')
const { tmpdir } = require('node:os')
const { join } = require('node:path')
const { createHash } = require('node:crypto')
const { gzipSync } = require('node:zlib')
const { createRequire } = require('node:module')
const { data, rcon, start, bot, calm, stop } = require('./harness.cjs')
const nbt = createRequire(join(__dirname, '../../blood-refract/e2e/package.json'))('prismarine-nbt')

const [jar, binary] = process.argv.slice(2)
if (!jar || !binary) throw new Error('usage: enchant.cjs <server-1.21.1.jar> <mchyper-blood>')
const SEEDS = [1, -1, 123456789, -987654321, 2147483647, -2147483648, 8675309, 42424242]
const BOTS = SEEDS.length
const EMPTY = { itemCount: 0 }
const id = name => data.itemsByName[name].id
const ITEMS = [...data.itemsArray.filter(item => item.enchantCategories?.length).map(item => item.name), 'stick', 'stone']
const SHELVES = [0, 3, 8, 15]
// The ring two blocks out from the table, at its height and one above.
const RING = []
for (let dy = 0; dy <= 1; dy++) {
  for (let dx = -2; dx <= 2; dx++) for (let dz = -2; dz <= 2; dz++) if (Math.abs(dx) === 2 || Math.abs(dz) === 2) RING.push([dx, dy, dz])
}
const stack = (item, count) => ({ itemCount: count, itemId: id(item), addedComponentCount: 0, removedComponentCount: 0, components: [], removeComponents: [] })

function offlineUuid (name) {
  const hash = createHash('md5').update(`OfflinePlayer:${name}`).digest()
  hash[6] = (hash[6] & 0x0f) | 0x30
  hash[8] = (hash[8] & 0x3f) | 0x80
  return hash.toString('hex').replace(/^(.{8})(.{4})(.{4})(.{4})/, '$1-$2-$3-$4-')
}

function watch (b) {
  const state = { window: null, slots: [], data: [] }
  b.client.on('open_window', p => { state.window = { id: p.windowId }; state.slots = []; state.data = [] })
  b.client.on('window_items', p => { if (state.window?.id === p.windowId) { state.slots = [...p.items]; state.stateId = p.stateId } })
  b.client.on('set_slot', p => { if (state.window?.id === p.windowId) { state.slots[p.slot] = p.item; state.stateId = p.stateId } })
  b.client.on('craft_progress_bar', p => { if (state.window?.id === p.windowId) state.data[p.property] = p.value })
  return state
}

async function open (b, admin, state, item) {
  const [x, y, z] = b.home
  await admin.run(`clear ${b.name}`)
  state.window = null
  const hotbar = [stack(item, 1), stack('lapis_lazuli', 3)]
  for (let i = 0; i < 9; i++) b.client.write('set_creative_slot', { slot: 36 + i, item: hotbar[i] ?? EMPTY })
  b.client.write('held_item_slot', { slotId: 8 })
  await b.click({ x, y, z: z + 3 }, 1, false)
  await b.sync()
  if (!state.window) throw new Error(`${b.name}: no enchanting window`)
}

async function press (b, state, slot) {
  b.client.write('window_click', { windowId: state.window.id, stateId: state.stateId ?? 0, slot, mouseButton: 0, mode: 1, changedSlots: [], cursorItem: EMPTY })
  await b.sync()
  await b.sync()
}

const shown = item => !item?.itemCount ? '' : `${data.items[item.itemId].name}x${item.itemCount} ` +
  (item.components ?? []).flatMap(c => c.type.endsWith('enchantments') ? c.data.enchantments.map(e => `${c.type}:${e.id}=${e.level}`) : []).sort().join(',')

async function shelves (b, admin, count) {
  const [x, y, z] = b.home
  const at = [x, y, z + 3]
  await admin.run(`fill ${at[0] - 2} ${at[1]} ${at[2] - 2} ${at[0] + 2} ${at[1] + 1} ${at[2] + 2} air`)
  await admin.run(`fill ${at[0] - 2} ${at[1] - 1} ${at[2] - 2} ${at[0] + 2} ${at[1] - 1} ${at[2] + 2} stone`)
  await admin.run(`setblock ${at[0]} ${at[1]} ${at[2]} enchanting_table`)
  for (const [dx, dy, dz] of RING.slice(0, count)) await admin.run(`setblock ${at[0] + dx} ${at[1] + dy} ${at[2] + dz} bookshelf`)
}

async function answers (artifact, seeds) {
  const dir = mkdtempSync(join(tmpdir(), 'enchant-'))
  const extra = []
  // Both servers' players start from the same saved seeds.
  mkdirSync(join(dir, 'world/playerdata'), { recursive: true })
  for (let i = 0; i < BOTS; i++) {
    const tag = nbt.comp({ DataVersion: nbt.int(3955), XpSeed: nbt.int(seeds[i]), playerGameType: nbt.int(1) })
    writeFileSync(join(dir, `world/playerdata/${offlineUuid(`oracle${i}`)}.dat`), gzipSync(nbt.writeUncompressed({ name: '', ...tag }, 'big')))
  }
  if (!artifact.endsWith('.jar')) { writeFileSync(join(dir, 'server.properties'), 'level-name=world\nonline-mode=false\nenable-rcon=false\n'); writeFileSync(join(dir, 'eula.txt'), 'eula=true\n'); extra.push('--pack', dir, '--write-world') }
  let server, admin
  const bots = []
  try {
    server = await start(artifact, dir, extra)
    admin = rcon(server.rport)
    await admin.login()
    await calm(admin)
    for (let i = 0; i < BOTS; i++) bots.push(await bot(i, server.port, admin, server.stock))
    const out = new Map()
    await Promise.all(bots.map(async (b, index) => {
      const state = watch(b)
      await b.tp()
      if (server.stock) {
        const said = await admin.run(`data get entity ${b.name} XpSeed`)
        if (!said.endsWith(`: ${seeds[index]}`)) throw new Error(`stock did not load the seed: ${said}`)
      }
      for (const count of SHELVES) {
        await shelves(b, admin, count)
        for (const item of ITEMS) {
          await open(b, admin, state, item)
          await press(b, state, 29)
          out.set(`${b.name} ${count} shelves ${item}`, `${shown(state.slots[0])} [${state.data.join(' ')}]`)
          b.client.write('close_window', { windowId: state.window.id })
          await b.sync()
        }
      }
      // One paid enchant each: the seed changes with it, so it comes last.
      const item = ['diamond_sword', 'book', 'iron_pickaxe', 'bow', 'netherite_chestplate', 'trident', 'fishing_rod', 'golden_boots'][index]
      await open(b, admin, state, item)
      await admin.run(`gamemode survival ${b.name}`)
      await press(b, state, 29)
      await press(b, state, 30)
      await admin.run(`xp set ${b.name} 40 levels`)
      b.client.write('enchant_item', { windowId: state.window.id, enchantment: 2 })
      await b.sync()
      await b.sync()
      out.set(`${b.name} enchants ${item}`, `${shown(state.slots[0])} lapis ${shown(state.slots[1])}`)
      b.client.write('close_window', { windowId: state.window.id })
    }))
    return out
  } finally {
    await stop(server, admin, bots)
    rmSync(dir, { recursive: true, force: true })
  }
}

async function main () {
  const stock = await answers(jar, SEEDS)
  const ours = await answers(binary, SEEDS)
  const differ = [...stock].filter(([name, want]) => ours.get(name) !== want)
  console.log(differ.slice(0, Number(process.env.SHOW ?? 20)).map(([name, want]) => `${name}\n  stock ${want}\n  ours  ${ours.get(name)}`).join('\n'))
  console.log([...stock].filter(([name]) => name.includes('enchants')).map(([name, want]) => `${name}: ${want}`).join('\n'))
  console.log(`${stock.size - differ.length}/${stock.size} enchanting cases match stock (seeds ${SEEDS.join(', ')})`)
  if (differ.length) process.exitCode = 1
}

main().catch(error => { console.error(error); process.exitCode = 1 })
