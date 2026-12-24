// Block placement oracle: every item, placed by a real 1.21.1 protocol client on every face, from
// every facing, through stock Mojang (to record) and through MC Hyper (to compare).
//   node placement.cjs record <server-1.21.1.jar>      writes ../mc-proto/placement_1211.blood
//   node placement.cjs check  <mchyper-blood binary>   replays against MC Hyper, exits 1 on a mismatch
// Needs `bun install` in ../../blood-refract/e2e. `ONLY=bricks,oak_stairs` narrows a check.
const { mkdtempSync, writeFileSync, readFileSync, rmSync } = require('node:fs')
const { tmpdir } = require('node:os')
const { join } = require('node:path')
const { data, rcon, start, bot, calm, stop } = require('./harness.cjs')

const [mode, artifact] = process.argv.slice(2)
if (!['record', 'check'].includes(mode) || !artifact) throw new Error('usage: placement.cjs record|check <jar|binary>')
const table = join(__dirname, '../mc-proto/placement_1211.blood')
const BOTS = 12

// Context order is the table's index: faces 0,1 (down, up) x yaw x pitch, then faces 2..5 x yaw x
// pitch x cursor half.
const YAWS = [0, 90, 180, -90]
const PITCHES = [-70, 0, 70]
const contexts = []
for (let face = 0; face < 6; face++) {
  for (const yaw of YAWS) for (const pitch of PITCHES) {
    for (const half of face < 2 ? [0] : [0, 1]) contexts.push({ face, yaw, pitch, half })
  }
}
// What a block item may need under it. The first that makes it place wins.
const SUPPORTS = ['stone', 'farmland', 'sand', 'grass_block', 'soul_sand', 'dirt', 'netherrack', 'crimson_nylium', 'mycelium', 'end_stone', 'water']
// Items that change blocks without being a block: the server handles them itself.
const NOT_BLOCKS = /(_spawn_egg|_boat|_raft|_bucket|bucket|_hoe|_shovel|_axe|_pickaxe|_sword|minecart)$|^(flint_and_steel|fire_charge|bone_meal|armor_stand|end_crystal|ender_eye|firework_rocket|item_frame|glow_item_frame|painting|lead|brush|shears|honeycomb|glass_bottle|potion|splash_potion|lingering_potion|debug_stick)$/

const DELTA = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]]
const CELLS = []
for (const dx of [-3, 0, 3]) for (const dz of [-3, 0, 3]) if (dx || dz) CELLS.push([dx, dz])
const EXTRA = [[0, 1, 0], [1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1]]

const AIR = 0
const key = p => `${p[0]},${p[1]},${p[2]}`
const add = (a, b) => [a[0] + b[0], a[1] + b[1], a[2] + b[2]]

// Places `jobs` (item, context, support) eight at a time and reports what each cell became.
async function place (b, admin, jobs, out) {
  let last
  for (let at = 0; at < jobs.length;) {
    const first = jobs[at]
    const view = contexts[first.context]
    const batch = []
    while (at < jobs.length && batch.length < CELLS.length) {
      const c = contexts[jobs[at].context]
      if (jobs[at].item !== first.item || jobs[at].support !== first.support || c.yaw !== view.yaw || c.pitch !== view.pitch) break
      batch.push(jobs[at++])
    }
    const cells = batch.map((job, i) => {
      const c = contexts[job.context]
      const cell = [b.home[0] + CELLS[i][0], b.home[1] + 2, b.home[2] + CELLS[i][1]]
      const d = DELTA[c.face]
      const support = [cell[0] - d[0], cell[1] - d[1], cell[2] - d[2]]
      return { job, c, cell, support }
    })
    // Rebuild the supports, emptying the space around each cell first. Everything goes down the
    // bot's own connection, so the server handles it in this order without waiting in between.
    for (const { cell, support, c } of cells) {
      b.command(`fill ${cell[0] - 1} ${cell[1] - 1} ${cell[2] - 1} ${cell[0] + 1} ${cell[1] + 2} ${cell[2] + 1} air`)
      const under = c.face === 1 ? first.support : 'stone'
      if (under === 'water') b.command(`setblock ${cell[0]} ${cell[1] - 2} ${cell[2]} stone`)
      b.command(`setblock ${support[0]} ${support[1]} ${support[2]} ${under === 'farmland' ? 'farmland[moisture=7]' : under}`)
    }
    b.hold(first.item)
    b.look(view.yaw, view.pitch)
    await b.sync()
    b.world.clear()
    if (process.env.TRACE) console.log(Date.now() % 100000, b.name, 'click', first.item, first.support, view.yaw, view.pitch)
    for (const { c, support } of cells) last = await b.click({ x: support[0], y: support[1], z: support[2] }, c.face, c.half)
    await b.acked(last)
    await b.sync()
    await b.sync()
    for (const { job, cell, support } of cells) {
      const state = b.world.get(key(cell)) ?? AIR
      const extras = []
      if (state !== AIR) {
        for (const e of EXTRA) {
          const p = add(cell, e)
          const s = b.world.get(key(p))
          if (s !== undefined && s !== AIR && key(p) !== key(support)) extras.push([...e, s])
        }
      }
      out(job, state, extras)
    }
  }
}

const spec = (state, extras) => [state, ...extras.flatMap(e => e)].join(':')
const rle = values => {
  const out = []
  for (let i = 0; i < values.length;) {
    let n = 1
    while (i + n < values.length && values[i + n] === values[i]) n++
    out.push(n === 1 ? values[i] : `${n}*${values[i]}`)
    i += n
  }
  return out.join(' ')
}
const unrle = words => words.flatMap(w => {
  const [a, b] = w.split('*')
  return b === undefined ? [a] : Array(Number(a)).fill(b)
})

function readTable () {
  const rows = new Map()
  for (const m of readFileSync(table, 'utf8').matchAll(/(?:^|r#")P (\d+) (\S+) ([^\n]+)/gm)) {
    rows.set(Number(m[1]), { support: m[2].split(',')[0], values: unrle(m[3].split(' ')) })
  }
  return rows
}

async function main () {
  const dir = mkdtempSync(join(tmpdir(), 'placement-'))
  let server, admin
  const bots = []
  process.once('SIGINT', () => { server?.proc.kill('SIGKILL'); rmSync(dir, { recursive: true, force: true }); process.exit(130) })
  try {
    server = await start(artifact, dir)
    process.once("exit", () => server.proc.kill("SIGKILL"))
    console.log('server up')
    admin = rcon(server.rport)
    await admin.login()
    for (let i = 0; i < BOTS; i++) bots.push(await bot(i, server.port, admin, server.stock))
    if (mode === 'record') await calm(admin)
    console.log('bots joined')
    for (const b of bots) await b.tp()
    console.log('bots placed')
    const only = process.env.ONLY?.split(',')
    const items = data.itemsArray.filter(i => i.id && !NOT_BLOCKS.test(i.name) && (!only || only.includes(i.name)))
    const share = async (list, work) => {
      let next = 0
      await Promise.all(bots.map(async b => { while (next < list.length) await work(b, list[next++]) }))
    }
    if (mode === 'record') {
      // First find what each item places on. Stone takes most; the rest are tried on every other
      // support, because a sapling that refuses stone takes dirt, farmland and grass alike.
      const support = new Map()
      for (const under of SUPPORTS) {
        const open = items.filter(i => under === 'stone' || support.get(i.id)?.[0] !== 'stone')
        await share(open, async (b, item) => {
          const probes = contexts.map((c, context) => ({ c, context })).filter(x => x.c.yaw === 0 && x.c.pitch === 0 && x.c.half === 0 && (under === 'stone' || x.c.face === 1))
          let placed = false
          await place(b, admin, probes.map(p => ({ item: item.id, context: p.context, support: under })), (job, state) => { placed ||= state !== AIR })
          if (placed) support.set(item.id, [...(support.get(item.id) ?? []), under])
        })
        console.log(`${under}: ${support.size} block items so far`)
      }
      const rows = new Map()
      await share(items.filter(i => support.has(i.id)), async (b, item) => {
        const values = Array(contexts.length)
        const jobs = contexts.map((c, context) => ({ item: item.id, context, support: support.get(item.id)[0] }))
        jobs.sort((x, y) => { const p = contexts[x.context]; const q = contexts[y.context]; return p.yaw - q.yaw || p.pitch - q.pitch || x.context - y.context })
        await place(b, admin, jobs, (job, state, extras) => { values[job.context] = spec(state, extras) })
        rows.set(item.id, `P ${item.id} ${support.get(item.id).join(',')} ${rle(values)}`)
      })
      const lines = [...rows.keys()].sort((a, b) => a - b).map(id => rows.get(id))
      const parts = []
      for (const line of lines) {
        if (!parts.length || parts.at(-1).length + line.length > 30000) parts.push('')
        parts[parts.length - 1] += line + '\n'
      }
      writeFileSync(table, `/// GENERATED by ../oracle/placement.cjs from a stock 1.21.1 server. Do not edit.
///
/// One row per block item: its id, the block it needs under it, and what stock places for each of
/// the ${contexts.length} click contexts, as \`state[:dx:dy:dz:state]\` with \`n*\` runs.
///
/// @derived net/minecraft/world/item/BlockItem.place
namespace mc_proto

${parts.map((p, i) => `/// @derived net/minecraft/world/item/BlockItem.place\npriv const PLACEMENT_${i}: str = r#"${p}"#`).join('\n\n')}

/// @derived net/minecraft/world/item/BlockItem.place
pub fn placement_parts_1211() -> Vec<str> {
    let parts: Vec<str> = []
${parts.map((_, i) => `    parts.push(PLACEMENT_${i}.clone())`).join('\n')}
    parts
}
`)
      console.log(`wrote ${lines.length} block items x ${contexts.length} contexts`)
    } else {
      const rows = readTable()
      const wanted = items.filter(i => rows.has(i.id))
      const bad = new Map()
      let total = 0
      await share(wanted, async (b, item) => {
        const row = rows.get(item.id)
        const jobs = contexts.map((c, context) => ({ item: item.id, context, support: row.support }))
        jobs.sort((x, y) => { const p = contexts[x.context]; const q = contexts[y.context]; return p.yaw - q.yaw || p.pitch - q.pitch || x.context - y.context })
        await place(b, admin, jobs, (job, state, extras) => {
          total++
          const got = spec(state, extras)
          if (got !== row.values[job.context]) {
            const list = bad.get(item.name) ?? []
            list.push({ context: contexts[job.context], stock: row.values[job.context], got })
            bad.set(item.name, list)
          }
        })
      })
      const wrong = [...bad.values()].reduce((n, l) => n + l.length, 0)
      console.log(`${wanted.length} block items, ${total} placements: ${total - wrong} match stock, ${wrong} differ (${bad.size} items)`)
      for (const [name, list] of [...bad].slice(0, 25)) console.log(name, list.length, JSON.stringify(list[0]))
      process.exitCode = wrong ? 1 : 0
    }
  } finally {
    await stop(server, admin, bots)
    rmSync(dir, { recursive: true, force: true })
  }
}

main().catch(error => { console.error(error); process.exit(1) })
