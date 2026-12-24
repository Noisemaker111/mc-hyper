// Every block window, opened and used by a client of one version through MC Hyper's public socket:
// the client must get its own window type, the slot count that window has, and every stack in the
// slot its screen draws it in.
const assert = require('node:assert/strict')
const { readFileSync } = require('node:fs')
const { homedir } = require('node:os')
const { join } = require('node:path')

const cache = process.env.REFRACT_CACHE ?? join(homedir(), '.cache/mchyper-refract')
const mcData = require('minecraft-data')
const numeric = v => mcData(v).version.version <= 340
// Before 1.14 a window is named, not numbered, and there is no registry report.
const named = v => mcData(v).version.version < 477
const reports = {}
function menuId (version, menu) {
  reports[version] ??= JSON.parse(readFileSync(join(cache, version, 'generated/reports/registries.json'), 'utf8'))
  const entries = reports[version]['minecraft:menu'].entries
  // 1.14 calls the cartography table's window `cartography`.
  return (entries[`minecraft:${menu}`] ?? (menu === 'cartography_table' ? entries['minecraft:cartography'] : undefined))?.protocol_id
}

// block, window, its own slots, [item, count] shift-clicked from the hotbar in turn, then what
// each window slot must hold. `craft` puts the item in the grid by hand; `button` picks a cut.
const WINDOWS = [
  { block: 'crafting_table', menu: 'crafting', size: 10, craft: 'oak_log', expect: { 0: 'oak_planks', 1: 'oak_log' }, old: 'minecraft:crafting_table' },
  { block: 'chest', menu: 'generic_9x3', size: 27, give: [['diamond', 5]], expect: { 0: 'diamond' }, old: 'minecraft:chest' },
  { block: 'barrel', menu: 'generic_9x3', size: 27, give: [['emerald', 3]], expect: { 0: 'emerald' }, old: 'minecraft:chest' },
  { block: 'ender_chest', menu: 'generic_9x3', size: 27, give: [['ender_pearl', 2]], expect: { 0: 'ender_pearl' }, old: 'minecraft:chest' },
  { block: 'white_shulker_box[facing=up]', menu: 'shulker_box', size: 27, give: [['stick', 2]], expect: { 0: 'stick' }, old: 'minecraft:shulker_box' },
  { block: 'hopper', menu: 'hopper', size: 5, give: [['stick', 2]], expect: { 0: 'stick' }, old: 'minecraft:hopper' },
  { block: 'dispenser', menu: 'generic_3x3', size: 9, give: [['stick', 2]], expect: { 0: 'stick' }, old: 'minecraft:dropper' },
  { block: 'crafter', menu: 'crafter_3x3', size: 9, give: [['stick', 2]], expect: { 0: 'stick' }, old: 'minecraft:dropper' },
  { block: 'furnace', menu: 'furnace', size: 3, give: [['raw_iron', 1]], expect: { 0: 'raw_iron' }, old: 'minecraft:furnace' },
  { block: 'blast_furnace', menu: 'blast_furnace', size: 3, give: [['raw_gold', 1]], expect: { 0: 'raw_gold' }, old: 'minecraft:furnace' },
  { block: 'smoker', menu: 'smoker', size: 3, give: [['beef', 1]], expect: { 0: 'beef' }, old: 'minecraft:furnace' },
  { block: 'brewing_stand', menu: 'brewing_stand', size: 5, give: [['nether_wart', 1]], expect: { 3: 'nether_wart' }, old: 'minecraft:brewing_stand' },
  { block: 'anvil', menu: 'anvil', size: 3, give: [['stick', 2]], expect: { 0: 'stick' }, old: 'minecraft:anvil' },
  { block: 'enchanting_table', menu: 'enchantment', size: 2, old: 'minecraft:enchanting_table' },
  { block: 'beacon', menu: 'beacon', size: 1, give: [['diamond', 1]], expect: { 0: 'diamond' }, old: 'minecraft:beacon' },
  { block: 'grindstone', menu: 'grindstone', size: 3, give: [['iron_pickaxe', 1], ['iron_pickaxe', 1]], expect: { 0: 'iron_pickaxe', 1: 'iron_pickaxe', 2: 'iron_pickaxe' }, old: 'grid' },
  { block: 'smithing_table', menu: 'smithing', size: 4, give: [['netherite_upgrade_smithing_template', 1], ['diamond_sword', 1], ['netherite_ingot', 1]], expect: { 0: 'netherite_upgrade_smithing_template', 1: 'diamond_sword', 2: 'netherite_ingot', 3: 'netherite_sword' }, old: 'grid' },
  { block: 'smithing_table', menu: 'smithing', size: 4, give: [['coast_armor_trim_smithing_template', 1], ['iron_chestplate', 1], ['gold_ingot', 1]], expect: { 3: 'iron_chestplate' }, trim: ['gold', 'coast'], old: 'grid' },
  { block: 'stonecutter', menu: 'stonecutter', size: 2, give: [['sandstone', 1]], button: 0, expect: { 0: 'sandstone' }, made: 1, old: null },
  { block: 'loom', menu: 'loom', size: 4, give: [['white_banner', 1]], expect: { 0: 'white_banner' }, old: null },
  { block: 'cartography_table', menu: 'cartography_table', size: 3, give: [['filled_map', 1]], expect: { 0: 'filled_map' }, old: null }
]

const stackKey = item => item.blockId !== undefined ? `${item.blockId}:${item.itemDamage}` : `${item.itemId}:${item.nbtData?.value?.CustomModelData?.value ?? item.components?.find(c => c.type === 'custom_model_data')?.data ?? ''}`
const present = item => item && (item.blockId !== undefined ? item.blockId !== -1 : item.present !== undefined ? item.present : item.itemId !== -1 && item.itemCount > 0)

module.exports = async function windows ({ client, version, data, source, admin, at, held, wait, flush }) {
  const [x, y, z] = at
  const lift = data.version.version < 755 ? 64 : 0
  const empty = data.version.version < 402 ? { itemId: -1 } : data.version.version < 766 ? { present: false } : { itemCount: 0 }
  let open, items, closed
  const listen = (p, meta) => {
    if (meta.name === 'open_window') { open = p; items = undefined }
    if (meta.name === 'window_items' && open && p.windowId === open.windowId) items = [...p.items]
    if (meta.name === 'set_slot' && open && p.windowId === open.windowId && items) items[p.slot] = p.item
    if (meta.name === 'close_window') closed = true
  }
  client.on('packet', listen)
  let action = 0
  let sequence = 100000
  const click = (slot, mouseButton, mode) => client.write('window_click', version === '1.8.9' || data.version.version < 755
    ? { windowId: open.windowId, slot, mouseButton, action: ++action, mode, item: empty }
    : { windowId: open.windowId, stateId: 0, slot, mouseButton, mode, changedSlots: [], cursorItem: data.version.version < 770 ? empty : undefined })
  const id = name => source.itemsByName[name].id
  const results = []
  await admin.run(`tp ${client.username} ${x + 0.5} ${y} ${z - 2.5}`)
  for (const w of WINDOWS) {
    const what = `${version} ${w.block}`
    await admin.run(`fill ${x} ${y} ${z} ${x} ${y + 1} ${z} air`)
    await admin.run(`setblock ${x} ${y - 1} ${z} stone`)
    await admin.run(`setblock ${x} ${y} ${z} ${w.block}`)
    await admin.run(`clear ${client.username}`)
    const hotbar = w.craft ? [[w.craft, 1]] : w.give ?? []
    for (let i = 0; i < 9; i++) client.write('set_creative_slot', { slot: 36 + i, item: hotbar[i] ? { ...held.get(id(hotbar[i][0])), itemCount: hotbar[i][1] } : empty })
    client.write('held_item_slot', { slotId: 8 })
    await flush()
    open = undefined
    closed = false
    const location = { x, y: y + lift, z }
    client.write('block_place', version === '1.8.9'
      ? { location, direction: 4, heldItem: empty, cursorX: 0, cursorY: 8, cursorZ: 8 }
      : { hand: 0, location, direction: 4, cursorX: 0, cursorY: 0.5, cursorZ: 0.5, insideBlock: false, worldBorderHit: false, sequence: ++sequence })
    await flush()
    if (named(version) && w.old === null) {
      assert.equal(open, undefined, `${what}: this client has no such screen`)
      continue
    }
    await wait(() => open && items, `${what} window`)
    // How many window slots sit above the player's 36 on this client.
    const grid = w.old === 'grid' && (named(version) || (w.block === 'smithing_table' && data.version.version < 762))
    const dropper = w.menu === 'crafter_3x3' && !named(version) && menuId(version, 'crafter_3x3') === undefined
    const fuelless = version === '1.8.9' && w.block === 'brewing_stand'
    const size = grid || fuelless ? 9 : w.size
    if (named(version)) {
      assert.equal(open.inventoryType, grid || fuelless ? 'minecraft:dropper' : w.old, `${what}: window type`)
    } else {
      assert.equal(open.inventoryType, menuId(version, grid ? 'generic_3x3' : dropper ? 'generic_3x3' : w.menu), `${what}: window type`)
    }
    // A crafter's own screen has its result after the player's slots; a crafting table's counts it first.
    const own = size + (w.menu === 'crafter_3x3' && !named(version) && !dropper ? 1 : 0)
    assert.equal(items.length, own + 36, `${what}: slot count`)
    const hot = i => size + 27 + i
    if (w.craft) {
      click(hot(0), 0, 0)
      click(1, 0, 0)
    } else {
      for (let i = 0; i < hotbar.length; i++) click(hot(i), 0, 1)
    }
    if (w.button !== undefined) {
      await flush()
      client.write('enchant_item', { windowId: open.windowId, enchantment: w.button })
    }
    await flush()
    for (const [slot, name] of Object.entries(w.expect ?? {})) {
      assert.ok(present(items[slot]), `${what}: slot ${slot} is empty, wanted ${name}`)
      assert.equal(stackKey(items[slot]), stackKey(held.get(id(name))), `${what}: slot ${slot}, wanted ${name}`)
    }
    // Clients that read components are told the trim by their own registry numbers.
    if (w.trim && data.version.version >= 766) {
      const registries = JSON.parse(readFileSync(join(cache, version, 'capture.json'), 'utf8')).registries
      const [material, pattern] = w.trim.map((name, i) => registries[`minecraft:trim_${i ? 'pattern' : 'material'}`].entries.findIndex(e => e.key === `minecraft:${name}`))
      const sent = items[3].components.find(c => c.type === 'trim')?.data
      assert.deepEqual([sent?.material.materialId, sent?.pattern.patternId], [material, pattern], `${what}: trim`)
    }
    if (w.made !== undefined) assert.ok(present(items[w.made]), `${what}: no result`)
    results.push(w.block)
    client.write('close_window', { windowId: open.windowId })
    await flush()
  }
  client.removeListener('packet', listen)
  return results.length
}
