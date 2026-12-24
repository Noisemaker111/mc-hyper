// minecraft-protocol takes its numbering from minecraft-data, which is wrong for some registries
// (1.20.6 and 1.21.1 recipe serializers among them). Give it Mojang's before it compiles a
// protocol, from the registry report gen/stock.ts keeps for the version.
const { readFileSync } = require('node:fs')
const { homedir } = require('node:os')
const { join } = require('node:path')
const mcData = require('minecraft-data')

const cache = process.env.REFRACT_CACHE ?? join(homedir(), '.cache/mchyper-refract')
const bare = name => name.replace(/^minecraft:/, '')

module.exports = function correctProtocol (version) {
  // Before the flattening there are no registry reports.
  if (mcData(version).version.version < 477) return
  const reports = JSON.parse(readFileSync(join(cache, version, 'generated/reports/registries.json'), 'utf8'))
  const real = ['recipe_serializer', 'particle_type'].map(registry => {
    const out = []
    for (const [name, { protocol_id: id }] of Object.entries(reports[`minecraft:${registry}`].entries)) out[id] = bare(name)
    return out
  })
  const fix = node => {
    if (!node || typeof node !== 'object') return
    if (Array.isArray(node) && node[0] === 'mapper') {
      for (const names of real) {
        const values = Object.values(node[1].mappings)
        if (values.length >= 8 && values.filter(v => names.includes(bare(v))).length >= 0.7 * Math.max(values.length, names.length)) {
          const prefix = values[0].startsWith('minecraft:') ? 'minecraft:' : ''
          node[1].mappings = Object.fromEntries(names.map((n, id) => [id, prefix + n]))
        }
      }
    }
    Object.values(node).forEach(fix)
  }
  fix(mcData(version).protocol)
  // 1.21.3's data reads a banner layer's pattern as a sound.
  const layer = mcData(version).protocol.types.BannerPatternLayer?.[1].find(f => f.name === 'pattern')
  if (layer?.type === 'ItemSoundHolder') layer.type = ['registryEntryHolder', { baseName: 'patternId', otherwise: { name: 'data', type: 'BannerPattern' } }]
  // PotionContents has no custom name before 1.21.2.
  if (mcData(version).version.version < 768) {
    const fields = mcData(version).protocol.types.SlotComponent?.[1].find(f => f.name === 'data')?.type[1].fields
    const potion = fields?.potion_contents
    if (potion) potion[1] = potion[1].filter(f => f.name !== 'customName')
  }
}
