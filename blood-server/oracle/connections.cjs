// Neighbour-shape oracle: the same seeded build-and-break sequences played into stock Mojang and
// into MC Hyper with real protocol clients, then every cell compared.
//   node connections.cjs <server-1.21.1.jar> <mchyper-blood binary> [scenarios] [seed]
const { mkdtempSync, readFileSync, rmSync } = require('node:fs')
const { tmpdir } = require('node:os')
const { join } = require('node:path')
const { data, rcon, start, bot, calm, stop } = require('./harness.cjs')

const [jar, binary, wanted = '1500', seed = '1'] = process.argv.slice(2)
if (!jar || !binary) throw new Error('usage: connections.cjs <server.jar> <mchyper-blood> [scenarios] [seed]')
const BOTS = 12
const AIR = 0
const YAWS = [0, 90, 180, -90]

// A block that joins to others carries one of these properties; redstone wire is one of them.
const props = b => new Set(b.states.map(s => s.name))
const connects = b => {
  const p = props(b)
  return (p.has('north') && p.has('east') && !/mushroom|vine|lichen|fire|chorus|vein|tripwire/.test(b.name)) ||
    p.has('in_wall') || p.has('hinge') || (b.name.endsWith('_stairs')) || (p.has('type') && p.has('facing') && b.name.endsWith('chest'))
}
const rows = new Map()
for (const m of readFileSync(join(__dirname, '../mc-proto/placement_1211.blood'), 'utf8').matchAll(/(?:^|r#")P (\d+) (\S+) /gm)) rows.set(Number(m[1]), m[2])
const onStone = i => rows.get(i.id)?.startsWith('stone')
const itemBlock = i => data.blocksByName[i.name === 'redstone' ? 'redstone_wire' : i.name]
// Power sources are tick behaviour, not shape; keep them out.
const POWERED = /^(redstone_block|redstone_torch|lever|observer|daylight_detector|target|trapped_chest|lightning_rod|sculk_sensor|calibrated_sculk_sensor)$|button|pressure_plate/
const items = data.itemsArray.filter(i => onStone(i) && itemBlock(i) && !POWERED.test(i.name))
const joiners = items.filter(i => connects(itemBlock(i)))
// Anything solid can be a neighbour, so every block's own faces get asked about.
const solids = items.filter(i => !connects(itemBlock(i)) && itemBlock(i).boundingBox === 'block')

function random (n) {
  let a = n >>> 0
  return limit => {
    a = (a + 0x6D2B79F5) >>> 0
    let t = Math.imul(a ^ (a >>> 15), 1 | a)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return (((t ^ (t >>> 14)) >>> 0) % limit)
  }
}

const SIDES = [[2, 0, -1], [3, 0, 1], [4, -1, 0], [5, 1, 0]]

// A scenario is a list of actions in a 4 x 2 x 4 box. Half of them reuse one or two joiners so
// that like meets like (two chests, two stair kinds, a fence run).
function scenario (index) {
  const roll = random(Number(seed) * 100003 + index)
  const main = joiners[index % joiners.length]
  const pair = [main, joiners[roll(joiners.length)]]
  const filled = new Set()
  const actions = []
  const count = 5 + roll(7)
  for (let n = 0; n < count; n++) {
    const x = roll(3); const z = roll(3); const y = roll(4) === 0 ? 1 : 0
    const key = `${x},${y},${z}`
    if (filled.has(key)) {
      if (roll(2)) { actions.push({ dig: [x, y, z] }); filled.delete(key) }
      continue
    }
    if (y === 1 && !filled.has(`${x},0,${z}`)) continue
    const pick = roll(10)
    const item = pick < 5 ? pair[roll(2)] : pick < 7 ? joiners[roll(joiners.length)] : solids[roll(solids.length)]
    actions.push({ item: item.id, name: item.name, cell: [x, y, z], yaw: YAWS[roll(4)], side: roll(4), upper: roll(2) })
    filled.add(key)
  }
  return actions
}

async function play (b, actions) {
  const origin = [b.home[0] + 1, b.home[1] - 1, b.home[2] - 1]
  b.command(`fill ${origin[0] - 1} ${origin[1]} ${origin[2] - 1} ${origin[0] + 4} ${origin[1] + 3} ${origin[2] + 4} air`)
  b.command(`fill ${origin[0] - 1} ${origin[1]} ${origin[2] - 1} ${origin[0] + 4} ${origin[1]} ${origin[2] + 4} stone`)
  await b.sync()
  b.world.clear()
  // Stock sends command and break results at the end of a tick, and turns a player's head on
  // one: a marker set now is announced with or after all of that, and the round trip behind it
  // brings in the rest of the tick.
  const marker = [origin[0] - 1, origin[1], origin[2] - 1]
  let flips = 0
  const tick = async () => {
    const block = data.blocksByName[++flips % 2 ? 'glass' : 'stone']
    b.command(`setblock ${marker.join(' ')} ${block.name}`)
    await b.until(() => b.world.get(marker.join(',')) === block.defaultState)
    await b.sync()
  }
  let last = 0
  let facing
  for (const a of actions) {
    const [x, y, z] = a.dig ?? a.cell
    const at = { x: origin[0] + x, y: origin[1] + 1 + y, z: origin[2] + z }
    if (a.dig) { last = await b.dig(at); continue }
    b.hold(a.item)
    if (a.yaw !== facing) { b.look(facing = a.yaw, 30); await tick() }
    // Onto the floor or the block below; stock refuses what cannot stand there, on both sides.
    last = await b.click({ x: at.x, y: at.y - 1, z: at.z }, 1, a.upper)
  }
  if (last) await b.acked(last)
  await tick()
  const cells = new Map()
  for (let x = 0; x < 3; x++) for (let y = 0; y < 3; y++) for (let z = 0; z < 3; z++) {
    cells.set(`${x},${y},${z}`, b.world.get(`${origin[0] + x},${origin[1] + 1 + y},${origin[2] + z}`) ?? AIR)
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
  const dir = mkdtempSync(join(tmpdir(), 'connections-'))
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
    let done = 0
    console.log(`${artifact}: up`)
    await Promise.all(bots.map(async b => {
      while (next < scenarios.length) {
        const i = next++
        results[i] = await play(b, scenarios[i])
        if (++done % 10 === 0 || done === scenarios.length) console.log(`${artifact}: ${done}/${scenarios.length}`)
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
  const scenarios = picked.map(scenario)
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
  console.log(`${joiners.length} joining blocks, ${solids.length} solid neighbours; ${scenarios.length} scenarios, ${cells} cells (${filled} filled): ${cells - wrong} match stock, ${wrong} differ (${bad.length} scenarios)`)
  for (const b of bad.slice(0, Number(process.env.SHOW ?? 12))) console.log(picked[b.i], JSON.stringify(b.diffs.slice(0, 4)), JSON.stringify(b.actions.map(a => a.dig ? ['dig', ...a.dig] : [a.name, ...a.cell, a.yaw])))
  process.exitCode = wrong ? 1 : 0
}

main().catch(error => { console.error(error); process.exit(1) })
