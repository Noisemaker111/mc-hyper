// Every entity type, sound and recipe id of the 1.21.1 server, sent to a client of each version
// through refract-proxy. A stand-in 1.21.1 server does the sending; the judge is what Mojang ships
// (each version's registry report, sound assets and recipe files), never Refract's own tables.
const assert = require('node:assert/strict')
const { readFileSync, readdirSync } = require('node:fs')
const { spawn } = require('node:child_process')
const net = require('node:net')
const { homedir } = require('node:os')
const { join, resolve } = require('node:path')
const { createClient, createServer } = require('minecraft-protocol')
const mcData = require('minecraft-data')

const [proxyBinary] = process.argv.slice(2)
if (!proxyBinary) throw new Error('Usage: node parity.cjs <refract-proxy>')
const cache = process.env.REFRACT_CACHE ?? join(homedir(), '.cache/mchyper-refract')
const SERVER = '1.21.1'
const versions = require('./versions.cjs')
const renames = { grass: 'short_grass', short_grass: 'grass', scute: 'turtle_scute', turtle_scute: 'scute', chain: 'iron_chain', iron_chain: 'chain' }
// 1.12.2's names for mobs renamed since.
const legacyNames = { evoker: 'evocation_illager', vindicator: 'vindication_illager', illusioner: 'illusion_illager', iron_golem: 'villager_golem', snow_golem: 'snowman', zombified_piglin: 'zombie_pigman' }
// Before the flattening there are no registry reports, and mobs keep their numbers from 1.8 to 1.12.
const numeric = v => mcData(v).version.version <= 340
// 1.13 flattened its ids but has no registry report yet, and still numbers objects apart from mobs.
const unreported = v => !numeric(v) && mcData(v).version.version < 477
// The names 1.13's object numbering gives what the server calls otherwise.
const objectNames = { item: 'item_stack', area_effect_cloud: 'area_effect cloud', tnt: 'activated_tnt', end_crystal: 'endercrystal', arrow: 'tipped_arrow', fireball: 'fireball', small_fireball: 'firecharge', ender_pearl: 'thrown_enderpearl', falling_block: 'falling_objects', item_frame: 'item_frames', eye_of_ender: 'eye_of ender', potion: 'thrown_potion', experience_bottle: 'thrown_exp bottle', armor_stand: 'armorstand', evoker_fangs: 'evocation_fangs', fishing_bobber: 'fishing_hook' }
const bare = name => name.replace(/^minecraft:/, '')
const host = '127.0.0.1'
const correctProtocol = require('./correct-protocol.cjs')
const dumpPackets = require('./dump.cjs')

const reports = {}
function report (version, registry) {
  reports[version] ??= JSON.parse(readFileSync(join(cache, version, 'generated/reports/registries.json'), 'utf8'))
  const out = []
  for (const [name, { protocol_id: id }] of Object.entries(reports[version][`minecraft:${registry}`].entries)) out[id] = bare(name)
  return out
}
// 1.12.2 has no reports; minecraft-data records its ids.
function names (version, kind) {
  if (version === '1.8.9' && kind === 'sound') return Object.keys(JSON.parse(readFileSync(join(cache, version, 'sounds.json'), 'utf8'))).sort()
  if (!numeric(version) && !unreported(version)) return report(version, { entity: 'entity_type', sound: 'sound_event', item: 'item' }[kind])
  const data = mcData(version)
  const out = []
  // 1.13 numbers objects apart from mobs, under colliding ids.
  for (const e of { entity: data.entitiesArray.filter(e => e.type !== 'object'), sound: data.soundsArray ?? [], item: data.itemsArray }[kind]) out[e.id] = e.name
  // minecraft-data lists one sound registry per family.
  const family = { 1.9: '1.9.4', '1.9.2': '1.9.4', 1.11: '1.11.2', 1.12: '1.12.2', '1.12.1': '1.12.2', 1.13: '1.13.2', '1.13.1': '1.13.2' }[version]
  if (kind === 'sound' && family && !out.length) return names(family, kind)
  return out
}
const lookup = (list, name) => {
  const at = list.indexOf(name)
  return at >= 0 ? at : list.indexOf(renames[name])
}

function soundFiles (version) {
  const events = JSON.parse(readFileSync(join(cache, version, 'sounds.json'), 'utf8'))
  const done = new Map()
  function files (name, seen = new Set()) {
    if (done.has(name)) return done.get(name)
    const out = new Set()
    if (!seen.has(name)) {
      seen.add(name)
      for (const s of events[name]?.sounds ?? []) {
        if (typeof s === 'string') out.add(bare(s))
        else if (s.type === 'event') for (const f of files(bare(s.name), seen)) out.add(f)
        else out.add(bare(s.name))
      }
      done.set(name, out)
    }
    return out
  }
  return files
}

// Mojang's own recipe files: what every recipe id makes and takes.
function vanillaRecipes () {
  const root = join(cache, SERVER, 'vanilla/data/minecraft')
  const tags = new Map()
  const tag = name => {
    if (!tags.has(name)) {
      const { values } = JSON.parse(readFileSync(join(root, 'tags/item', `${name}.json`), 'utf8'))
      tags.set(name, values.flatMap(v => v.startsWith('#') ? tag(bare(v.slice(1))) : [bare(v)]))
    }
    return tags.get(name)
  }
  const ingredient = i => [i].flat().flatMap(o => o.tag ? tag(bare(o.tag)) : [bare(o.item)])
  return new Map(readdirSync(join(root, 'recipe')).map(file => {
    const r = JSON.parse(readFileSync(join(root, 'recipe', file), 'utf8'))
    const inputs = [...(r.ingredients ?? []), ...Object.values(r.key ?? {}), r.ingredient, r.template, r.base, r.addition].filter(Boolean)
    return [`minecraft:${file.slice(0, -5)}`, {
      type: r.type,
      result: r.result && { name: bare(r.result.id), count: r.result.count ?? 1 },
      inputs: new Set(inputs.flatMap(ingredient))
    }]
  }))
}

const text = value => {
  if (typeof value === 'string') {
    if (!value.startsWith('{') && !value.startsWith('"')) return value
    try { return text(JSON.parse(value)) } catch { return value }
  }
  if (value?.type === 'string' || value?.type === 'compound') return text(value.value)
  return value?.text ? text(value.text) : ''
}

const freePort = () => new Promise((resolve, reject) => {
  const s = net.createServer().once('error', reject).listen(0, host, () => { const { port } = s.address(); s.close(() => resolve(port)) })
})

/** What the stand-in server sends to every player that joins. */
function play (client, entities, sounds, recipes) {
  const login = mcData(SERVER).loginPacket
  client.write('login', { ...login, entityId: 1, enforcesSecureChat: false })
  client.write('position', { x: 0, y: 64, z: 0, yaw: 0, pitch: 0, flags: {}, teleportId: 1 })
  for (let id = 0; id < entities.length; id++) {
    const entityId = 1000 + id
    client.write('spawn_entity', { entityId, objectUUID: '00000000-0000-4000-8000-000000000000', type: id, x: 0, y: 64, z: 0, pitch: 0, yaw: 0, headPitch: 0, objectData: 0, velocity: { x: 0, y: 0, z: 0 } })
    client.write('entity_metadata', { entityId, metadata: [{ key: 2, type: 'optional_component', value: { type: 'string', value: `n${id}` } }] })
  }
  for (let id = 0; id < sounds.length; id++) {
    const sound = { soundId: id }
    client.write('sound_effect', { sound, soundCategory: 0, x: id * 8, y: 0, z: 0, volume: 1, pitch: 1, seed: [0, 0] })
    client.write('entity_sound_effect', { sound, soundCategory: 0, entityId: 1000 + id, volume: 1, pitch: 1, seed: [0, 0] })
  }
  client.writeRaw(recipes)
  // Unlock the whole book: from 1.21.2 a client only ever hears of unlocked recipes.
  client.write('unlock_recipes', { action: 0, craftingBookOpen: false, filteringCraftable: false, smeltingBookOpen: false, filteringSmeltable: false, blastFurnaceOpen: false, filteringBlastFurnace: false, smokerBookOpen: false, filteringSmoker: false, recipes1: [...vanillaRecipes().keys()], recipes2: [] })
  client.write('system_chat', { content: { type: 'string', value: 'end-of-registries' }, isActionBar: false })
  // A click in the book must reach the server as the recipe's name; say back what arrived.
  const say = value => client.write('system_chat', { content: { type: 'string', value }, isActionBar: false })
  client.on('craft_recipe_request', p => say(`asked ${p.recipe}`))
  client.on('displayed_recipe', p => say(`shown ${p.recipeId}`))
}

async function checkClicks (version, client, got) {
  const ids = [got.book[0], got.book[got.book.length - 1]].map(e => e.recipe.displayId)
  const heard = []
  await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error(`${version}: recipe clicks unanswered (${heard})`)), 10000)
    client.on('system_chat', p => {
      heard.push(text(p.content))
      if (heard.length === 2) { clearTimeout(timer); resolve() }
    })
    client.write('craft_recipe_request', { windowId: 0, recipeId: ids[0], makeAll: false })
    client.write('displayed_recipe', { recipeId: ids[1] })
  })
  assert.deepEqual(heard, [`asked ${got.sent[ids[0]]}`, `shown ${got.sent[ids[1]]}`], `${version}: recipe clicks`)
}

async function collect (version, port, sent) {
  const got = { spawned: new Map(), named: new Map(), sounds: new Map(), entitySounds: new Map(), recipes: null, errors: [], sent }
  const client = createClient({ host, port, version, username: 'p' + version.replaceAll('.', ''), auth: 'offline' })
  dumpPackets(client, version)
  await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error(`${version}: no end marker (${got.spawned.size} entities, ${got.sounds.size} sounds; ${got.errors[0] ?? 'no errors'})`)), 60000)
    client.on('error', e => got.errors.push(e.message.slice(0, 200)))
    client.on('end', why => { clearTimeout(timer); reject(new Error(`${version} disconnected: ${why} ${got.errors[0] ?? ''}`)) })
    client.on('packet', (p, meta) => {
      if (meta.name === 'chunk_batch_finished') client.write('chunk_batch_received', { chunksPerTick: 25 })
      if (meta.state !== 'play') return
      const n = meta.name
      if (n === 'spawn_entity' || n === 'spawn_entity_living' || n === 'named_entity_spawn') got.spawned.set(p.entityId - 1000, { packet: n, type: p.type })
      if (n === 'entity_metadata') {
        const custom = p.metadata.find(m => m.key === 2)
        if (custom) got.named.set(p.entityId - 1000, text(custom.value))
      }
      if (n === 'named_sound_effect' && version === '1.8.9') got.sounds.set(p.x / 8, names(version, 'sound').indexOf(p.soundName))
      if (n === 'spawn_entity_experience_orb') got.spawned.set(p.entityId - 1000, { packet: n })
      if (n === 'sound_effect') got.sounds.set(p.x / 8, p.soundId ?? p.sound?.soundId)
      // 1.19.x numbers this packet's sound from 1; before 1.19 it is the plain id.
      {
        const protocol = mcData(version).version.version
        if (n === 'entity_sound_effect') got.entitySounds.set(p.entityId - 1000, p.sound?.soundId ?? (protocol < 761 ? p.soundId : p.soundId - 1))
      }
      if (n === 'declare_recipes') {
        if (p.stoneCutterRecipes) got.workstations = p
        else got.recipes = p.recipes
      }
      if (n === 'recipe_book_add') got.book = p.entries
      if ((n === 'system_chat' || n === 'chat') && text(p.content ?? p.message) === 'end-of-registries') { clearTimeout(timer); resolve() }
    })
  })
  if (got.book) await checkClicks(version, client, got)
  client.removeAllListeners('end')
  client.end()
  assert.deepEqual(got.errors, [], `${version}: packets the client could not parse`)
  return got
}

function checkEntities (version, got) {
  const server = names(SERVER, 'entity')
  const theirs = names(version, 'entity')
  const standIns = []; const dropped = []
  let exact = 0
  server.forEach((name, id) => {
    const spawned = got.spawned.get(id)
    if (numeric(version)) {
      if (!spawned) { dropped.push(name); return }
      const category = mcData(SERVER).entitiesByName[name].category
      // The data files call evoker fangs a mob; every version spawns them as an object.
      const living = name !== 'evoker_fangs' && (category === 'Hostile mobs' || category === 'Passive mobs')
      assert.equal(spawned.packet === 'spawn_entity_living', living, `${version}: ${name} spawned by ${spawned.packet}`)
      // Objects have their own numbering on 1.12.2; only mobs are judged by id.
      if (!living) { exact++; return }
      const catalog = mcData('1.12.2').entitiesArray
      const mob = version === '1.8.9'
        ? mcData(version).entitiesArray.some(e => (e.internalId ?? e.id) === spawned.type) && catalog.find(e => e.type === 'mob' && (e.internalId ?? e.id) === spawned.type)
        : mcData(version).entitiesArray.find(e => e.type === 'mob' && (e.internalId ?? e.id) === spawned.type)
      assert.ok(mob, `${version} ${name}: unknown mob ${spawned.type}`)
      assert.equal(got.named.get(id), `n${id}`, `${version}: custom name of ${name}`)
      const known = legacyNames[name] ?? name
      const has = catalog.find(e => e.name === known)
      if (version === '1.8.9' ? has && mcData(version).entitiesArray.some(e => (e.internalId ?? e.id) === (has.internalId ?? has.id)) : mcData(version).entitiesArray.some(e => e.name === known)) {
        assert.equal(mob.name, known, `${version}: ${name} arrived as ${mob.name}`)
        exact++
      } else standIns.push(`${name}->${mob.name}`)
      return
    }
    assert.ok(spawned, `${version}: ${name} never spawned`)
    // 1.13 numbers objects apart from mobs.
    if (unreported(version) && spawned.packet === 'spawn_entity') {
      const object = mcData(version).entitiesArray.find(e => e.type === 'object' && e.name === (objectNames[name] ?? name))
      if (object) {
        assert.equal(spawned.type, object.id, `${version}: object ${name}`)
        exact++
      } else {
        standIns.push(`${name}->object ${spawned.type}`)
      }
      assert.equal(got.named.get(id), `n${id}`, `${version}: custom name of ${name}`)
      return
    }
    // Before 1.20.2 players have their own spawn packet, which names no type.
    if (spawned.packet === 'named_entity_spawn') spawned.type = theirs.indexOf('player')
    const same = lookup(theirs, name)
    if (same >= 0) {
      assert.equal(spawned.type, same, `${version}: ${name} arrived as ${theirs[spawned.type]}`)
      exact++
    } else {
      assert.ok(theirs[spawned.type], `${version} ${name}: invalid type ${spawned.type}`)
      standIns.push(`${name}->${theirs[spawned.type]}`)
    }
    assert.equal(got.named.get(id), `n${id}`, `${version}: custom name of ${name}`)
  })
  return { total: server.length, exact, standIns, dropped }
}

function checkSounds (version, got, sounds) {
  const server = names(SERVER, 'sound')
  const theirs = names(version, 'sound')
  const here = sounds(SERVER); const there = sounds(version)
  const shares = (a, b) => [...here(a)].some(f => there(b).has(f))
  // 1.12.2 hears positional sounds only: the server's entity form has no packet there.
  // Nor has 1.13, which gained it in 1.14.
  const forms = numeric(version) || unreported(version) ? [got.sounds] : [got.sounds, got.entitySounds]
  let exact = 0; let renamed = 0; const silent = []
  server.forEach((name, id) => {
    const same = lookup(theirs, name)
    for (const heard of forms) {
      const to = heard.get(id)
      if (same >= 0) assert.equal(to, same, `${version}: sound ${name} arrived as ${theirs[to]}`)
      else if (to !== undefined) assert.ok(shares(name, theirs[to]), `${version}: ${name} became unrelated ${theirs[to]}`)
    }
    if (same >= 0) exact++
    else if (forms[0].get(id) !== undefined) renamed++
    else {
      assert.ok(!theirs.some(t => shares(name, t)), `${version}: ${name} dropped though the client plays the same file`)
      silent.push(name)
    }
  })
  return { total: server.length, exact, renamed, silent }
}

// From 1.21.2 a client gets one numbered display per unlocked recipe; match them to Mojang's files by
// what they make and take.
function checkBook (version, got, recipes) {
  const theirs = names(version, 'item')
  const itemsByName = mcData(SERVER).itemsByName
  const slot = shown => {
    if (shown.type === 'empty' || shown.type === 'any_fuel') return []
    if (shown.type === 'composite') return shown.data.flatMap(slot)
    assert.equal(shown.type, 'item_stack', `${version}: ${shown.type} display`)
    const custom = shown.data.components?.find(c => c.type === 'item_name')?.data
    if (custom === undefined) return [theirs[shown.data.itemId]]
    return [Object.keys(itemsByName).find(n => itemsByName[n].displayName === text(custom))]
  }
  const known = names => names.map(n => renames[n] && !itemsByName[n] ? renames[n] : n)
  const kind = type => type.startsWith('crafting_') ? type : type.startsWith('smithing_') ? 'smithing' : type === 'stonecutting' ? 'stonecutter' : 'furnace'
  const paged = [...recipes].filter(([, r]) => !bare(r.type).startsWith('crafting_special_') && bare(r.type) !== 'crafting_decorated_pot' && bare(r.type) !== 'crafting_transmute')
  assert.ok(got.book, `${version}: no recipe book`)
  assert.equal(got.book.length, paged.length, `${version}: recipes in the book`)
  let results = 0; let inputs = 0
  const order = new Map(got.sent.map((id, at) => [at, id]))
  for (const { recipe } of got.book) {
    const id = order.get(recipe.displayId)
    const want = recipes.get(id)
    assert.ok(want, `${version}: display ${recipe.displayId} names no recipe`)
    const { type, data } = recipe.display
    assert.equal(type, kind(bare(want.type)), `${version} ${id}: display type`)
    const taken = [data.ingredients, data.ingredient, data.template, data.base, data.addition].flat().filter(Boolean).flatMap(slot)
    for (const name of known(taken)) assert.ok(want.inputs.has(name) || want.inputs.has(renames[name]), `${version} ${id}: takes ${name}`)
    assert.ok(!want.inputs.size || taken.length, `${version} ${id}: no ingredients`)
    inputs += taken.length
    if (want.result) {
      const [name] = known(slot(data.result))
      assert.ok(name === want.result.name || name === renames[want.result.name], `${version} ${id}: makes ${name}, not ${want.result.name}`)
      results++
    }
  }
  const cut = [...recipes.values()].filter(r => bare(r.type) === 'stonecutting').length
  assert.equal(got.workstations.stoneCutterRecipes.length, cut, `${version}: stonecutter offers`)
  return { total: recipes.size, translated: got.book.length, results, inputs }
}

function checkRecipes (version, got, recipes) {
  if (got.book) return checkBook(version, got, recipes)
  if (!got.recipes) return { total: recipes.size, translated: 0 }
  const theirs = names(version, 'item')
  // Stand-ins share display names (every smithing template is "Smithing Template"), so one is
  // identified by its resource-pack key, which must stand for one item across every recipe.
  const keys = new Map()
  const itemsByName = mcData(SERVER).itemsByName
  const slotName = (slot, expected, among) => {
    if (!slot || slot.present === false || slot.itemCount === 0) return null
    const custom = slot.nbtData?.value?.display?.value?.Name?.value ?? slot.components?.find(c => c.type === 'item_name')?.data
    if (custom === undefined) return theirs[slot.itemId]
    const key = slot.nbtData?.value?.CustomModelData?.value ?? slot.components.find(c => c.type === 'custom_model_data').data
    // A stand-in no recipe makes (an armadillo scute) has to carry the name of something taken here.
    if (!expected) {
      const known = keys.get(key) ?? [...among].find(n => itemsByName[n]?.displayName === text(custom))
      assert.ok(known, `${version}: unexpected stand-in ${text(custom)}`)
      return known
    }
    assert.equal(text(custom), itemsByName[expected].displayName, `${version}: stand-in name of ${expected}`)
    assert.equal(keys.get(key) ?? expected, expected, `${version}: resource-pack key ${key} stands for two items`)
    keys.set(key, expected)
    return expected
  }
  // A client is sent the recipes whose serializer it has; before 1.19.4 upgrades were `smithing`.
  // 1.13 has no report; its packet layout lists its serializers.
  const known = unreported(version)
    ? Object.keys(mcData(version).protocol.play.toClient.types.packet_declare_recipes[1][0].type[1].type[1].find(f => f.name === 'data').type[1].fields)
    : report(version, 'recipe_serializer')
  const serializer = type => !known.includes(type) && type === 'smithing_transform' && known.includes('smithing') ? 'smithing' : type
  const expected = [...recipes].filter(([, r]) => known.includes(serializer(bare(r.type)))).map(([id]) => id)
  assert.deepEqual(got.recipes.map(r => r.recipeId ?? r.name).sort(), expected.sort(), `${version}: recipe ids`)
  let results = 0; let inputs = 0
  // Learn every stand-in from what makes it before judging what takes it.
  for (const sent of got.recipes) {
    const want = recipes.get(sent.recipeId ?? sent.name)
    if (want.result && sent.data?.result) slotName(sent.data?.result, want.result.name)
  }
  for (const sent of got.recipes) {
    const id = sent.recipeId ?? sent.name
    const want = recipes.get(id)
    assert.equal(bare(sent.type), serializer(bare(want.type)), `${version} ${id}: serializer`)
    if (want.result && sent.data?.result) {
      const name = slotName(sent.data?.result, want.result.name)
      assert.ok(name === want.result.name || name === renames[want.result.name], `${version} ${id}: makes ${name}, not ${want.result.name}`)
      assert.equal(sent.data?.result.itemCount, want.result.count, `${version} ${id}: result count`)
      results++
    }
    const slots = []
    const walk = node => {
      if (Array.isArray(node)) node.forEach(walk)
      else if (node && ('itemCount' in node || 'present' in node)) slots.push(node)
    }
    walk([sent.data?.ingredients, sent.data?.ingredient, sent.data?.template, sent.data?.base, sent.data?.addition])
    const taken = slots.map(slot => slotName(slot, undefined, want.inputs)).filter(Boolean)
    for (const name of taken) assert.ok(want.inputs.has(name) || want.inputs.has(renames[name]), `${version} ${id}: takes ${name}`)
    if (want.inputs.size) assert.ok(taken.length, `${version} ${id}: no ingredients`)
    inputs += taken.length
  }
  return { total: recipes.size, translated: got.recipes.length, results, inputs }
}

// The recipe names in the order the stock server's packet lists them.
function sentOrder (packet) {
  const { createDeserializer } = require('minecraft-protocol')
  const parser = createDeserializer({ state: 'play', isServer: false, version: SERVER })
  return parser.parsePacketBuffer(packet).data.params.recipes.map(r => r.name)
}

async function main () {
  new Set([SERVER, ...versions]).forEach(correctProtocol)
  const capture = JSON.parse(readFileSync(join(cache, SERVER, 'capture.json'), 'utf8'))
  const recipePacket = Buffer.from(capture.recipes, 'hex')
  const sent = sentOrder(recipePacket)
  const recipes = vanillaRecipes()
  const entities = names(SERVER, 'entity'); const sounds = names(SERVER, 'sound')
  const soundCache = new Map()
  const soundsOf = v => soundCache.get(v) ?? soundCache.set(v, soundFiles(v)).get(v)
  const [serverPort, proxyPort] = [await freePort(), await freePort()]
  const server = createServer({ host, port: serverPort, version: SERVER, 'online-mode': false, maxPlayers: 20 })
  server.on('playerJoin', client => play(client, entities, sounds, recipePacket))
  await new Promise((resolve, reject) => server.once('listening', resolve).once('error', reject))
  const proxy = spawn(resolve(proxyBinary), ['--listen', `${host}:${proxyPort}`, '--server', `${host}:${serverPort}`], { stdio: ['ignore', 'inherit', 'pipe'] })
  try {
    await new Promise((resolve, reject) => {
      let log = ''
      proxy.once('exit', code => reject(new Error(`refract-proxy exited (${code}): ${log}`)))
      proxy.stderr.on('data', b => { log += b; if (log.includes('listening on')) resolve() })
    })
    const failures = []
    for (const version of versions) {
      try {
        const got = await collect(version, proxyPort, sent)
        const e = checkEntities(version, got)
        const s = checkSounds(version, got, soundsOf)
        const r = checkRecipes(version, got, recipes)
        console.log(`${version}: entities ${e.exact}/${e.total} same, ${e.standIns.length} stand-ins, ${e.dropped.length} not shown; sounds ${s.exact}/${s.total} same, ${s.renamed} by shared audio, ${s.silent.length} silent; recipes ${r.translated}/${r.total}${r.translated ? ` (${r.results} results and ${r.inputs} ingredient stacks checked)` : ' (not translated)'}`)
        if (process.env.PARITY_LIST) console.log(JSON.stringify({ standIns: e.standIns, dropped: e.dropped, silent: s.silent }))
      } catch (error) {
        failures.push(version)
        console.log(`${version}: FAILED ${error.message.slice(0, 600)}`)
      }
    }
    assert.deepEqual(failures, [], 'versions with a wrong id')
  } finally {
    proxy.removeAllListeners('exit')
    proxy.kill('SIGTERM')
    server.close()
  }
}

main().then(() => process.exit(0), error => { console.error(error); process.exit(1) })
