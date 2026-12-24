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
const stockCapture = json(join(process.env.REFRACT_CACHE ?? join(homedir(), '.cache/mchyper-refract'), '1.21.1/capture.json'))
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
  trimCases(out)
  anvilCases(out)
  dragCases(out)
  wearCases(out)
  brewCases(out)
  decorCases(out)
  out.push({ name: 'number key swap', block: 'barrel', hotbar: [[id('stone'), 2], [id('dirt'), 7]], clicks: [['shift', 0], ['key', 'menu', 0, 1]] })
  return out
}

// Enchantment ids are the registry's order, which is by name.
const ENCHANTS = readdirSync(join(stockData, 'enchantment')).sort().map(f => f.slice(0, -5))
const ench = (name, level) => ({ id: ENCHANTS.indexOf(name), level })
// `[item, count, enchantments, name, {damage, repair_cost, potion}]` as a creative client writes it.
const anvil = (name, left, right, extra = {}) => ({ name: `anvil ${name}`, block: 'anvil', hotbar: [left, right].filter(Boolean), clicks: [['shift', 0], ...(right ? [['shift', 1]] : [])], ...extra })

const excluded = new Map()
function excludes (a, b) {
  if (!excluded.has(a)) {
    const set = json(join(stockData, 'enchantment', `${ENCHANTS[a]}.json`)).exclusive_set
    const list = v => v.startsWith('#') ? json(join(stockData, `tags/enchantment/${v.slice(11)}.json`)).values.flatMap(list) : [ENCHANTS.indexOf(v.slice(10))]
    excluded.set(a, new Set([set ?? []].flat().flatMap(list)))
  }
  return excluded.get(a).has(b)
}

function anvilCases (out) {
  const sword = (...e) => [id('diamond_sword'), 1, e]
  const book = (...e) => [id('enchanted_book'), 1, e]
  out.push(anvil('sharpness stacks', sword(ench('sharpness', 1)), sword(ench('sharpness', 1))))
  out.push(anvil('book on sword', sword(), book(ench('sharpness', 3), ench('looting', 2), ench('unbreaking', 3), ench('mending', 1))))
  out.push(anvil('two books', book(ench('protection', 3)), book(ench('protection', 3), ench('thorns', 1))))
  out.push(anvil('rename only', sword(), undefined, { rename: 'Excalibur' }))
  out.push(anvil('name removed', [id('diamond_sword'), 1, [], 'Old'], undefined, { rename: '' }))
  out.push(anvil('name kept', [id('diamond_sword'), 1, [], 'Old'], undefined, { rename: 'Old' }))
  out.push(anvil('material repairs nothing unworn', [id('iron_pickaxe'), 1], [id('iron_ingot'), 4]))
  out.push(anvil('unlike items', sword(), [id('iron_sword'), 1, [ench('sharpness', 1)]]))
  // Every enchantment pair that the data lets an item hold or refuse, then random mixtures.
  let seed = 7
  const next = n => { seed = (seed * 1103515245 + 12345) % 2147483648; return Math.floor(seed / 65536) % n }
  const items = ['diamond_sword', 'iron_pickaxe', 'golden_axe', 'bow', 'crossbow', 'trident', 'mace', 'fishing_rod', 'diamond_helmet', 'netherite_boots', 'elytra', 'shears', 'book', 'stick', 'enchanted_book', 'carved_pumpkin']
  const some = () => {
    const picked = new Map()
    // One item never holds two that exclude each other: stock walks its own in hash order.
    for (let i = next(4); i >= 0; i--) {
      const e = next(ENCHANTS.length)
      if (![...picked.keys()].some(o => excludes(o, e) || excludes(e, o))) picked.set(e, { id: e, level: 1 + next(5) })
    }
    return [...picked.values()]
  }
  for (let n = 0; n < 240; n++) {
    const item = id(items[next(items.length)])
    const right = next(3) === 0 ? [item, 1, some()] : [id('enchanted_book'), 1, some()]
    const survival = next(2) === 0
    out.push(anvil(`random ${n}`, [item, 1, next(3) ? some() : []], right, { survival, rename: next(4) === 0 ? `n${n}` : undefined }))
    if (next(3) === 0) out.at(-1).take = true
  }
}

// Durability: the anvil, the grindstone and the crafting grid mend as stock does.
function wearCases (out) {
  const worn = (item, damage, repair_cost, enchants = []) => [id(item), 1, enchants, undefined, { damage, repair_cost }]
  for (const [item, material] of [['iron_pickaxe', 'iron_ingot'], ['diamond_sword', 'diamond'], ['elytra', 'phantom_membrane'], ['wooden_axe', 'oak_planks'], ['netherite_chestplate', 'netherite_ingot'], ['bow', 'string']]) {
    for (const [damage, units] of [[1, 1], [40, 1], [55, 4]]) {
      out.push(anvil(`mend ${item} ${damage} with ${units}`, worn(item, damage), [id(material), units], { take: true, survival: true }))
    }
    out.push(anvil(`combine ${item}`, worn(item, 50, 1), worn(item, 30, 3), { take: true, survival: true }))
    out.push(anvil(`combine ${item} enchanted`, worn(item, 20, 0, [ench('unbreaking', 2)]), worn(item, 25, 0, [ench('unbreaking', 2)]), { rename: 'twin' }))
    out.push({ name: `grind worn ${item}`, block: 'grindstone', hotbar: [worn(item, 45, 3, [ench('unbreaking', 1)]), worn(item, 40)], clicks: [['shift', 0], ['shift', 1]] })
    out.push({ name: `craft mend ${item}`, block: 'crafting_table', hotbar: [worn(item, 45), worn(item, 40)], clicks: [['shift', 0], ['shift', 1]] })
  }
  out.push(anvil('rename after much work', worn('iron_pickaxe', 5, 63), undefined, { rename: 'old hand', survival: true }))
  out.push(anvil('too much work', worn('iron_pickaxe', 100, 31), [id('iron_ingot'), 2], { survival: true }))
}

// One brew per case: fuel, ingredient and three bottles, then the stand is waited for.
function brewCases (out) {
  const bottle = (potion, item = 'potion') => [id(item), 1, [], undefined, { potion }]
  const brew = (name, ingredient, bottles) => out.push({ name: `brew ${name}`, block: 'brewing_stand', hotbar: [...bottles, [id(ingredient), 2], [id('blaze_powder'), 2]], clicks: bottles.map((_, i) => ['shift', i]).concat([['shift', bottles.length], ['shift', bottles.length + 1]]), until: 0, brewed: ingredient })
  brew('awkward', 'nether_wart', [bottle('water'), bottle('water'), bottle('water', 'splash_potion')])
  brew('swiftness', 'sugar', [bottle('awkward')])
  brew('long', 'redstone', [bottle('swiftness'), bottle('leaping'), bottle('water')])
  brew('strong', 'glowstone_dust', [bottle('leaping'), bottle('poison')])
  brew('splash', 'gunpowder', [bottle('swiftness'), bottle('water')])
  brew('lingering', 'dragon_breath', [bottle('healing', 'splash_potion')])
  brew('corrupt', 'fermented_spider_eye', [bottle('night_vision'), bottle('leaping')])
}

// The coded crafting recipes, the loom and the cartography table.
function decorCases (out) {
  const s = (item, parts) => [id(item), 1, [], undefined, parts]
  const craft = (name, grid, extra = {}) => out.push({ name: `decor ${name}`, block: 'crafting_table', grid, ...extra })
  const dyes = ['white', 'orange', 'magenta', 'light_blue', 'yellow', 'lime', 'pink', 'gray', 'light_gray', 'cyan', 'purple', 'blue', 'brown', 'green', 'red', 'black']
  const dye = c => id(`${c}_dye`)
  for (const [i, c] of dyes.entries()) {
    craft(`dye tunic ${c}`, [id('leather_chestplate'), dye(c)])
    craft(`dye dyed ${c}`, [s('leather_boots', { dye: 0x123456 + i * 0x0a0b0c }), dye(c), dye(dyes[(i + 5) % 16])])
    craft(`shulker ${c}`, [id('shulker_box'), dye(c)])
    craft(`star ${c}`, [id('gunpowder'), dye(c), dye(dyes[(i + 3) % 16])])
  }
  craft('dye eight', [id('leather_helmet'), ...dyes.slice(0, 8).map(dye)])
  craft('recolor shulker', [id('red_shulker_box'), dye('blue')])
  craft('two dyeables', [id('leather_helmet'), id('leather_boots'), dye('red')])
  for (const shape of ['fire_charge', 'gold_nugget', 'feather', 'creeper_head', 'skeleton_skull', 'piglin_head']) craft(`star shaped ${shape}`, [id('gunpowder'), dye('red'), id(shape), id('diamond'), id('glowstone_dust')])
  craft('star two shapes', [id('gunpowder'), dye('red'), id('feather'), id('gold_nugget')])
  const star = (shape, colors, fade = []) => s('firework_star', { explosion: { shape, colors, fadeColors: fade, hasTrail: true, hasTwinkle: false } })
  const red = 11743532; const blue = 2437522
  craft('star fade', [star('star', [red]), dye('blue'), dye('white')])
  craft('star fade again', [star('burst', [red, blue], [red]), dye('lime')])
  for (const n of [1, 2, 3, 4]) craft(`rocket ${n} powder`, [id('paper'), ...Array(n).fill(id('gunpowder'))])
  craft('rocket stars', [id('paper'), id('gunpowder'), id('gunpowder'), star('star', [red, blue]), star('large_ball', [blue], [red])])
  for (const flower of ['dandelion', 'poppy', 'blue_orchid', 'allium', 'azure_bluet', 'red_tulip', 'orange_tulip', 'white_tulip', 'pink_tulip', 'oxeye_daisy', 'cornflower', 'lily_of_the_valley', 'wither_rose', 'torchflower']) {
    craft(`stew ${flower}`, [id('bowl'), id('red_mushroom'), id('brown_mushroom'), id(flower)])
  }
  for (const potion of ['swiftness', 'long_poison', 'water']) {
    const a = id('arrow')
    craft(`tipped ${potion}`, [a, a, a, a, s('lingering_potion', { potion }), a, a, a, a])
  }
  const sherd = n => id(`${n}_pottery_sherd`)
  const brick = id('brick')
  const diamond = (a, b, c, d) => [undefined, a, undefined, b, undefined, c, undefined, d]
  craft('pot sherds', diamond(sherd('angler'), sherd('archer'), brick, sherd('blade')))
  craft('pot bricks', diamond(brick, brick, brick, brick))
  const layers = [[5, 14], [33, 0]]
  craft('banner copy', [s('white_banner', { layers }), id('white_banner')], { take: true })
  craft('banner copy other colour', [s('white_banner', { layers }), id('red_banner')])
  craft('banner copy both', [s('white_banner', { layers }), s('white_banner', { layers })])
  craft('shield banner', [id('shield'), s('blue_banner', { layers })])
  craft('shield plain banner', [id('shield'), id('lime_banner')])
  craft('shield worn', [s('shield', { damage: 40 }), id('black_banner')])
  craft('map copy', [s('filled_map', { map: 0 }), id('map')])
  craft('map copy eight', [s('filled_map', { map: 3 }), ...Array(8).fill(id('map'))])
  const window = (name, block, hotbar, clicks) => out.push({ name: `decor ${name}`, block, hotbar, clicks })
  // Locking and scaling need saved maps: maps.cjs seeds them and does those clicks.
  const loom = (name, hotbar, button, take = true) => window(`loom ${name}`, 'loom', hotbar, [...hotbar.map((_, i) => ['shift', i]), ...(button === undefined ? [] : [['button', button]]), ...(take ? [['take', 3]] : [])])
  for (let button = 0; button <= 34; button++) loom(`button ${button}`, [[id('white_banner'), 2], [dye(dyes[button % 16]), 2]], button)
  for (const item of ['flower', 'creeper', 'skull', 'mojang', 'globe', 'piglin', 'flow', 'guster']) loom(`with ${item}`, [[id('white_banner'), 2], [dye('red'), 2], [id(`${item}_banner_pattern`), 1]], undefined)
  loom('second layer', [s('cyan_banner', { layers }), [dye('red'), 1]], 7)
  // A pattern item chooses itself, so the six-layer limit applies. (A button press in stock skips it,
  // which only a modified client can do.)
  loom('full banner', [s('cyan_banner', { layers: Array(6).fill([3, 2]) }), [dye('red'), 1], [id('creeper_banner_pattern'), 1]], undefined)
  loom('unpicked', [[id('white_banner'), 1], [dye('red'), 1]], undefined)
}

// Every pattern and material on real armour: stacked on what a piece already wears, and refused.
function trimCases (out) {
  const synced = kind => stockCapture.registries[`minecraft:trim_${kind}`].entries.map(e => e.key.slice(10))
  const patterns = synced('pattern')
  const materials = synced('material')
  const part = (kind, name, field) => id(json(join(stockData, `trim_${kind}`, `${name}.json`))[field])
  const armour = tag('minecraft:trimmable_armor')
  const smith = (name, hotbar) => out.push({ name: `trim ${name}`, block: 'smithing_table', hotbar, clicks: [['shift', 0], ['shift', 1], ['shift', 2], ['shift', 3]] })
  for (let i = 0; i < Math.max(patterns.length, armour.length); i++) {
    const pattern = patterns[i % patterns.length]
    const material = materials[i % materials.length]
    smith(`${pattern} ${material} on ${data.items[armour[i % armour.length]].name}`, [[part('pattern', pattern, 'template_item'), 1], [armour[i % armour.length], 1], [part('material', material, 'ingredient'), 1]])
  }
  const worn = (trim, extra = {}) => [id('netherite_chestplate'), 1, [], 'Kept', { trim, damage: 12, ...extra }]
  const again = (name, pattern, material) => smith(name, [[part('pattern', pattern, 'template_item'), 1], worn([materials.indexOf('gold'), patterns.indexOf('coast')]), [part('material', material, 'ingredient'), 1]])
  again('same trim refused', 'coast', 'gold')
  again('new material', 'coast', 'iron')
  again('new pattern', 'wild', 'gold')
  smith('upgrade keeps trim', [[id('netherite_upgrade_smithing_template'), 1], [id('diamond_chestplate'), 1, [], undefined, { trim: [0, 1] }], [id('netherite_ingot'), 1]])
  smith('not armour', [[part('pattern', 'coast', 'template_item'), 1], [id('diamond_sword'), 1], [part('material', 'gold', 'ingredient'), 1]])
}

function dragCases (out) {
  const drag = (name, block, kind, slots, count = 33, before = []) => out.push({ name: `drag ${name}`, block, hotbar: [[id('stone'), count], [id('stone'), 60], [id('coal'), 9]], clicks: [...before, ['left', 'hotbar', 0], ['drag', kind, slots]] })
  drag('split five', 'chest', 0, [0, 1, 2, 3, 4])
  drag('one each', 'chest', 1, [0, 1, 2, 3, 4])
  drag('onto stacks', 'chest', 0, [0, 1, 2], 33, [['left', 'hotbar', 1], ['left', 'menu', 1]])
  drag('fewer than slots', 'chest', 0, [0, 1, 2, 3, 4], 3)
  drag('single slot', 'chest', 0, [2])
  drag('single slot right', 'chest', 1, [2])
  drag('creative fill', 'chest', 2, [0, 1])
  drag('into furnace', 'furnace', 0, [0, 1, 2])
  drag('into hopper', 'hopper', 1, [0, 1, 2, 3, 4])
}

// ---- one client working through cases ------------------------------------------------
function watch (b) {
  const state = { window: null, slots: [], opened: 0 }
  const put = (slot, item) => { state.slots[slot] = item }
  b.client.on('open_window', p => { state.window = { id: p.windowId, type: p.inventoryType }; state.slots = []; state.opened++ })
  b.client.on('window_items', p => { if (state.window?.id === p.windowId) { state.slots = [...p.items]; state.stateId = p.stateId } })
  b.client.on('set_slot', p => { if (state.window?.id === p.windowId) { put(p.slot, p.item); state.stateId = p.stateId } })
  b.client.on('craft_progress_bar', p => { if (state.window?.id === p.windowId && p.property === 0) state.value = p.value })
  return state
}
const POTIONS = Object.entries(json(join(process.env.REFRACT_CACHE ?? join(homedir(), '.cache/mchyper-refract'), '1.21.1/generated/reports/registries.json'))['minecraft:potion'].entries)
  .sort((a, b) => a[1].protocol_id - b[1].protocol_id).map(([k]) => k.slice(10))
const stack = ([item, count, enchants, name, parts = {}]) => {
  const components = []
  if (parts.damage) components.push({ type: 'damage', data: parts.damage })
  if (parts.repair_cost) components.push({ type: 'repair_cost', data: parts.repair_cost })
  if (parts.potion) components.push({ type: 'potion_contents', data: { potionId: POTIONS.indexOf(parts.potion), customEffects: [] } })
  if (enchants?.length) components.push({ type: item === id('enchanted_book') ? 'stored_enchantments' : 'enchantments', data: { enchantments: enchants, showTooltip: true } })
  if (name) components.push({ type: 'custom_name', data: { type: 'string', value: name } })
  if (parts.dye !== undefined) components.push({ type: 'dyed_color', data: { color: parts.dye, showTooltip: true } })
  if (parts.map !== undefined) components.push({ type: 'map_id', data: parts.map })
  if (parts.trim) components.push({ type: 'trim', data: { material: { materialId: parts.trim[0] }, pattern: { patternId: parts.trim[1] }, showInTooltip: true } })
  if (parts.layers) components.push({ type: 'banner_patterns', data: { layers: parts.layers.map(([patternId, colorId]) => ({ pattern: { patternId }, colorId })) } })
  if (parts.explosion) components.push({ type: 'firework_explosion', data: parts.explosion })
  return { itemCount: count, itemId: item, addedComponentCount: components.length, removedComponentCount: 0, components, removeComponents: [] }
}
// The components MC Hyper holds.
const DECOR = ['trim', 'dyed_color', 'map_id', 'banner_patterns', 'base_color', 'suspicious_stew_effects', 'fireworks', 'firework_explosion', 'pot_decorations']
const extras = item => (item.components ?? []).flatMap(c => {
  if (DECOR.includes(c.type)) return [`${c.type}=${JSON.stringify(c.data)}`]
  if (c.type === 'damage' || c.type === 'repair_cost') return c.data ? [`${c.type}=${c.data}`] : []
  if (c.type === 'potion_contents') return [`potion=${POTIONS[c.data.potionId] ?? 'none'}`]
  if (c.type === 'custom_name') return [`"${c.data.value?.text?.value ?? c.data.value}"`]
  if (c.type !== 'enchantments' && c.type !== 'stored_enchantments') return []
  return c.data.enchantments.map(e => `${c.type === 'stored_enchantments' ? 'stored:' : ''}${ENCHANTS[e.id]}${e.level}`)
}).sort()
const shown = item => item?.itemCount ? `${data.items[item.itemId].name}x${item.itemCount}${extras(item).length ? `{${extras(item)}}` : ''}` : ''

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
  state.value = undefined
  for (let i = 0; i < 9; i++) b.client.write('set_creative_slot', { slot: 36 + i, item: c.hotbar?.[i] ? stack(c.hotbar[i]) : EMPTY })
  b.client.write('held_item_slot', { slotId: 8 })
  if (c.survival) {
    // Creative slots only land in creative mode, so the switch waits for them.
    await b.sync()
    await admin.run(`gamemode survival ${b.name}`)
    await admin.run(`xp set ${b.name} 30 levels`)
  }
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
    const keys = c.grid.map(v => v === undefined ? undefined : JSON.stringify(v))
    const kinds = [...new Set(keys.filter(v => v !== undefined))]
    for (let k = 0; k < kinds.length; k++) {
      const cells = keys.flatMap((v, i) => v === kinds[k] ? [i] : [])
      const made = [JSON.parse(kinds[k])].flat()
      // Buckets and the like hold one, so they go in a cell at a time.
      const per = Math.min(data.items[made[0]].stackSize, cells.length)
      for (let from = 0; from < cells.length; from += per) {
        const batch = cells.slice(from, from + per)
        b.client.write('set_creative_slot', { slot: 36, item: stack([made[0], batch.length, ...made.slice(2)]) })
        await b.sync()
        await press(hot(0), 0, 0)
        for (const cell of batch) await press(cell + 1, 1, 0)
        await b.sync()
      }
    }
  }
  if (c.grid && c.take) {
    await b.sync()
    await press(0, 0, 1)
  }
  for (const [kind, ...rest] of c.clicks ?? []) {
    // Window snapshots follow each click, so the next one quotes the right state.
    await b.sync()
    if (kind === 'shift') await press(rest[0] === 0 && !c.name.startsWith('cut') ? hot(0) : c.name.startsWith('cut') ? (rest[0] === 0 ? hot(0) : 1) : c.name.startsWith('smith') && rest[0] === 3 ? 3 : hot(rest[0]), 0, 1)
    else if (kind === 'drag') {
      const [type, slots] = rest
      await press(-999, type * 4, 5)
      for (const slot of slots) await press(slot, type * 4 + 1, 5)
      await press(-999, type * 4 + 2, 5)
    }
    else if (kind === 'take') await press(rest[0], 0, 1)
    else if (kind === 'button') b.client.write('enchant_item', { windowId: state.window.id, enchantment: rest[0] })
    else if (kind === 'left') await press(where(rest[0], rest[1]), 0, 0)
    else if (kind === 'right') await press(where(rest[0], rest[1]), 1, 0)
    else if (kind === 'double') await press(where(rest[0], rest[1]), 0, 6)
    else if (kind === 'key') await press(where(rest[0], rest[1]), rest[2], 2)
  }
  if (c.rename !== undefined) b.client.write('name_item', { name: c.rename })
  let price = ''
  if (c.block === 'anvil') {
    await b.sync()
    await b.sync()
    price = ` cost ${state.value ?? 0}`
    if (c.take) await press(2, 0, 1)
  }
  // A brew is done when the ingredient slot has lost one.
  // Four hundred ticks outlast one wait.
  if (c.brewed) {
    // Window packets alone never wake a waiter, so ask in a loop; 400 ticks pass well within it.
    const late = Date.now() + 40000
    while (state.slots[3]?.itemCount !== 1 && Date.now() < late) await b.sync()
  }
  else if (c.until !== undefined) await b.until(() => state.slots[c.until]?.itemCount > 0)
  // A stand with no fuel takes one blaze powder on its next tick, which may not have run yet.
  const fuel = c.block === 'brewing_stand' && !c.brewed && c.hotbar?.find(([item]) => item === id('blaze_powder'))
  if (fuel) {
    await b.sync()
    const late = Date.now() + 3000
    while (state.slots[4]?.itemId === id('blaze_powder') && state.slots[4].itemCount === fuel[1] && Date.now() < late) await b.sync()
  }
  await b.sync()
  await b.sync()
  // A grid's ingredients are what was put there; the result is what the server made of them.
  const own = state.slots.slice(0, size()).map(shown)
  const rest = state.slots.slice(size()).map((item, i) => shown(item) && `${i}=${shown(item)}`).filter(Boolean)
  const out = `type ${state.window.type} [${(c.grid && !c.take ? own.slice(0, 1) : own).join(',')}]${c.grid && !c.take ? '' : ` inv ${rest.join(',')}`}`
  b.client.write('close_window', { windowId: state.window.id })
  await b.sync()
  if (c.survival) await admin.run(`gamemode creative ${b.name}`)
  return out + price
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
