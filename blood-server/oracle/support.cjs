// Block-support oracle (REACH=1: cane, chorus, dripstone and scaffolding): torches, buttons, levers, signs, plants, carpets, rails and every other block
// that needs something beside it, placed on any face of full and partial blocks and then robbed of
// their support, on stock Mojang and on MC Hyper with real protocol clients; every cell compared.
//   node support.cjs <server-1.21.1.jar> <mchyper-blood binary> [scenarios] [seed]
const { mkdtempSync, readFileSync, rmSync } = require('node:fs')
const { tmpdir } = require('node:os')
const { join } = require('node:path')
const { data, rcon, start, bot, calm, stop } = require('./harness.cjs')

const [jar, binary, wanted = '1500', seed = '1'] = process.argv.slice(2)
if (!jar || !binary) throw new Error('usage: support.cjs <server.jar> <mchyper-blood> [scenarios] [seed]')
const BOTS = 12
const AIR = 0
const YAWS = [0, 90, 180, -90]
const PITCHES = [-60, 0, 60]
const DELTA = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]]

const generated = readFileSync(join(__dirname, '../mc-proto/support_1211.blood'), 'utf8')
const numbers = name => [...new RegExp(`const ${name}: \\[\\w+; \\d+\\] = \\[([^\\]]*)\\]`).exec(generated)[1].matchAll(/(\d+)u\d+/g)].map(m => Number(m[1]))
const [runStart, runRule, ruleAt] = ['SUPPORT_START', 'SUPPORT_RULE', 'SUPPORT_RULE_AT'].map(numbers)
const needs = state => {
  let at = 0
  while (at + 1 < runStart.length && runStart[at + 1] <= state) at++
  return ruleAt[runRule[at] + 1] > ruleAt[runRule[at]]
}
const rows = new Map()
for (const m of readFileSync(join(__dirname, '../mc-proto/placement_1211.blood'), 'utf8').matchAll(/(?:^|r#")P (\d+) (\S+) /gm)) rows.set(Number(m[1]), m[2])
// Power sources are tick behaviour once something listens to them; nothing here does.
const itemBlock = i => data.blocksByName[i.name === 'redstone' ? 'redstone_wire' : i.name]
const SKIP = /redstone_torch|observer|sugar_cane|chorus|pointed_dripstone|scaffolding|sapling|mushroom$|kelp|coral|vine|bamboo/
const attached = data.itemsArray.filter(i => rows.has(i.id) && itemBlock(i) && needs(itemBlock(i).defaultState) && !SKIP.test(i.name))
const supports = data.itemsArray.filter(i => rows.get(i.id)?.startsWith('stone') && itemBlock(i) && !needs(itemBlock(i).defaultState) &&
  /^(stone|dirt|grass_block|sand|farmland|glass|glass_pane|oak_slab|oak_stairs|oak_fence|cobblestone_wall|oak_leaves|iron_bars|oak_trapdoor|hopper|soul_sand|end_rod|chain|ice|slime_block|snow_block)$/.test(i.name))

function random (n) {
  let a = n >>> 0
  return limit => {
    a = (a + 0x6D2B79F5) >>> 0
    let t = Math.imul(a ^ (a >>> 15), 1 | a)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return (((t ^ (t >>> 14)) >>> 0) % limit)
  }
}

// Supports go on the floor of a 3 x 3 box, attachments onto any face of them or of the floor, then
// supports come out again.
function scenario (index) {
  const roll = random(Number(seed) * 100003 + index)
  const actions = []
  const stood = []
  for (let n = 0; n < 2 + roll(2); n++) {
    const cell = [roll(3), 0, roll(3)]
    if (stood.some(c => c[0] === cell[0] && c[2] === cell[2])) continue
    stood.push(cell)
    const item = supports[roll(supports.length)]
    actions.push({ item: item.id, name: item.name, on: [cell[0], -1, cell[2]], face: 1, yaw: YAWS[roll(4)], pitch: 30, half: roll(2) })
  }
  const main = attached[index % attached.length]
  for (let n = 0; n < 3; n++) {
    const item = n === 0 ? main : attached[roll(attached.length)]
    const under = roll(4) === 0 ? [roll(3), -1, roll(3)] : stood[roll(stood.length)]
    actions.push({ item: item.id, name: item.name, on: under, face: under[1] < 0 ? 1 : 1 + roll(5), yaw: YAWS[roll(4)], pitch: PITCHES[roll(3)], half: roll(2) })
  }
  for (const cell of stood) if (roll(2)) actions.push({ dig: cell })
  return actions
}

// REACH=1 plays the rules that read further than one cell: sugar cane beside water, chorus,
// pointed dripstone and scaffolding, on floors and ceilings they can and cannot use.
const FAMILIES = [
  { items: ['sugar_cane'], floor: ['sand', 'dirt', 'grass_block', 'water', 'water', 'stone'] },
  { items: ['chorus_plant', 'chorus_flower'], floor: ['end_stone', 'end_stone', 'stone'] },
  { items: ['pointed_dripstone'], floor: ['stone', 'glass', 'dirt'], ceiling: true },
  { items: ['scaffolding'], floor: ['stone', 'glass', 'air', 'air'] }
]
function reachScenario (index) {
  const roll = random(Number(seed) * 100003 + index)
  const family = FAMILIES[index % FAMILIES.length]
  const actions = []
  const cells = []
  for (let x = 0; x < 3; x++) for (let z = 0; z < 3; z++) {
    actions.push({ set: [x, -1, z], block: family.floor[roll(family.floor.length)] })
    if (family.ceiling && roll(2)) actions.push({ set: [x, 2, z], block: 'stone' })
    cells.push([x, -1, z])
  }
  for (let n = 0; n < 9; n++) {
    const name = family.items[roll(family.items.length)]
    const on = cells[roll(cells.length)]
    const hung = family.ceiling && roll(3) === 0
    const at = hung ? [roll(3), 2, roll(3)] : on
    const face = hung ? 0 : on[1] < 0 ? 1 : roll(6)
    actions.push({ item: data.itemsByName[name].id, name, on: at, face, yaw: YAWS[roll(4)], pitch: PITCHES[roll(3)], half: roll(2) })
    const next = [at[0], at[1], at[2]]
    next[[1, 1, 2, 2, 0, 0][face]] += [-1, 1, -1, 1, -1, 1][face]
    if (next[1] >= 0 && next[1] < 3) cells.push(next)
  }
  for (let n = 0; n < roll(3); n++) actions.push({ dig: cells[roll(cells.length)] })
  return actions
}

async function play (b, actions) {
  const origin = [b.home[0] + 1, b.home[1], b.home[2] - 1]
  const at = ([x, y, z]) => ({ x: origin[0] + x, y: origin[1] + y, z: origin[2] + z })
  b.command(`fill ${origin[0] - 2} ${origin[1] - 2} ${origin[2] - 2} ${origin[0] + 4} ${origin[1] + 3} ${origin[2] + 4} air`)
  b.command(`fill ${origin[0] - 2} ${origin[1] - 1} ${origin[2] - 2} ${origin[0] + 4} ${origin[1] - 1} ${origin[2] + 4} stone`)
  // Sand in the floor would fall without something under it.
  if (process.env.REACH) b.command(`fill ${origin[0] - 1} ${origin[1] - 2} ${origin[2] - 1} ${origin[0] + 3} ${origin[1] - 2} ${origin[2] + 3} stone`)
  await b.sync()
  b.world.clear()
  const marker = [origin[0] - 2, origin[1] - 2, origin[2] - 2]
  let flips = 0
  const tick = async () => {
    const block = data.blocksByName[++flips % 2 ? 'glass' : 'stone']
    b.command(`setblock ${marker.join(' ')} ${block.name}`)
    await b.until(() => b.world.get(marker.join(',')) === block.defaultState)
    await b.sync()
  }
  let last = 0
  for (const a of actions) {
    if (a.set) { b.command(`setblock ${Object.values(at(a.set)).join(' ')} ${a.block}`); await tick(); continue }
    if (a.dig) { last = await b.dig(at(a.dig)); await tick(); continue }
    b.hold(a.item)
    b.look(a.yaw, a.pitch)
    await tick()
    last = await b.click(at(a.on), a.face, a.half)
  }
  if (last) await b.acked(last)
  await tick()
  const cells = new Map()
  for (let x = -1; x < 4; x++) for (let y = 0; y < 3; y++) for (let z = -1; z < 4; z++) {
    const p = at([x, y, z])
    cells.set(`${x},${y},${z}`, b.world.get(`${p.x},${p.y},${p.z}`) ?? AIR)
  }
  return cells
}

const describe = state => {
  const b = data.blocksArray.find(b => state >= b.minStateId && state <= b.maxStateId)
  let rest = state - b.minStateId
  const out = []
  for (let i = b.states.length - 1; i >= 0; i--) {
    const p = b.states[i]
    const values = p.values ?? (p.type === 'bool' ? ['true', 'false'] : [...Array(p.num_values).keys()])
    out.unshift(`${p.name}=${values[rest % values.length]}`)
    rest = Math.floor(rest / values.length)
  }
  return out.length ? `${b.name}[${out}]` : b.name
}

async function run (artifact, scenarios) {
  const dir = mkdtempSync(join(tmpdir(), 'support-'))
  let server, admin
  const bots = []
  try {
    server = await start(artifact, dir)
    process.once('exit', () => server.proc.kill('SIGKILL'))
    admin = rcon(server.rport)
    await admin.login()
    for (let i = 0; i < BOTS; i++) bots.push(await bot(i, server.port, admin, server.stock))
    if (artifact.endsWith('.jar')) await calm(admin)
    for (const b of bots) await b.tp()
    const results = []
    let next = 0
    await Promise.all(bots.map(async b => {
      while (next < scenarios.length) {
        const i = next++
        results[i] = await play(b, scenarios[i])
      }
    }))
    return results
  } finally {
    await stop(server, admin, bots)
    rmSync(dir, { recursive: true, force: true })
  }
}

async function main () {
  // ONLY=3,39 replays chosen scenarios.
  const picked = process.env.ONLY?.split(',').map(Number) ?? [...Array(Number(wanted)).keys()]
  const scenarios = picked.map(process.env.REACH ? reachScenario : scenario)
  const ours = await run(binary, scenarios)
  const stock = await run(jar, scenarios)
  let cells = 0; let filled = 0; let wrong = 0
  const bad = []
  for (let i = 0; i < scenarios.length; i++) {
    const diffs = []
    for (const [key, state] of stock[i]) {
      cells++
      if (state !== AIR) filled++
      if (ours[i].get(key) !== state) diffs.push({ key, stock: describe(state), ours: describe(ours[i].get(key)) })
    }
    wrong += diffs.length
    if (diffs.length) bad.push({ i, diffs, actions: scenarios[i] })
  }
  console.log(`${process.env.REACH ? `${FAMILIES.length} far-reading rule families` : `${attached.length} attached blocks on ${supports.length} supports`}; ${scenarios.length} scenarios, ${cells} cells (${filled} filled): ${cells - wrong} match stock, ${wrong} differ (${bad.length} scenarios)`)
  for (const b of bad.slice(0, Number(process.env.SHOW ?? 12))) console.log(picked[b.i], JSON.stringify(b.diffs.slice(0, 3)), JSON.stringify(b.actions.map(a => a.set ? [a.block, ...a.set] : a.dig ? ['dig', ...a.dig] : [a.name, ...a.on, a.face, a.yaw, a.pitch])))
  process.exitCode = wrong ? 1 : 0
}

main().catch(error => { console.error(error); process.exit(1) })
