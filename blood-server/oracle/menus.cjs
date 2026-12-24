// Window oracle: the same real 1.21.1 clients open every block window, craft every recipe, press
// every stonecutter button and shift-click probe items on stock Mojang and on MC Hyper, and every
// slot the two send back must be equal.
//   node menus.cjs <server-1.21.1.jar> <mchyper-blood binary>
// Reads Mojang's recipe files from blood-refract/gen/stock.ts's cache. Needs `bun install` in
// ../../blood-refract/e2e.
const { mkdtempSync, readFileSync, readdirSync, rmSync } = require('node:fs')
const { homedir, tmpdir } = require('node:os')
const { join } = require('node:path')
const { data, rcon, start, bot, calm, stop } = require('./harness.cjs')

const [jar, binary] = process.argv.slice(2)
if (!jar || !binary) throw new Error('usage: menus.cjs <server-1.21.1.jar> <mchyper-blood>')
const stockData = join(process.env.REFRACT_CACHE ?? join(homedir(), '.cache/mchyper-refract'), '1.21.1/vanilla/data/minecraft')
const BOTS = Number(process.env.BOTS ?? 8)
const EMPTY = { itemCount: 0 }
const json = path => JSON.parse(readFileSync(path, 'utf8'))
const id = name => data.itemsByName[name.replace('minecraft:', '')].id
const tags = new Map()
const tag = name => {
  if (!tags.has(name)) {
    tags.set(name, json(join(stockData, `tags/item/${name.replace('minecraft:', '')}.json`)).values
      .flatMap(v => v.startsWith('#') ? tag(v.slice(1)) : [id(v)]))
  }
  return tags.get(name)
}
const choices = v => Array.isArray(v) ? v.flatMap(choices) : v.item ? [id(v.item)] : tag(v.tag)
const recipes = readdirSync(join(stockData, 'recipe')).sort().map(f => ({ name: f.slice(0, -5), ...json(join(stockData, 'recipe', f)) }))

// ---- what is asked ----------------------------------------------------------------
// Each case: a name, blocks to set beside the bot, hotbar stacks, and clicks in the window.
const BLOCKS = ['crafting_table', 'furnace', 'blast_furnace', 'smoker', 'chest', 'trapped_chest', 'barrel', 'white_shulker_box', 'ender_chest',
  'hopper', 'dispenser', 'dropper', 'brewing_stand', 'anvil', 'stonecutter', 'smithing_table', 'grindstone', 'cartography_table', 'loom', 'beacon', 'crafter']
const SHIFT_INTO = ['furnace', 'blast_furnace', 'smoker', 'chest', 'barrel', 'white_shulker_box', 'hopper', 'brewing_stand', 'smithing_table', 'grindstone', 'cartography_table', 'loom', 'beacon', 'stonecutter', 'trapped_chest', 'dispenser', 'dropper', 'crafter', 'crafting_table', 'anvil']
const PROBES = ['coal', 'charcoal', 'raw_iron', 'iron_ore', 'cobblestone', 'sand', 'oak_log', 'beef', 'stick', 'lava_bucket', 'bucket', 'diamond', 'iron_ingot',
  'netherite_ingot', 'emerald', 'blue_dye', 'white_banner', 'creeper_banner_pattern', 'paper', 'map', 'filled_map', 'glass_pane', 'blaze_powder', 'glass_bottle',
  'nether_wart', 'netherite_upgrade_smithing_template', 'coast_armor_trim_smithing_template', 'diamond_sword', 'iron_pickaxe', 'white_shulker_box', 'ender_pearl', 'egg']

function cases () {
  const out = []
  for (const block of BLOCKS) out.push({ name: `open ${block}`, block })
  for (const [block, above] of [['chest', 'stone'], ['chest', 'glass'], ['chest', 'oak_slab'], ['trapped_chest', 'stone'], ['ender_chest', 'stone'], ['barrel', 'stone'], ['white_shulker_box', 'stone'], ['white_shulker_box', 'oak_slab']]) {
    out.push({ name: `open ${block} under ${above}`, block, above })
  }
  for (const [a, b] of [['left', 'north'], ['right', 'north'], ['left', 'east'], ['right', 'west']]) {
    out.push({ name: `double chest ${a} ${b}`, block: `chest[type=${a},facing=${b}]`, partner: [a, b], hotbar: [[id('diamond'), 3]], clicks: [['shift', 0]] })
  }
  for (const block of SHIFT_INTO) {
    for (const probe of PROBES) out.push({ name: `shift ${probe} into ${block}`, block, hotbar: [[id(probe), probe.match(/bucket|sword|pickaxe|shulker|pattern/) ? 1 : 5]], clicks: [['shift', 0]] })
  }
  // Every crafting recipe, with the first and the last item of each ingredient.
  for (const r of recipes) {
    if (r.type !== 'minecraft:crafting_shaped' && r.type !== 'minecraft:crafting_shapeless') continue
    for (const [pick, label] of [[list => list[0], 'first'], [list => list.at(-1), 'last']]) {
      const cells = []
      if (r.type === 'minecraft:crafting_shapeless') r.ingredients.forEach((v, i) => { cells[i] = pick(choices(v)) })
      else r.pattern.forEach((row, y) => [...row].forEach((c, x) => { if (c !== ' ') cells[y * 3 + x] = pick(choices(r.key[c])) }))
      out.push({ name: `craft ${r.name} ${label}`, block: 'crafting_table', grid: cells })
    }
  }
  // Every stonecutter button.
  const inputs = new Map()
  for (const r of recipes.filter(r => r.type === 'minecraft:stonecutting')) for (const input of choices(r.ingredient)) inputs.set(input, (inputs.get(input) ?? 0) + 1)
  for (const [input, count] of inputs) {
    for (let button = 0; button <= count; button++) out.push({ name: `cut ${data.items[input].name} button ${button}`, block: 'stonecutter', hotbar: [[input, 2]], clicks: [['shift', 0], ['button', button], ['shift', 1]] })
  }
  for (const r of recipes.filter(r => r.type === 'minecraft:smithing_transform')) {
    out.push({ name: `smith ${r.name}`, block: 'smithing_table', hotbar: [r.template, r.base, r.addition].map(v => [choices(v)[0], 1]), clicks: [['shift', 0], ['shift', 1], ['shift', 2], ['shift', 3]] })
  }
  // Real smelts: the input and fuel go in, and the result is waited for.
  for (const [block, input, fuel] of [['furnace', 'raw_iron', 'coal'], ['furnace', 'cobblestone', 'oak_planks'], ['furnace', 'sand', 'lava_bucket'], ['furnace', 'oak_log', 'stick'], ['blast_furnace', 'raw_gold', 'charcoal'], ['smoker', 'beef', 'coal']]) {
    const count = fuel === 'stick' ? 2 : 1
    out.push({ name: `smelt ${input} with ${fuel} in ${block}`, block, hotbar: [[id(input), 1], [id(fuel), count]], clicks: [['shift', 0], ['shift', 1]], until: 2 })
  }
  out.push({ name: 'grind two pickaxes', block: 'grindstone', hotbar: [[id('iron_pickaxe'), 1], [id('iron_pickaxe'), 1]], clicks: [['shift', 0], ['shift', 1]] })
  out.push({ name: 'shulker refuses shulker', block: 'white_shulker_box', hotbar: [[id('red_shulker_box'), 1]], clicks: [['left', 'hotbar', 0], ['left', 'menu', 0]] })
  out.push({ name: 'split and gather', block: 'chest', hotbar: [[id('stone'), 33]], clicks: [['right', 'hotbar', 0], ['left', 'menu', 3], ['right', 'hotbar', 0], ['right', 'menu', 4], ['left', 'menu', 5], ['left', 'menu', 4], ['double', 'menu', 4]] })
  out.push({ name: 'number key swap', block: 'barrel', hotbar: [[id('stone'), 2], [id('dirt'), 7]], clicks: [['shift', 0], ['key', 'menu', 0, 1]] })
  return out
}

// ---- one client working through cases ------------------------------------------------
function watch (b) {
  const state = { window: null, slots: [], opened: 0 }
  const put = (slot, item) => { state.slots[slot] = item }
  b.client.on('open_window', p => { state.window = { id: p.windowId, type: p.inventoryType }; state.slots = []; state.opened++ })
  b.client.on('window_items', p => { if (state.window?.id === p.windowId) { state.slots = [...p.items]; state.stateId = p.stateId } })
  b.client.on('set_slot', p => { if (state.window?.id === p.windowId) { put(p.slot, p.item); state.stateId = p.stateId } })
  return state
}
const stack = ([item, count]) => ({ itemCount: count, itemId: item, addedComponentCount: 0, removedComponentCount: 0, components: [], removeComponents: [] })
const shown = item => item?.itemCount ? `${data.items[item.itemId].name}x${item.itemCount}` : ''

async function run (b, admin, state, c) {
  const [x, y, z] = b.home
  await admin.run(`fill ${x + 1} ${y} ${z - 1} ${x + 3} ${y + 1} ${z + 1} air`)
  await admin.run(`clear ${b.name}`)
  const at = { x: x + 2, y, z }
  const block = c.block.includes('shulker') ? `${c.block}[facing=up]` : c.block
  // A floor, or an anvil falls.
  await admin.run(`setblock ${at.x} ${at.y - 1} ${at.z} stone`)
  await admin.run(`setblock ${at.x} ${at.y} ${at.z} ${block}`)
  if (c.above) await admin.run(`setblock ${at.x} ${at.y + 1} ${at.z} ${c.above === 'oak_slab' ? 'oak_slab[type=bottom]' : c.above}`)
  if (c.partner) {
    const [type, facing] = c.partner
    const clockwise = { north: [1, 0], east: [0, 1], south: [-1, 0], west: [0, -1] }[facing]
    const sign = type === 'left' ? 1 : -1
    const other = `chest[type=${type === 'left' ? 'right' : 'left'},facing=${facing}]`
    await admin.run(`setblock ${at.x + clockwise[0] * sign} ${at.y} ${at.z + clockwise[1] * sign} ${other}`)
  }
  state.window = null
  for (let i = 0; i < 9; i++) b.client.write('set_creative_slot', { slot: 36 + i, item: c.hotbar?.[i] ? stack(c.hotbar[i]) : EMPTY })
  b.client.write('held_item_slot', { slotId: 8 })
  await b.click(at, 4, false)
  await b.sync()
  if (!state.window) return 'no window'
  const size = () => state.slots.length - 36
  const press = async (slot, mouseButton, mode) => {
    b.client.write('window_click', { windowId: state.window.id, stateId: state.stateId ?? 0, slot, mouseButton, mode, changedSlots: [], cursorItem: EMPTY })
  }
  const hot = i => size() + 27 + i
  const where = (kind, i) => kind === 'hotbar' ? hot(i) : i
  if (c.grid) {
    // One stack per distinct item: pick it up, drop one into each of its cells.
    const kinds = [...new Set(c.grid.filter(v => v !== undefined))]
    for (let k = 0; k < kinds.length; k++) {
      const cells = c.grid.flatMap((v, i) => v === kinds[k] ? [i] : [])
      // Buckets and the like hold one, so they go in a cell at a time.
      const per = Math.min(data.items[kinds[k]].stackSize, cells.length)
      for (let from = 0; from < cells.length; from += per) {
        const batch = cells.slice(from, from + per)
        b.client.write('set_creative_slot', { slot: 36, item: stack([kinds[k], batch.length]) })
        await b.sync()
        await press(hot(0), 0, 0)
        for (const cell of batch) await press(cell + 1, 1, 0)
        await b.sync()
      }
    }
  }
  for (const [kind, ...rest] of c.clicks ?? []) {
    // Window snapshots follow each click, so the next one quotes the right state.
    await b.sync()
    if (kind === 'shift') await press(rest[0] === 0 && !c.name.startsWith('cut') ? hot(0) : c.name.startsWith('cut') ? (rest[0] === 0 ? hot(0) : 1) : c.name.startsWith('smith') && rest[0] === 3 ? 3 : hot(rest[0]), 0, 1)
    else if (kind === 'button') b.client.write('enchant_item', { windowId: state.window.id, enchantment: rest[0] })
    else if (kind === 'left') await press(where(rest[0], rest[1]), 0, 0)
    else if (kind === 'right') await press(where(rest[0], rest[1]), 1, 0)
    else if (kind === 'double') await press(where(rest[0], rest[1]), 0, 6)
    else if (kind === 'key') await press(where(rest[0], rest[1]), rest[2], 2)
  }
  if (c.until !== undefined) await b.until(() => state.slots[c.until]?.itemCount > 0)
  await b.sync()
  await b.sync()
  // A grid's ingredients are what was put there; the result is what the server made of them.
  const own = state.slots.slice(0, size()).map(shown)
  const rest = state.slots.slice(size()).map((item, i) => shown(item) && `${i}=${shown(item)}`).filter(Boolean)
  const out = `type ${state.window.type} [${(c.grid ? own.slice(0, 1) : own).join(',')}]${c.grid ? '' : ` inv ${rest.join(',')}`}`
  b.client.write('close_window', { windowId: state.window.id })
  await b.sync()
  return out
}

async function answers (artifact, list) {
  const dir = mkdtempSync(join(tmpdir(), 'menus-'))
  let server, admin
  const bots = []
  try {
    server = await start(artifact, dir)
    admin = rcon(server.rport)
    await admin.login()
    await calm(admin)
    for (let i = 0; i < BOTS; i++) bots.push(await bot(i, server.port, admin, server.stock))
    const out = new Array(list.length)
    let next = 0
    await Promise.all(bots.map(async b => {
      const state = watch(b)
      await b.tp()
      while (next < list.length) {
        const at = next++
        out[at] = await run(b, admin, state, list[at])
        if (process.env.TRACE) console.log(server.stock ? 'stock' : 'ours', list[at].name, out[at])
      }
    }))
    return out
  } finally {
    await stop(server, admin, bots)
    rmSync(dir, { recursive: true, force: true })
  }
}

async function main () {
  const list = cases().filter(c => !process.env.ONLY || c.name.includes(process.env.ONLY))
  const [stock, ours] = await Promise.all([answers(jar, list), answers(binary, list)])
  const groups = new Map()
  const differ = []
  list.forEach((c, i) => {
    const group = c.name.split(' ')[0]
    const [same, all] = groups.get(group) ?? [0, 0]
    groups.set(group, [same + (stock[i] === ours[i]), all + 1])
    if (stock[i] !== ours[i]) differ.push(`${c.name}\n  stock ${stock[i]}\n  ours  ${ours[i]}`)
  })
  console.log(differ.slice(0, Number(process.env.SHOW ?? 30)).join('\n'))
  for (const [group, [same, all]] of groups) console.log(`${group}: ${same}/${all}`)
  console.log(`${list.length - differ.length}/${list.length} window cases match stock`)
  if (differ.length) process.exitCode = 1
}

main().catch(error => { console.error(error); process.exitCode = 1 })
