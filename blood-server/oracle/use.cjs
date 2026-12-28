// Right-click oracle: every state of every block that reacts to a bare click, clicked by a real
// 1.21.1 client with an empty hand and with a block in it, on stock Mojang (to record) and on
// MC Hyper (to compare).
//   node use.cjs record <server-1.21.1.jar> <use-states.json>   writes ../../blood-rules/use_1211.blood
//   node use.cjs check  <mchyper-blood binary> <use-states.json>
// `use-states.json` comes from Support.java. Needs `bun install` in ../../blood-refract/e2e.
const { mkdtempSync, writeFileSync, readFileSync, rmSync } = require('node:fs')
const { tmpdir } = require('node:os')
const { join } = require('node:path')
const { data, rcon, start, bot, calm, stop } = require('./harness.cjs')

const [mode, artifact, list] = process.argv.slice(2)
if (!['record', 'check'].includes(mode) || !list) throw new Error('usage: use.cjs record|check <jar|binary> <use-states.json>')
const table = join(__dirname, '../../blood-rules/use_1211.blood')
const BOTS = 12
const AIR = 0
const DELTA = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]]
const CELLS = []
for (const dx of [-4, 0, 4]) for (const dz of [-4, 0, 4]) if (dx || dz) CELLS.push([dx, dz])
const STONE = data.blocksByName.stone.defaultState
const HELD = data.itemsByName.stone.id
const key = p => `${p[0]},${p[1]},${p[2]}`
const add = (a, b) => [a[0] + b[0], a[1] + b[1], a[2] + b[2]]

const blockOf = state => data.blocksArray.find(b => state >= b.minStateId && state <= b.maxStateId)
function describe (state) {
  const b = blockOf(state)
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

// A charged anchor blows up outside the Nether, and a dragon egg jumps somewhere random.
const skip = ([state, name]) => name === 'dragon_egg' || (name === 'respawn_anchor' && !describe(state).includes('charges=0'))

async function probe (b, jobs, out) {
  for (let at = 0; at < jobs.length; at += CELLS.length) {
    const cells = jobs.slice(at, at + CELLS.length).map(([state, , sides], i) => {
      const pos = [b.home[0] + CELLS[i][0], b.home[1] + 2, b.home[2] + CELLS[i][1]]
      // Click a side nothing has to stand on.
      const face = [1, 2, 3, 4, 5].find(f => !sides.includes(f)) ?? 1
      return { state, sides, pos, face, front: add(pos, DELTA[face]) }
    })
    const build = () => {
      for (const { state, sides, pos } of cells) {
        b.command(`fill ${pos[0] - 1} ${pos[1] - 1} ${pos[2] - 1} ${pos[0] + 1} ${pos[1] + 2} ${pos[2] + 1} air`)
        for (const side of new Set([0, ...sides])) b.command(`setblock ${add(pos, DELTA[side]).join(' ')} stone`)
        b.command(`setblock ${pos.join(' ')} ${describe(state)}`)
      }
    }
    const round = async item => {
      build()
      if (item === undefined) b.client.write('set_creative_slot', { slot: 36, item: { itemCount: 0 } })
      else b.hold(item)
      await b.sync()
      const before = cells.map(c => b.world.get(key(c.pos)) ?? AIR)
      let last
      for (const c of cells) last = await b.click({ x: c.pos[0], y: c.pos[1], z: c.pos[2] }, c.face, 1)
      await b.acked(last)
      await b.sync()
      await b.sync()
      return before
    }
    b.world.clear()
    b.look(0, 0)
    const before = await round(undefined)
    const bare = cells.map(c => b.world.get(key(c.pos)) ?? AIR)
    b.world.clear()
    await round(HELD)
    cells.forEach((c, i) => {
      // A state that will not stand in this arrangement says nothing.
      if (before[i] !== AIR) out(before[i], bare[i], (b.world.get(key(c.front)) ?? AIR) !== STONE, c.state)
    })
  }
}

const array = (name, type, values) => {
  const rows = []
  for (let i = 0; i < values.length; i += 16) rows.push(`    ${values.slice(i, i + 16).map(v => v + type).join(', ')},`)
  return `/// @derived net/minecraft/world/level/block/state/BlockBehaviour.useWithoutItem\nconst ${name}: [${type}; ${values.length}] = [\n${rows.join('\n')}\n]\n\n`
}
const numbers = (text, name) => {
  const body = new RegExp(`const ${name}: \\[\\w+; \\d+\\] = \\[([^\\]]*)\\]`).exec(text)[1]
  return [...body.matchAll(/(\d+)u\d+/g)].map(m => Number(m[1]))
}

function readTable () {
  const text = readFileSync(table, 'utf8')
  const [start, next, count, eats] = ['USE_START', 'USE_NEXT', 'USE_COUNT', 'USE_EATS'].map(n => numbers(text, n))
  const rows = new Map()
  start.forEach((state, at) => { for (let i = 0; i < count[at]; i++) rows.set(state + i, [next[at] + i, !!eats[at]]) })
  return rows
}

const propsOf = state => {
  const b = blockOf(state)
  let rest = state - b.minStateId
  const out = []
  for (let i = b.states.length - 1; i >= 0; i--) {
    const n = b.states[i].num_values
    out[i] = rest % n
    rest = Math.floor(rest / n)
  }
  return out
}
const stateOf = (b, values) => b.minStateId + values.reduce((id, v, i) => id * b.states[i].num_values + v, 0)

// Some states cannot be set up (a note block's instrument is whatever it stands on). One is filled
// in from the states of its block that differ only in properties a click never changes, and only
// when they all answer alike.
function infer (rows, states) {
  const blocks = new Map()
  for (const [state] of states) {
    const name = blockOf(state).name
    blocks.set(name, [...(blocks.get(name) ?? []), state])
  }
  let filled = 0
  for (const all of blocks.values()) {
    const seen = all.filter(s => rows.has(s))
    const changes = new Set()
    for (const s of seen) propsOf(rows.get(s)[0]).forEach((v, i) => { if (v !== propsOf(s)[i]) changes.add(i) })
    for (const state of all) {
      if (rows.has(state)) continue
      const mine = propsOf(state)
      const answers = new Map()
      for (const other of seen) {
        const theirs = propsOf(other)
        if (![...changes].every(i => theirs[i] === mine[i])) continue
        const after = propsOf(rows.get(other)[0])
        const next = stateOf(blockOf(state), mine.map((v, i) => changes.has(i) ? after[i] : v))
        answers.set(`${next}:${rows.get(other)[1]}`, [next, rows.get(other)[1]])
      }
      if (answers.size === 1) { rows.set(state, [...answers.values()][0]); filled++ }
    }
  }
  return filled
}

// Runs of `count` states from `start` that become `next` onwards.
function runs (rows) {
  const out = []
  for (const [state, [next, consumed]] of [...rows].sort((a, b) => a[0] - b[0])) {
    if (next === state && !consumed) continue
    const last = out.at(-1)
    if (last && state === last[0] + last[3] && next === last[1] + last[3] && +consumed === last[2]) last[3]++
    else out.push([state, next, +consumed, 1])
  }
  return out
}

// `release` holds [pressed state, ticks until it lets go].
function writeTable (rows, release) {
  const found = runs(rows)
  writeFileSync(table, `/// GENERATED by blood-server/oracle/use.cjs from a stock 1.21.1 server. Do not edit. @generated
///
/// What a bare right-click does, as runs of block state ids that move together, and how many
/// ticks each pressed button stays down; \`use.blood\` reads them.
///
/// @derived net/minecraft/world/level/block/state/BlockBehaviour.useWithoutItem
namespace mc_rules

${array('USE_START', 'u16', found.map(r => r[0]))}${array('USE_NEXT', 'u16', found.map(r => r[1]))}${array('USE_COUNT', 'u16', found.map(r => r[3]))}${array('USE_EATS', 'u8', found.map(r => r[2]))}${array('USE_PRESSED', 'u16', release.map(r => r[0]))}${array('USE_TICKS', 'u8', release.map(r => r[1]))}/// The run holding \`state\`: what it becomes and whether the click stops there.
///
/// @derived net/minecraft/world/level/block/state/BlockBehaviour.useWithoutItem
pub fn use_result_1211(state: u16) -> (u16, bool) {
    let lo: u64 = 0u64
    let hi: u64 = ${found.length}u64
    while lo + 1u64 < hi {
        let mid: u64 = (lo + hi) / 2u64
        if USE_START[mid] <= state { lo = mid } else { hi = mid }
    }
    if state < USE_START[lo] || state - USE_START[lo] >= USE_COUNT[lo] { return (state, false) }
    (USE_NEXT[lo] + (state - USE_START[lo]), USE_EATS[lo] == 1u8)
}

/// Ticks until a pressed button in \`state\` lets go; 0 for anything else.
///
/// @derived net/minecraft/world/level/block/ButtonBlock.press
pub fn release_ticks_1211(state: u16) -> i64 {
    for i in 0u64..${release.length}u64 {
        if USE_PRESSED[i] == state { return USE_TICKS[i].to_i64() }
    }
    0i64
}
`)
  return found.length
}

async function main () {
  const states = JSON.parse(readFileSync(list, 'utf8'))
  const only = process.env.ONLY?.split(',')
  const jobs = states.filter(s => !skip(s) && (!only || only.includes(s[1])))
  const dir = mkdtempSync(join(tmpdir(), 'use-'))
  let server, admin
  const bots = []
  process.once('SIGINT', () => { server?.proc.kill('SIGKILL'); rmSync(dir, { recursive: true, force: true }); process.exit(130) })
  try {
    server = await start(artifact, dir)
    process.once('exit', () => server.proc.kill('SIGKILL'))
    admin = rcon(server.rport)
    await admin.login()
    for (let i = 0; i < BOTS; i++) bots.push(await bot(i, server.port, admin, server.stock))
    await calm(admin)
    for (const b of bots) await b.tp()
    // Scheduled ticks would release a button before it is read; clicks are still handled.
    if (server.stock) await admin.run('tick freeze')
    const seen = new Map()
    let next = 0
    let done = 0
    await Promise.all(bots.map(async b => {
      while (next < jobs.length) {
        const from = next
        next += CELLS.length
        await probe(b, jobs.slice(from, from + CELLS.length), (state, after, consumed, asked) => {
          if (state === asked || !seen.has(state)) seen.set(state, [after, consumed])
        })
        done += CELLS.length
        if (done % 800 < CELLS.length) console.log(`${done}/${jobs.length}`)
      }
    }))
    if (mode === 'record') {
      // Pressed buttons let go after their own time; Support.java read it from the block.
      const release = states.filter(s => s[3] && describe(s[0]).includes('powered=true')).map(s => [s[0], s[3]])
      const clicked = seen.size
      const inferred = infer(seen, jobs)
      console.log(`wrote ${clicked} states clicked and ${inferred} inferred, ${writeTable(seen, release)} runs, ${release.length} buttons`)
    } else {
      const want = readTable()
      const bad = new Map()
      for (const [state, [after, consumed]] of seen) {
        const [next, eats] = want.get(state) ?? [state, false]
        if (after === next && consumed === eats) continue
        const name = blockOf(state).name
        const found = bad.get(name) ?? []
        found.push({ state: describe(state), stock: [describe(next), eats], ours: [describe(after), consumed] })
        bad.set(name, found)
      }
      const wrong = [...bad.values()].reduce((n, l) => n + l.length, 0)
      console.log(`${seen.size} states clicked: ${seen.size - wrong} match stock, ${wrong} differ (${bad.size} blocks)`)
      for (const [name, found] of [...bad].slice(0, Number(process.env.SHOW ?? 30))) console.log(name, found.length, JSON.stringify(found[0]))
      process.exitCode = wrong ? 1 : 0
    }
  } finally {
    await stop(server, admin, bots)
    rmSync(dir, { recursive: true, force: true })
  }
}

main().catch(error => { console.error(error); process.exit(1) })
