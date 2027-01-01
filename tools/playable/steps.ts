/**
 * What each step is: what the world holds as it starts, what is pressed on which tick, and which lines of the
 * comparison it is judged on. Everything else is the runner's (`step.ts`), the same for every step.
 */
export type Step = {
  /** Console commands once the player stands in the world. `{u}` is the player's name. */
  setup?: string[];
  /** Ticks and what is pressed on them, in vanilla's key names. */
  press?: [number, string][];
  /** Console commands on a tick of the step, for what happens to the player meanwhile. */
  during?: [number, string][];
  /** How many ticks are watched from the first press. */
  ticks: number;
  /** What is only compared as it ends up: where a cart is at any tick is the server's timing, where it stops is not. */
  settles?: string[];
  /** What a click changes here at once and the server then answers: whether the answer is there within the same tick or the
   *  next is its timing, so what is seen for no more than two ticks is left out of both. Clicks stand further apart. */
  fleeting?: string[];
  /** Stretches, from one tick to another, in which the server decides how far along they are. A number: they get on when
   *  it says so, a tick sooner or later, so only that many moves from there on are compared. Or its dice decide how fast
   *  they go, as a rocket burns and a spurred pig runs for as long as it rolls: then not where they are at each tick but
   *  how fast they went at most, or that they went faster than just before. */
  loose?: [number, number, number | "top speed" | "sped up"][];
  /** The client is stopped after the step and a new one joins: what that sends and then holds is compared as well. */
  again?: true;
  /** What each client wrote into its own `options.txt` is compared, line by line. */
  keeps?: true;
  /** What vanilla's own run has to show for the step to have happened at all: parts of its lines. */
  reach?: string[];
  /** `join`: everything sent until the player first reports where they stand. Otherwise what is sent and held while the step runs. */
  from?: "join";
};

/** The mouse put on a pixel of the 854 by 480 window and pressed there. */
const tap = (at: number, x: number, y: number): [number, string] => [at, `cursor:${x},${y} click:key.attack`];
/** The mouse on a slot of a container screen, given as that screen's own class places it, with its left corner moved by an open recipe book. */
const slot = (at: number, x: number, y: number, high = 166, wide = 176, moved = 0): [number, string] =>
  tap(at, (((427 - wide) >> 1) + moved + x + 8) * 2, (((240 - high) >> 1) + y + 8) * 2);
/** The same with the other button. */
const right = ([at, what]: [number, string]): [number, string] => [at, what.replace("key.attack", "key.use")];
const hold = (from: number, to: number, key: string): [number, string][] => [[from, `down:${key}`], [to, `up:${key}`]];

/** Every block that opens by itself and has no step of its own, with the screen it opens. */
const OPENING: [string, string][] = [["barrel", "ContainerScreen"], ["dispenser", "DispenserScreen"], ["dropper", "DispenserScreen"], ["hopper", "HopperScreen"],
  ["shulker_box", "ShulkerBoxScreen"], ["ender_chest", "ContainerScreen"], ["loom", "LoomScreen"], ["cartography_table", "CartographyTableScreen"], ["grindstone", "GrindstoneScreen"],
  ["stonecutter", "StonecutterScreen"], ["smithing_table", "SmithingScreen"], ["crafter", "CrafterScreen"], ["beacon", "BeaconScreen"]];

export const STEPS: Record<string, Step> = {
  join: { from: "join", ticks: 0 },
  spawn: { reach: ['sent play accept_teleportation|at least every second: true', 'holds dim "overworld"'], ticks: 40 },
  look: { reach: ['move_player_rot'], press: [[1, "turn:100,0"], [3, "turn:0,200"], [5, "turn:-333,-50"]], ticks: 32 },
  move: { reach: ['move_player_pos', 'player_command'], press: [...hold(1, 15, "key.forward"), ...hold(20, 22, "key.jump"), ...hold(36, 46, "key.sneak"), ...hold(38, 44, "key.left")], ticks: 60 },
  chop: {
    reach: ['player_action 02', 'holds items "[^"]*oak_log'],
    // A log at eye height, one block ahead: the player faces south.
    setup: ["tp {u} 0.5 -60 0.5 0 0", "setblock 0 -59 2 minecraft:oak_log"],
    press: [...hold(1, 80, "key.attack"), ...hold(85, 95, "key.forward")], ticks: 120,
  },
  mine: {
    reach: ['player_action 02', 'holds items "[^"]*cobblestone'],
    setup: ["tp {u} 0.5 -60 0.5 0 0", "setblock 0 -59 2 minecraft:stone", "item replace entity {u} hotbar.0 with minecraft:iron_pickaxe"],
    press: [[1, "click:key.hotbar.1"], ...hold(3, 30, "key.attack"), ...hold(35, 45, "key.forward")], ticks: 70,
  },
  craft: {
    // A log into the inventory's own grid, planks out of it, and then a table to craft at: by hand and from its recipe book.
    reach: ['holds items "[^"]*oak_planksx', 'holds items "[^"]*stickx4', 'holds items "[^"]*wooden_pickaxex1', 'sent play place_recipe', 'holds screen "CraftingScreen"'],
    setup: ["tp {u} 0.5 -60 0.5 0 0", "setblock 0 -59 2 minecraft:crafting_table", "item replace entity {u} hotbar.0 with minecraft:oak_log 4"],
    press: [[4, "click:key.inventory"], slot(10, 8, 142), slot(16, 98, 18), slot(22, 154, 28), slot(28, 154, 28), slot(34, 26, 142), [40, "click:key.inventory"],
      [50, "click:key.use"], slot(60, 26, 142), right(slot(66, 30, 17)), right(slot(72, 30, 35)), slot(78, 26, 142), slot(84, 124, 35), slot(90, 44, 142),
      tap(100, (125 + 5 + 10) * 2, (120 - 49 + 9) * 2), tap(120, 77 * 2, 80 * 2), slot(132, 124, 35, 166, 176, 77), slot(138, 62, 142, 166, 176, 77),
      [150, "click:key.escape"]], ticks: 165, fleeting: ["items"],
  },
  build: {
    reach: ['sent play use_item_on', 'holds items "36:cobblestonex14'],
    setup: ["tp {u} 0.5 -60 0.5 0 45", "item replace entity {u} hotbar.0 with minecraft:cobblestone 16"],
    press: [[1, "click:key.hotbar.1"], [4, "click:key.use"], [14, "click:key.use"]], ticks: 30,
  },
  containers: {
    // Apples out of a chest and stones into it; then every other block that opens, one after another where it stood.
    reach: [...OPENING.map(([, screen]) => `holds screen "${screen}"`), 'holds items "[^"]*applex5', 'holds items "36:cobblestonex16[^"]*applex5[^"]*"'],
    setup: ["tp {u} 0.5 -60 0.5 0 10", "item replace entity {u} hotbar.0 with minecraft:cobblestone 16", "setblock 0 -59 2 minecraft:chest[facing=north]{Items:[{Slot:0b,id:\"minecraft:apple\",count:10}]}"],
    press: [[2, "click:key.use"], right(slot(6, 8, 18, 168)), slot(9, 26, 143, 168), slot(12, 8, 143, 168), slot(15, 26, 18, 168), slot(18, 26, 18, 168), slot(21, 8, 143, 168), [24, "click:key.escape"],
      ...OPENING.flatMap((_, i): [number, string][] => [[35 + i * 15, "click:key.use"], [42 + i * 15, "click:key.escape"]])],
    during: [[27, "setblock 0 -59 2 minecraft:air"], ...OPENING.map(([block], i): [number, string] => [28 + i * 15, `setblock 0 -59 2 minecraft:${block}`])], ticks: 35 + OPENING.length * 15,
  },
  eat: {
    reach: ['holds food 20', 'holds items "[^"]*breadx3'],
    setup: ["item replace entity {u} hotbar.0 with minecraft:bread 4", "effect give {u} minecraft:hunger 3 200 true"],
    press: [[80, "click:key.hotbar.1"], ...hold(82, 125, "key.use")], ticks: 140,
  },
  sleep: {
    reach: ['holds screen "InBedChatScreen"'],
    setup: ["time set midnight", "tp {u} 0.5 -60 0.5 0 45", "setblock 0 -60 1 minecraft:red_bed[facing=south,part=foot]", "setblock 0 -60 2 minecraft:red_bed[facing=south,part=head]"],
    press: [[2, "click:key.use"]], ticks: 140,
  },
  death: { reach: ['holds screen "DeathScreen"'], during: [[5, "kill {u}"]], ticks: 40 },
  shield: {
    reach: ['sent play use_item ', 'release|player_action 05'],
    setup: ["item replace entity {u} weapon.offhand with minecraft:shield"],
    press: hold(5, 30, "key.use"), ticks: 45,
  },
  shoot: {
    reach: ['player_action 05', 'arrowx7'],
    setup: ["tp {u} 0.5 -60 0.5 0 -20", "item replace entity {u} hotbar.0 with minecraft:bow", "item replace entity {u} hotbar.1 with minecraft:arrow 8"],
    press: [[1, "click:key.hotbar.1"], ...hold(5, 30, "key.use")], ticks: 60,
  },
  potions: {
    reach: ['holds effects "0x0', 'glass_bottle'],
    setup: ["item replace entity {u} hotbar.0 with minecraft:potion[potion_contents={potion:\"minecraft:swiftness\"}]"],
    press: [[1, "click:key.hotbar.1"], ...hold(5, 47, "key.use")], ticks: 60,
  },
  totem: {
    reach: ['holds effects "[^"]*9x1'],
    setup: ["item replace entity {u} weapon.offhand with minecraft:totem_of_undying"],
    ticks: 40,
    during: [[5, "damage {u} 1000"]],
  },
  smelt: {
    // Raw iron and coal put in by hand, and the ingot taken out; then the two ovens that burn twice as fast.
    reach: ['holds screen "FurnaceScreen"', 'holds items "[^"]*iron_ingotx1', 'holds screen "BlastFurnaceScreen"', 'holds screen "SmokerScreen"'],
    setup: ["tp {u} 0.5 -60 0.5 0 0", "setblock 0 -59 2 minecraft:furnace[facing=north]", "item replace entity {u} hotbar.0 with minecraft:raw_iron 1", "item replace entity {u} hotbar.1 with minecraft:coal 2"],
    press: [[2, "click:key.use"], slot(6, 8, 142), slot(9, 56, 17), slot(12, 26, 142), slot(15, 56, 53), slot(240, 116, 35), slot(243, 44, 142), [246, "click:key.escape"],
      [255, "click:key.use"], [262, "click:key.escape"], [270, "click:key.use"], [277, "click:key.escape"]],
    during: [[249, "setblock 0 -59 2 minecraft:blast_furnace[facing=north]"], [265, "setblock 0 -59 2 minecraft:smoker[facing=north]"]], ticks: 285,
  },
  farm: {
    reach: ['wheat_seedsx3', 'bone_mealx3'],
    setup: ["tp {u} 0.5 -60 0.5 0 60", "setblock 0 -61 1 minecraft:farmland", "item replace entity {u} hotbar.0 with minecraft:wheat_seeds 4", "item replace entity {u} hotbar.1 with minecraft:bone_meal 4"],
    press: [[1, "click:key.hotbar.1"], [4, "click:key.use"], [14, "click:key.hotbar.2"], [18, "click:key.use"]], ticks: 35,
  },
  enchant: {
    // What an enchantment turns out to be is the server's dice, so it is held to one being made and paid for.
    reach: ['holds screen "EnchantmentScreen"', 'sent play container_button_click', 'holds level 29', 'holds items "[^"]*lapis_lazulix7'],
    setup: ["tp {u} 0.5 -60 0.5 0 0", "setblock 0 -59 2 minecraft:enchanting_table", "item replace entity {u} hotbar.0 with minecraft:iron_sword", "item replace entity {u} hotbar.1 with minecraft:lapis_lazuli 8", "experience set {u} 30 levels"],
    press: [[2, "click:key.use"], slot(6, 8, 142), slot(9, 15, 47), slot(12, 26, 142), slot(15, 35, 47), tap(25, (125 + 114) * 2, (37 + 23) * 2), [35, "click:key.escape"]], ticks: 45,
  },
  brew: {
    reach: ['holds screen "BrewingStandScreen"', 'holds items "[^"]*blaze_powderx1'],
    setup: ["tp {u} 0.5 -60 0.5 0 0", "setblock 0 -59 2 minecraft:brewing_stand", "item replace entity {u} hotbar.0 with minecraft:potion[potion_contents={potion:\"minecraft:water\"}]", "item replace entity {u} hotbar.1 with minecraft:nether_wart 2", "item replace entity {u} hotbar.2 with minecraft:blaze_powder 2"],
    press: [[2, "click:key.use"], slot(6, 8, 142), slot(9, 79, 58), slot(12, 44, 142), right(slot(15, 17, 17)), slot(18, 44, 142), slot(21, 26, 142), slot(24, 79, 17), slot(450, 79, 58), slot(453, 8, 142), slot(456, 79, 17), slot(459, 26, 142), [462, "click:key.escape"]], ticks: 475,
  },
  anvil: {
    // Two worn pickaxes made one, with a name typed for it, and paid for.
    reach: ['holds screen "AnvilScreen"', 'sent play rename_item', 'holds level (2[0-9]|1[0-9])', 'holds items "36:iron_pickaxex1"'],
    setup: ["tp {u} 0.5 -60 0.5 0 0", "setblock 0 -60 2 minecraft:stone", "setblock 0 -59 2 minecraft:anvil", "item replace entity {u} hotbar.0 with minecraft:iron_pickaxe[damage=200]", "item replace entity {u} hotbar.1 with minecraft:iron_pickaxe[damage=150]", "experience set {u} 30 levels"],
    press: [[2, "click:key.use"], slot(6, 8, 142), slot(9, 27, 47), slot(12, 26, 142), slot(15, 76, 47), [20, "type:_II"], slot(28, 134, 47), slot(31, 8, 142), [35, "click:key.escape"]], ticks: 45,
  },
  respawn: {
    reach: ['holds screen "DeathScreen"', 'sent play client_command 00'],
    during: [[5, "kill {u}"]],
    // A jump and a click beside the button do nothing; then the click on Respawn.
    press: [...hold(40, 42, "key.jump"), [44, "cursor:20,20"], [45, "click:key.attack"], [50, "cursor:426,284"], [52, "click:key.attack"]], ticks: 80,
  },
  fight: {
    reach: ['sent play interact'],
    setup: ["tp {u} 0.5 -60 0.5 0 0", "summon minecraft:husk 0.5 -60 2.5 {NoAI:1b}", "item replace entity {u} hotbar.0 with minecraft:iron_sword"],
    press: [[1, "click:key.hotbar.1"], [20, "click:key.attack"], [23, "click:key.attack"], [50, "click:key.attack"]], ticks: 70,
  },
  breed: {
    reach: ['sent play interact', 'wheatx3'],
    setup: ["tp {u} 0.5 -60 0.5 0 30", "summon minecraft:cow 0.5 -60 2.5 {NoAI:1b}", "item replace entity {u} hotbar.0 with minecraft:wheat 4"],
    press: [[1, "click:key.hotbar.1"], [10, "click:key.use"], [20, "click:key.use"]], ticks: 40,
  },
  trade: {
    reach: ['holds screen "MerchantScreen"', 'sent play select_trade', 'holds items "36:wheatx[0-9]+ 37:emeraldx1'],
    setup: ["tp {u} 0.5 -60 0.5 0 0", "item replace entity {u} hotbar.0 with minecraft:wheat 50", "summon minecraft:villager 0.5 -60 2.5 {NoAI:1b,VillagerData:{profession:\"minecraft:farmer\",level:2,type:\"minecraft:plains\"},Offers:{Recipes:[{buy:{id:\"minecraft:wheat\",count:20},sell:{id:\"minecraft:emerald\",count:1},maxUses:16}]}}"],
    press: [[10, "click:key.use"], tap(20, (75 + 49) * 2, (37 + 28) * 2), slot(25, 220, 37, 166, 276), slot(28, 126, 142, 166, 276), [34, "click:key.escape"]], ticks: 50,
  },
  boat: {
    reach: ['holds ride "boat"', 'paddle_boat', 'move_vehicle'],
    setup: ["tp {u} 0.5 -60 0.5 0 45", "item replace entity {u} hotbar.0 with minecraft:oak_boat"],
    press: [[1, "click:key.hotbar.1"], [5, "click:key.use"], [20, "click:key.use"], ...hold(30, 50, "key.forward"), ...hold(55, 57, "key.sneak")], ticks: 75,
  },
  chat: {
    reach: ['holds screen "ChatScreen"', 'sent play chat ', 'holds said "<Steve> hello there"', 'sent play chat_command', 'holds said "told"', 'holds title "big"'],
    press: [[2, "click:key.chat"], [5, "type:hello_there"], [7, "click:key.enter"], [20, "click:key.chat"], [23, "type:/me_waves"], [25, "click:key.enter"], [38, "click:key.chat"], [41, "click:key.escape"]],
    during: [[45, "tellraw {u} {\"text\":\"told\",\"color\":\"red\"}"], [50, "title {u} title {\"text\":\"big\"}"]],
    ticks: 65,
  },
  ride: {
    reach: ['holds ride "horse"', 'holds ride "pig"', 'holds ride "strider"', 'player_command', 'move_vehicle', 'sped up true'], settles: ["said", "items"],
    loose: [[5, 19, 0], [81, 84, 0], [115, 161, 18], [139, 157, "sped up"], [185, 215, 18]],
    setup: ["gamerule doMobLoot false", "tp {u} 0.5 -60 0.5 0 20",
      "summon minecraft:horse 0.5 -60 2.5 {NoAI:1b,Tame:1b,SaddleItem:{id:\"minecraft:saddle\",count:1},attributes:[{id:\"minecraft:generic.movement_speed\",base:0.2d},{id:\"minecraft:generic.jump_strength\",base:0.7d},{id:\"minecraft:generic.max_health\",base:20.0d}]}",
      "item replace entity {u} hotbar.1 with minecraft:carrot_on_a_stick", "item replace entity {u} hotbar.2 with minecraft:warped_fungus_on_a_stick"],
    press: [[1, "click:key.hotbar.1"], [5, "click:key.use"], ...hold(20, 40, "key.forward"), ...hold(45, 55, "key.jump"), ...hold(80, 82, "key.sneak"),
      [95, "click:key.hotbar.2"], [115, "click:key.use"], [140, "click:key.use"],
      [165, "click:key.hotbar.3"], [185, "click:key.use"]],
    during: [[100, "kill @e[type=!player]"], [101, "tp {u} 0.5 -60 0.5 0 20"], [103, "summon minecraft:pig 0.5 -60 2.5 {NoAI:1b,Saddle:1b}"],
      [155, "kill @e[type=!player]"], [156, "tp {u} 0.5 -60 0.5 0 20"], [160, "summon minecraft:strider 0.5 -60 2.5 {NoAI:1b,Saddle:1b}"]],
    ticks: 215,
  },
  fish: {
    reach: ['sent play use_item ', 'holds hook true'],
    setup: ["tp {u} 0.5 -60 0.5 0 20", "fill -3 -61 3 3 -61 9 minecraft:water", "item replace entity {u} hotbar.0 with minecraft:fishing_rod"],
    press: [[1, "click:key.hotbar.1"], [5, "click:key.use"], [60, "click:key.use"]], ticks: 80,
  },
  map: {
    reach: ['filled_map', 'holds map "[0-9]+ [^"]'], settles: ["map"],
    setup: ["tp {u} 0.5 -60 0.5 0 0", "item replace entity {u} hotbar.0 with minecraft:map"],
    press: [[1, "click:key.hotbar.1"], [5, "click:key.use"]], ticks: 160,
  },
  minecart: {
    reach: ['holds ride "minecart"', 'sent play use_item_on'], settles: ["pos"],
    // The first rail is powered against a block, which pushes the cart off; a block at the far end stops it.
    setup: ["fill 0 -60 2 0 -60 14 minecraft:rail[shape=north_south]", "setblock 0 -60 1 minecraft:stone", "setblock 0 -60 15 minecraft:stone",
      "tp {u} 2.5 -60 2.5 90 38", "item replace entity {u} hotbar.0 with minecraft:minecart"],
    press: [[1, "click:key.hotbar.1"], [5, "click:key.use"], [20, "click:key.use"], ...hold(200, 202, "key.sneak")],
    during: [[40, "setblock 0 -61 2 minecraft:redstone_block"], [41, "setblock 0 -60 2 minecraft:powered_rail[shape=north_south,powered=true]"]], ticks: 220,
  },
  elytra: {
    reach: ['holds glide true', 'firework_rocketx3', 'top speed 1\\.[5-9]'], loose: [[60, 100, "top speed"]],
    setup: ["setblock 0 -1 0 minecraft:stone", "item replace entity {u} armor.chest with minecraft:elytra", "item replace entity {u} hotbar.0 with minecraft:firework_rocket[fireworks={flight_duration:1b}] 4", "tp {u} 0.5 0 0.5 0 0"],
    press: [[1, "click:key.hotbar.1"], ...hold(3, 12, "key.forward"), ...hold(16, 18, "key.jump"), [30, "turn:0,-60"], [40, "turn:100,60"], [60, "click:key.use"]], ticks: 100,
  },
  nether: {
    // How soon the ground is there on arrival is the server's timing.
    reach: ['holds dim "the_nether"', 'flint_and_steel'], settles: ["said", "items"], loose: [[40, 460, 0]],
    setup: ["fill -1 -61 2 2 -57 2 minecraft:obsidian", "fill 0 -60 2 1 -58 2 minecraft:air", "tp {u} 0.5 -60 0.5 0 42", "item replace entity {u} hotbar.0 with minecraft:flint_and_steel"],
    press: [[1, "click:key.hotbar.1"], [5, "click:key.use"], ...hold(15, 21, "key.forward")], ticks: 500,
  },
  end: {
    reach: ['holds dim "the_end"', 'holds screen "WinScreen"', 'client_command 00'], settles: ["said", "level", "items"], loose: [[14, 145, 0]],
    setup: ["tp {u} 0.5 -60 0.5 0 0", "setblock 0 -60 2 minecraft:end_portal"],
    // The dragon dies, and a way home is set down by where they arrive, which is on the far platform.
    press: [...hold(3, 9, "key.forward"), ...hold(460, 466, "key.forward"), [560, "click:key.escape"]],
    during: [[150, "execute in minecraft:the_end run kill @e[type=minecraft:ender_dragon]"], [440, "execute in minecraft:the_end run setblock 98 49 0 minecraft:end_portal"]], ticks: 640,
  },
  rejoin: {
    reach: ['holds items "[^"]*36:cobblestonex15', 'holds slot 2', 'then holds pos'], again: true,
    setup: ["tp {u} 0.5 -60 0.5 0 45", "item replace entity {u} hotbar.0 with minecraft:cobblestone 16", "item replace entity {u} armor.head with minecraft:iron_helmet", "effect give {u} minecraft:night_vision infinite 1", "experience set {u} 7 levels"],
    press: [[1, "click:key.hotbar.1"], [4, "click:key.use"], ...hold(8, 14, "key.back"), [18, "click:key.hotbar.3"]], ticks: 60,
  },
  options: {
    // Every screen is opened and every button and bar pressed with the mouse, at the same pixels in both.
    reach: ['client_information', 'holds screen "VideoSettingsScreen"', 'keeps autoJump:true', 'keeps modelPart_cape:false', 'keeps toggleCrouch:true', 'keeps fov:(?!0.0)', 'keeps renderDistance:(?!12)', 'keeps soundCategory_master:(?!1.0)', 'keeps bobView:false', 'then sent configuration client_information'], keeps: true, again: true,
    setup: ["tp {u} 0.5 -60 0.5 0 0", "setblock 0 -60 3 minecraft:stone"],
    press: [[2, "click:key.escape"], tap(4, 300, 300), tap(6, 330, 78),
      tap(8, 200, 194), tap(10, 260, 94), tap(12, 260, 144), tap(14, 580, 244), tap(16, 426, 448),
      tap(18, 500, 290), tap(20, 260, 94), tap(22, 580, 94), tap(24, 200, 244), tap(26, 426, 448),
      tap(28, 500, 242), tap(30, 260, 144), tap(32, 260, 194), tap(34, 426, 448),
      tap(36, 200, 242), tap(37, 580, 194), tap(38, 500, 344), tap(39, 580, 394), tap(40, 426, 448),
      tap(41, 500, 194), tap(42, 260, 94), tap(43, 426, 448),
      tap(44, 500, 338), tap(45, 580, 444),
      tap(46, 426, 448), tap(48, 426, 156),
      // What was set is then how they walk: up onto the stone by itself, and sneaking until the key is pressed again.
      ...hold(55, 85, "key.forward"), [90, "click:key.sneak"], ...hold(95, 110, "key.back"), [115, "click:key.sneak"]], ticks: 130,
  },
};
