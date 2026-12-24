// End-to-end: a real 1.12.2 protocol client (mineflayer) through refract-proxy to a real 1.21.1
// server. Every pass is checked on the server over RCON, not only in the client.
// Usage: node showcase.js --port <proxy> --rcon <port> --rcon-password <pw> [--version 1.12.2]
const net = require('net')
const mineflayer = require('mineflayer')
const Vec3 = require('vec3')

const arg = (k, d) => { const i = process.argv.indexOf('--' + k); return i < 0 ? d : process.argv[i + 1] }
const version = arg('version', '1.12.2')
const port = Number(arg('port', 25610))
const name = 'show' + version.replace(/\./g, '')

function rcon () {
  const sock = net.connect(Number(arg('rcon', 25602)), '127.0.0.1')
  let buf = Buffer.alloc(0); const waiting = []
  sock.on('data', (d) => {
    buf = Buffer.concat([buf, d])
    while (buf.length >= 4 && buf.length >= buf.readInt32LE(0) + 4) {
      const n = buf.readInt32LE(0); const body = buf.subarray(12, n + 2).toString()
      buf = buf.subarray(n + 4); waiting.shift()?.(body)
    }
  })
  const send = (type, text) => new Promise((resolve) => {
    const body = Buffer.from(text); const out = Buffer.alloc(14 + body.length)
    out.writeInt32LE(10 + body.length, 0); out.writeInt32LE(1, 4); out.writeInt32LE(type, 8); body.copy(out, 12)
    waiting.push(resolve); sock.write(out)
  })
  return { login: () => send(3, arg('rcon-password', 'refract')), run: (c) => send(2, c), end: () => sock.end() }
}

let failed = 0
const check = (ok, what, detail = '') => { console.log(`${ok ? 'PASS' : 'FAIL'} ${version} ${what} ${detail}`); if (!ok) failed++ }
const label = (item) => {
  const n = item?.nbt?.value?.display?.value?.Name?.value
  if (!n) return item?.displayName
  try { return JSON.parse(n).text } catch { return n }
}

async function main () {
  const admin = rcon(); await admin.login()
  const bot = mineflayer.createBot({ host: '127.0.0.1', port, username: name, version })
  let explosion = null; let pack = null
  bot._client.on('explosion', (p) => { explosion = p })
  bot._client.on('resource_pack_send', (p) => { pack = p })
  bot.on('kicked', (r) => { console.log('kicked', JSON.stringify(r)); process.exit(1) })
  bot.on('error', (e) => console.log('client error', e.message))
  await new Promise((resolve) => bot.once('spawn', resolve))
  check(true, 'joined', bot.entity.position.toString())
  await admin.run(`gamemode survival ${name}`)
  await admin.run(`clear ${name}`)
  await admin.run(`kill @e[type=!player]`)
  const base = bot.entity.position.floored()
  // The client's heights are lifted by 64 on 1.12.2; the server's commands are not.
  const lift = version === '1.12.2' ? 64 : 0
  await admin.run(`tp ${name} ${base.x + 0.5} ${base.y - lift} ${base.z + 0.5}`)
  await bot.waitForTicks(30)
  const at = (dx, dy, dz) => new Vec3(base.x + dx, base.y + dy, base.z + dz)
  const srv = (v) => `${v.x} ${v.y - lift} ${v.z}`
  await admin.run(`fill ${srv(at(-3, 0, -3))} ${srv(at(3, 3, 3))} air`)

  // --- Wind Charge: held, named, thrown; the server spends it and the burst pushes back. ---
  await admin.run(`give ${name} minecraft:wind_charge 16`)
  await bot.waitForTicks(20)
  const charge = () => bot.inventory.items().find((i) => label(i) === 'Wind Charge' || i.name === 'wind_charge')
  check(!!charge(), 'holds a Wind Charge', charge() && `as ${charge().name}:${charge().metadata} "${label(charge())}" x${charge().count}`)
  if (charge()) {
    await bot.equip(charge(), 'hand')
    await bot.look(bot.entity.yaw, -Math.PI / 2, true)
    await bot.waitForTicks(5)
    const y0 = bot.entity.position.y; let top = y0
    const track = setInterval(() => { top = Math.max(top, bot.entity.position.y) }, 20)
    bot.activateItem()
    await bot.waitForTicks(30)
    clearInterval(track)
    const left = await admin.run(`clear ${name} minecraft:wind_charge 0`)
    check(/Found 15 /.test(left), 'server spent one Wind Charge', left)
    check(!!explosion, 'wind burst reached the client', explosion && `push y=${explosion.playerMotionY}`)
    check(top - y0 > 0.5, 'burst launched the player', `rose ${(top - y0).toFixed(2)} blocks`)
    await bot.waitForTicks(40)
  }
  await admin.run(`tp ${name} ${base.x + 0.5} ${base.y - lift} ${base.z + 0.5}`)
  await admin.run(`effect give ${name} minecraft:resistance 600 4`)
  await bot.waitForTicks(20)

  // --- Copper: seen as a block, held by name, and placed back as real copper. ---
  await admin.run(`setblock ${srv(at(2, 0, 0))} minecraft:copper_block`)
  await bot.waitForTicks(20)
  const seen = bot.blockAt(at(2, 0, 0))
  check(seen && seen.name !== 'air', 'sees a Copper block', seen && `as ${seen.name}:${seen.metadata}`)
  await admin.run(`give ${name} minecraft:copper_block 4`)
  await bot.waitForTicks(20)
  const copper = () => bot.inventory.items().find((i) => label(i) === 'Block of Copper' || i.name === 'copper_block')
  check(!!copper(), 'holds a Block of Copper', copper() && `as ${copper().name}:${copper().metadata}`)
  if (copper()) {
    await bot.equip(copper(), 'hand')
    await bot.waitForTicks(5)
    await bot.placeBlock(bot.blockAt(at(-2, -1, 0)), new Vec3(0, 1, 0)).catch(() => {})
    await bot.waitForTicks(20)
    const placed = await admin.run(`execute if block ${srv(at(-2, 0, 0))} minecraft:copper_block`)
    check(/passed/i.test(placed), 'placed real copper on the server', placed)
  }

  // --- Autocrafter: opened as a 3x3 window, filled with clicks, crafts on redstone. ---
  await admin.run(`clear ${name}`)
  const crafter = at(0, 0, 2)
  await admin.run(`setblock ${srv(crafter)} minecraft:crafter[orientation=north_up]`)
  await admin.run(`give ${name} minecraft:copper_ingot 9`)
  await bot.waitForTicks(20)
  const window = await Promise.race([bot.openBlock(bot.blockAt(crafter)), bot.waitForTicks(60).then(() => null)])
  check(!!window, 'opens the Autocrafter', window && `${window.type} "${JSON.stringify(window.title)}" ${window.slots.length} slots`)
  if (window) {
    const from = window.slots.findIndex((s, i) => i >= window.inventoryStart && s)
    await bot.clickWindow(from, 0, 0)
    await bot.waitForTicks(10)
    for (let slot = 0; slot < 9; slot++) { await bot.clickWindow(slot, 1, 0); await bot.waitForTicks(4) }
    await bot.waitForTicks(20)
    const data = await admin.run(`data get block ${srv(crafter)} Items`)
    check((data.match(/copper_ingot/g) || []).length === 9, 'server has 9 ingots in the grid', data.slice(0, 160))
    bot.closeWindow(window)
    await bot.waitForTicks(10)
    await admin.run(`setblock ${srv(at(0, 0, 3))} minecraft:redstone_block`)
    await bot.waitForTicks(60)
    const out = await admin.run(`data get block ${srv(crafter)} Items`)
    const got = await admin.run(`execute if entity @e[type=item,nbt={Item:{id:"minecraft:copper_block"}}]`)
    const inv = await admin.run(`clear ${name} minecraft:copper_block 0`)
    check(!/copper_ingot/.test(out) && (/passed/i.test(got) || /Found 1 /.test(inv)), 'crafted a Block of Copper', `${got} ${inv}`)
  }
  if (version === '1.12.2' && arg('pack', '') === 'yes') check(!!pack, 'was offered the resource pack', pack && `${pack.url} ${pack.hash}`)

  bot.quit(); admin.end()
  console.log(failed ? `${failed} failed` : 'all passed')
  process.exit(failed ? 1 : 0)
}
setTimeout(() => { console.log('FAIL timeout'); process.exit(1) }, 90000)
main().catch((e) => { console.log('FAIL', e.stack); process.exit(1) })
