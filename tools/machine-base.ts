// A machine-filled base for ATM10 in small modules, each placed by command and seen working on the real pack (2026-12-26): furnaces, hopper rings, redstone clocks,
// Mekanism, Ender IO, AE2, Actually Additions, Oritech, Modern Industrialization, Create, storage, pipes, a farm. Used by `machineBase` below, over RCON.
export type Module = { name: string; w: number; d: number; build: (p: (dx: number, dy: number, dz: number) => string) => string[]; look: [number, number, number][] };
const chest = (id: string, n = 27, count = 64) => `{Items:[${Array.from({ length: n }, (_, i) => `{Slot:${i}b,id:"${id}",count:${count}}`).join(",")}]}`;
const DIRS = [["east", 1, 0], ["west", -1, 0], ["south", 0, 1], ["north", 0, -1]] as const, back: any = { east: "west", west: "east", south: "north", north: "south" };
// a cube of endless power with a machine on each side, each fed by a hopper from a full chest
const fed = (name: string, cube: string, machines: string[], input: string): Module => ({ name, w: 5, d: 5, look: [[2, 0, 2], [3, 0, 2], [1, 0, 2], [2, 0, 3], [2, 0, 1]],
  build: (p) => [`setblock ${p(2, 0, 2)} ${cube}`, ...DIRS.flatMap(([f, x, z], i) => [`setblock ${p(2 + x, 0, 2 + z)} ${machines[i % machines.length].replace("FACE", f)}`, `setblock ${p(2 + x, 1, 2 + z)} minecraft:hopper[facing=down]`, `setblock ${p(2 + x, 2, 2 + z)} minecraft:chest${chest(input)}`])] });
export const modules: Module[] = [
  { name: "furnaces", w: 6, d: 1, look: [[0, 1, 0], [0, 0, 0]], build: (p) => Array.from({ length: 6 }, (_, i) => [`setblock ${p(i, 0, 0)} minecraft:hopper[facing=down]`, `setblock ${p(i, 1, 0)} minecraft:${["furnace", "blast_furnace", "furnace"][i % 3]}[facing=north]{Items:[{Slot:1b,id:"minecraft:coal_block",count:64}]}`, `setblock ${p(i, 2, 0)} minecraft:hopper[facing=down]`, `setblock ${p(i, 3, 0)} minecraft:barrel${chest("minecraft:raw_iron")}`]).flat() },
  { name: "hopper rings", w: 4, d: 2, look: [[0, 0, 0], [2, 0, 1]], build: (p) => [["east", 0, 0], ["east", 1, 0], ["east", 2, 0], ["south", 3, 0], ["west", 3, 1], ["west", 2, 1], ["west", 1, 1], ["north", 0, 1]].map(([f, x, z]) => `setblock ${p(+x, 0, +z)} minecraft:hopper[facing=${f}]{Items:[{Slot:0b,id:"minecraft:cobblestone",count:16},{Slot:1b,id:"minecraft:iron_ingot",count:16}]}`) },
  { name: "observer clocks", w: 4, d: 3, look: [[0, 0, 0]], build: (p) => [`fill ${p(0, -1, 0)} ${p(3, -1, 2)} minecraft:stone`, `setblock ${p(0, 0, 1)} minecraft:observer[facing=east]`, `setblock ${p(1, 0, 1)} minecraft:observer[facing=west]`, `setblock ${p(2, 0, 1)} minecraft:redstone_wire`, `setblock ${p(3, 0, 1)} minecraft:redstone_lamp`, `setblock ${p(2, 0, 0)} minecraft:piston[facing=up]`] },
  fed("mekanism", "mekanism:creative_energy_cube[facing=up]{energy_containers:[{Container:0b,stored:9223372036854775807L}],component_config:{config0:[I;4,4,4,4,4,4],eject0:1b}}", ["mekanism:enrichment_chamber[facing=FACE]{component_config:{config0:[I;1,1,1,1,1,1],config3:[I;1,1,1,1,1,1]}}", "mekanism:enrichment_chamber[facing=FACE]{component_config:{config0:[I;1,1,1,1,1,1],config3:[I;1,1,1,1,1,1]}}", "mekanism:energized_smelter[facing=FACE]{component_config:{config0:[I;1,1,1,1,1,1],config3:[I;1,1,1,1,1,1]}}", "mekanism:enrichment_chamber[facing=FACE]{component_config:{config0:[I;1,1,1,1,1,1],config3:[I;1,1,1,1,1,1]}}"], "minecraft:iron_ore"),
  fed("enderio", "immersiveengineering:capacitor_creative", ["enderio:alloy_smelter[facing=FACE]{Items:{Size:5,Items:[{Slot:4,id:\"enderio:basic_capacitor\",count:1}]}}", "enderio:sag_mill[facing=FACE]{Items:{Size:7,Items:[{Slot:6,id:\"enderio:basic_capacitor\",count:1}]}}"], "minecraft:raw_iron"),
  fed("ae2 grid", "ae2:creative_energy_cell", ["ae2:controller", "ae2:charger[facing=FACE]", "ae2:inscriber[facing=FACE]", "ae2:molecular_assembler"], "minecraft:iron_ingot"),
  fed("immersive", "immersiveengineering:capacitor_creative", ["actuallyadditions:crusher[facing=FACE]", "actuallyadditions:powered_furnace[facing=FACE]", "oritech:powered_furnace_block[facing=FACE]", "oritech:pulverizer_block[facing=FACE]"], "minecraft:raw_iron"),
  fed("modern industrialization", "modern_industrialization:creative_storage_unit", ["modern_industrialization:electric_macerator", "modern_industrialization:electric_furnace", "modern_industrialization:electric_compressor"], "minecraft:raw_iron"),
  { name: "create", w: 12, d: 3, look: [[0, 0, 1], [9, 0, 1], [4, 3, 1], [4, 0, 1]], build: (p) => [`setblock ${p(0, 0, 1)} create:creative_motor[facing=east]{ScrollValue:128}`, ...Array.from({ length: 8 }, (_, i) => `setblock ${p(1 + i, 0, 1)} create:${i % 2 ? "cogwheel" : "shaft"}[axis=x]`), `setblock ${p(9, 0, 1)} create:encased_fan[facing=east]`,
    `setblock ${p(2, 2, 1)} create:creative_motor[facing=east]{ScrollValue:128}`, `setblock ${p(3, 2, 1)} create:mechanical_press[facing=north]`, `setblock ${p(4, 2, 1)} create:mechanical_press[facing=north]`, `setblock ${p(3, 0, 2)} create:depot`] },
  { name: "refined storage", w: 4, d: 1, look: [[0, 0, 0], [1, 0, 0]], build: (p) => [`setblock ${p(0, 0, 0)} refinedstorage:creative_controller`, `setblock ${p(1, 0, 0)} refinedstorage:disk_drive`, `setblock ${p(2, 0, 0)} refinedstorage:interface`, `setblock ${p(3, 0, 0)} refinedstorage:grid`] },
  { name: "integrated dynamics", w: 3, d: 1, look: [[0, 0, 0], [1, 0, 0]], build: (p) => [`setblock ${p(0, 0, 0)} integrateddynamics:energy_battery_creative`, `setblock ${p(1, 0, 0)} integrateddynamics:cable`, `setblock ${p(2, 0, 0)} integrateddynamics:mechanical_squeezer`] },
  { name: "pneumatic", w: 4, d: 1, look: [[0, 0, 0], [1, 0, 0]], build: (p) => [`setblock ${p(0, 0, 0)} pneumaticcraft:creative_compressor`, `setblock ${p(1, 0, 0)} pneumaticcraft:pressure_tube`, `setblock ${p(2, 0, 0)} pneumaticcraft:pneumatic_dynamo`, `setblock ${p(3, 0, 0)} pneumaticcraft:charging_station`] },
  { name: "sophisticated", w: 4, d: 1, look: [[0, 0, 0]], build: (p) => [`setblock ${p(0, 0, 0)} sophisticatedstorage:controller`, `setblock ${p(1, 0, 0)} sophisticatedstorage:barrel`, `setblock ${p(2, 0, 0)} sophisticatedstorage:iron_barrel`, `setblock ${p(2, 1, 0)} minecraft:hopper[facing=down]{Items:[{Slot:0b,id:"minecraft:cobblestone",count:64}]}`] },
  { name: "bees and farm", w: 6, d: 6, look: [[0, 0, 0]], build: (p) => [`fill ${p(0, -1, 0)} ${p(5, -1, 5)} minecraft:farmland[moisture=7]`, `fill ${p(0, 0, 0)} ${p(5, 0, 5)} minecraft:wheat`, `setblock ${p(2, -1, 2)} minecraft:water`, `setblock ${p(0, 0, 0)} minecraft:beehive{honey_level:0}`] },
];

/** Every command of a base of 24 copies, in the loaded land from -96 to 96 at height `y` (first: `forceload add -96 -96 96 96`). */
export function machineBase(y = 200): string[] {
  const all: string[] = [];
  for (let col = 0; col < 12; col++) for (const from of [-92, 4]) {
    let z = from;
    for (const m of modules) { const x = -92 + col * 15, z0 = z; z += m.d + 2; all.push(...m.build((a, b, c) => `${x + a} ${y + b} ${z0 + c}`)); }
  }
  return all;
}
