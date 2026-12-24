// Add every real vanilla block default to one column of a disposable copy of a real world.
// The copied column keeps its original coordinates, biomes and other sections. Nothing is
// patched into the server: its normal Anvil reader and chunk streaming path load this fixture.
const assert = require('node:assert/strict')
const { readFileSync, writeFileSync } = require('node:fs')
const { join } = require('node:path')
const { deflateSync, gunzipSync, inflateSync } = require('node:zlib')
const nbt = require('prismarine-nbt')

exports.addRegistryColumn = function (world, blocks) {
  const level = nbt.parseUncompressed(gunzipSync(readFileSync(join(world, 'level.dat')))).value.Data.value
  const x = level.SpawnX.value >> 4
  const z = level.SpawnZ.value >> 4
  const file = join(world, 'region', `r.${x >> 5}.${z >> 5}.mca`)
  const region = readFileSync(file)
  assert.equal(region.length % 4096, 0)
  const header = 4 * ((x & 31) + (z & 31) * 32)
  const offset = (region.readUInt32BE(header) >>> 8) * 4096
  assert.ok(offset >= 8192, 'the spawn column must be present in the real world')
  const codec = region[offset + 4]
  const stored = region.subarray(offset + 5, offset + 4 + region.readUInt32BE(offset))
  assert.ok(codec === 1 || codec === 2 || codec === 3, `unsupported source Anvil compression ${codec}`)
  const column = nbt.parseUncompressed(codec === 1 ? gunzipSync(stored) : codec === 2 ? inflateSync(stored) : stored)
  const sections = column.value.sections.value.value
  const sy = 10 // 160..175 stays inside the 1.12.2 height window too
  const previous = sections.findIndex(s => s.Y.value === sy)
  const biome = sections.find(s => s.biomes)?.biomes
  assert.ok(biome, 'the source column must have real biome data')
  const width = Math.max(4, Math.ceil(Math.log2(blocks.length)))
  const per = Math.floor(64 / width)
  const longs = Array(Math.ceil(4096 / per)).fill(0n)
  for (let i = 0; i < blocks.length; i++) longs[Math.floor(i / per)] |= BigInt(i) << BigInt(width * (i % per))
  const fixture = {
    Y: { type: 'byte', value: sy },
    biomes: biome,
    block_states: { type: 'compound', value: {
      palette: { type: 'list', value: { type: 'compound', value: blocks.map(b => ({ Name: nbt.string(`minecraft:${b.name}`) })) } },
      data: { type: 'longArray', value: longs.map(n => [Number(BigInt.asIntN(32, n >> 32n)), Number(BigInt.asIntN(32, n))]) }
    } }
  }
  if (previous >= 0) sections[previous] = fixture
  else sections.push(fixture)
  const compressed = deflateSync(nbt.writeUncompressed(column))
  const sectors = Math.ceil((compressed.length + 5) / 4096)
  const appended = Buffer.alloc(sectors * 4096)
  appended.writeUInt32BE(compressed.length + 1)
  appended[4] = 2
  compressed.copy(appended, 5)
  region.writeUInt32BE((region.length / 4096) * 256 + sectors, header)
  writeFileSync(file, Buffer.concat([region, appended]))
  return { x, z, y: sy * 16 }
}
