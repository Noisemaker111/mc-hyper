import java.io.*;
import java.nio.file.*;
import java.util.*;
import java.util.zip.GZIPOutputStream;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ThreadedLevelLightEngine;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.structure.BoundingBox;

/** A few blocks in the open air, high over the flat ground, what is asked of them, and what vanilla did to them.
 *  A family is two files: `.asked`, where a line `S` lays a scene out and the lines `Q` after it ask of it, and `.said`, one line for
 *  each `Q`. A `Q` begins with the thing on the list it is about, or several with `+` between, when what was asked runs them all. */
final class Scene {
    /** The middle, in a chunk that ticks with nobody near, and how far a scene may reach from it. */
    static BlockPos MID = new BlockPos(16, 200, 16);
    static int DOWN = 6, UP = 38;
    /** Whether light is waited for; only where something reads it. */
    static boolean lights = true;
    /** Asks from another height: some mobs come only below the sea. What was laid before is cleared first. */
    static void raise(int y) throws Exception { clear(); MID = new BlockPos(16, y, 16); Watch.AT = new net.minecraft.world.phys.Vec3(16.5, y, 16.5); flat(DOWN, UP); last = ""; }
    /** Looks over fewer layers, for a family whose scenes are flat. */
    static void flat(int down, int up) { DOWN = down; UP = up; LOW = MID.getY() - down; HIGH = MID.getY() + up; was = new BlockState[(HIGH - LOW + 1) * 1024]; }
    static final int QUIET = Block.UPDATE_CLIENTS | Block.UPDATE_KNOWN_SHAPE | Block.UPDATE_SUPPRESS_DROPS;

    static final ServerLevel level = Vanilla.level;
    static final Map<BlockPos, BlockState> laid = new LinkedHashMap<>();
    static BufferedWriter asked, said;
    static int questions;

    static void open(String family, String dir) throws IOException {
        asked = gz(Path.of(dir, family + ".asked.gz")); said = gz(Path.of(dir, family + ".said.gz"));
        level.getGameRules().getRule(net.minecraft.world.level.GameRules.RULE_RANDOMTICKING).set(0, Vanilla.server);
        // The test server turns these off; a world has them on.
        for (var rule : List.of(net.minecraft.world.level.GameRules.RULE_DOFIRETICK, net.minecraft.world.level.GameRules.RULE_DO_VINES_SPREAD, net.minecraft.world.level.GameRules.RULE_DOBLOCKDROPS, net.minecraft.world.level.GameRules.RULE_MOBGRIEFING)) level.getGameRules().getRule(rule).set(true, Vanilla.server);
        level.setDayTime(6000);
        level.updateSkyBrightness();
    }
    private static BufferedWriter gz(Path p) throws IOException { return new BufferedWriter(new OutputStreamWriter(new GZIPOutputStream(Files.newOutputStream(p)), "UTF-8")); }
    static void close(String family) throws IOException { asked.close(); said.close(); idle.removeAll(stirred); if (!idle.isEmpty()) System.out.println("NOTHING EVER CAME of " + idle); System.out.println(family + ": " + questions + " questions"); }

    static String name(Block b) { return BuiltInRegistries.BLOCK.getKey(b).getPath(); }
    static int id(BlockState s) { return Block.getId(s); }

    private final StringBuilder text = new StringBuilder("S");
    private final Map<BlockPos, BlockState> cells = new LinkedHashMap<>();
    boolean lit;
    /** Fills a box, both corners in it, counted from the middle. */
    Scene fill(int x0, int y0, int z0, int x1, int y1, int z1, BlockState s) {
        for (int y = y0; y <= y1; y++) for (int z = z0; z <= z1; z++) for (int x = x0; x <= x1; x++) cells.put(MID.offset(x, y, z), s);
        text.append(' ').append(x0).append(',').append(y0).append(',').append(z0).append(',').append(x1).append(',').append(y1).append(',').append(z1).append(',').append(id(s));
        return this;
    }
    Scene put(int x, int y, int z, BlockState s) { return fill(x, y, z, x, y, z, s); }
    /** What was put `at`, counted from the middle. */
    BlockState at(BlockPos at) { return cells.getOrDefault(MID.offset(at), AIR); }
    String key() { return text.toString(); }

    /** Clears the scene before and lays this one out as it is told: nothing hears of it, nothing drops. */
    void lay() throws Exception {
        lies = this;
        clear();
        cells.forEach((p, s) -> { if (level.getBlockState(p) != s) level.setBlock(p, s, QUIET); });
        laid.putAll(cells);
        asTold();
        // What a daylight detector reads hangs on how far the light has got, which another thread sees to.
        if (lights || cells.values().stream().anyMatch(b -> b.getBlock() instanceof DaylightDetectorBlock)) settle();
        forget(); // what laying it out woke
        untouched();
        told = false;
    }
    /** A block that is put down may act at once (a hopper by a redstone block shuts, wire over nothing goes): it is put back as it
     *  was told, past the level, so that both sides are asked about the same blocks. */
    private void asTold() {
        was = stands();
        for (int i = 0; i < was.length; i++) {
            BlockPos p = new BlockPos(i & 31, (i >> 10) + LOW, i >> 5 & 31);
            BlockState told = cells.getOrDefault(p, AIR);
            if (was[i] == told) continue;
            var chunk = level.getChunkAt(p);
            chunk.getSection(chunk.getSectionIndex(p.getY())).setBlockState(p.getX() & 15, p.getY() & 15, p.getZ() & 15, told, false);
            if (!told.hasBlockEntity()) chunk.removeBlockEntity(p); else level.getBlockEntity(p);
            was[i] = told;
        }
    }
    private static Scene lies;
    private static String last = "";
    private boolean told;
    /** Writes the scene down, once, before the first question about it. */
    void tell() throws IOException { if (!told && !text.toString().equals(last)) { last = text.toString(); asked.write(last); asked.write('\n'); } told = true; }
    /** How to lay a scene that something is still to be put in. */
    interface Laid { Scene scene(); }

    static void clear() throws Exception {
        for (BlockPos p : List.copyOf(laid.keySet())) level.setBlock(p, Blocks.AIR.defaultBlockState(), QUIET);
        var now = stands();
        for (int i = 0; i < now.length; i++) if (!now[i].isAir()) level.setBlock(new BlockPos(i & 31, (i >> 10) + LOW, i >> 5 & 31), Blocks.AIR.defaultBlockState(), QUIET);
        laid.clear();
        forget();
    }
    static void forget() {
        var all = new BoundingBox(-64, -64, -64, 64, 319, 64);
        level.getBlockTicks().clearArea(all); level.getFluidTicks().clearArea(all);
        if (level.getAllEntities().iterator().hasNext()) for (Entity e : List.copyOf((Collection<Entity>) net.minecraft.Util.make(new ArrayList<Entity>(), l -> level.getAllEntities().forEach(l::add)))) e.discard();
    }
    /** Waits until light has reached where it goes. */
    static void settle() throws Exception {
        var light = (ThreadedLevelLightEngine) level.getChunkSource().getLightEngine();
        for (int c = 0; c < 4; c++) {
            var done = light.waitForPendingTasks(c & 1, c >> 1);
            while (!done.isDone()) { light.tryScheduleUpdate(); Thread.onSpinWait(); }
        }
    }

    /** The box as it was laid, a chunk section's worth at a time, so that thousands of rolls can be looked over. */
    private static int LOW = MID.getY() - DOWN, HIGH = MID.getY() + UP;
    private static final BlockState AIR = Blocks.AIR.defaultBlockState();
    private static BlockState[] was = new BlockState[(HIGH - LOW + 1) * 1024];
    private static BlockState[] stands() {
        var out = new BlockState[was.length];
        for (int c = 0; c < 4; c++) {
            var chunk = level.getChunk(c & 1, c >> 1);
            for (int y = LOW; y <= HIGH; y++) {
                var section = chunk.getSection(chunk.getSectionIndex(y));
                boolean air = section.hasOnlyAir();
                for (int z = 0; z < 16; z++) for (int x = 0, i = (y - LOW) << 10 | (z + (c >> 1) * 16) << 5 | (c & 1) * 16; x < 16; x++) out[i + x] = air ? AIR : section.getBlockState(x, y & 15, z);
            }
        }
        return out;
    }
    /** What stands otherwise than it was laid, lowest and then northmost and westmost first: `x,y,z,state`. */
    static String changes() {
        if (!touched()) return "";
        var now = stands(); StringBuilder out = null;
        for (int i = 0; i < now.length; i++) {
            if (now[i] == was[i]) continue;
            if (out == null) out = new StringBuilder(); else out.append(' ');
            out.append((i & 31) - MID.getX()).append(',').append((i >> 10) + LOW - MID.getY()).append(',').append((i >> 5 & 31) - MID.getZ()).append(',').append(id(now[i]));
        }
        return out == null ? "" : out.toString();
    }
    /** The same of something that may put blocks straight into the ground (an ore), which marks no chunk as changed. */
    static String changesUnderneath() { for (int c = 0; c < 4; c++) level.getChunk(c & 1, c >> 1).setUnsaved(true); return changes(); }
    /** The ticks waited for, as `~x,y,z,b or f,ticks from now,priority`, in the order of the text. */
    static String waits() {
        var out = new TreeSet<String>();
        for (int c = 0; c < 4; c++) {
            var chunk = level.getChunk(c & 1, c >> 1);
            for (int fluid = 0; fluid < 2; fluid++) {
                var of = (net.minecraft.world.ticks.LevelChunkTicks<?>) (fluid == 1 ? chunk.getFluidTicks() : chunk.getBlockTicks());
                String kind = fluid == 1 ? "f" : "b";
                of.getAll().forEach(t -> out.add("~" + (t.pos().getX() - MID.getX()) + "," + (t.pos().getY() - MID.getY()) + "," + (t.pos().getZ() - MID.getZ()) + "," + kind + "," + (t.triggerTick() - level.getGameTime()) + "," + t.priority().getValue()));
            }
        }
        return String.join(" ", out);
    }
    /** Whether any block changed since the scene was last as it was laid: a chunk something was put in wants saving. */
    private static boolean touched() { for (int c = 0; c < 4; c++) if (level.getChunk(c & 1, c >> 1).isUnsaved()) return true; return false; }
    private static void untouched() { for (int c = 0; c < 4; c++) level.getChunk(c & 1, c >> 1).setUnsaved(false); }
    static void putBack() {
        if (!touched()) { forget(); return; }
        // Lava put back beside water that is still to go turns to stone: until all stands as it was.
        for (int again = 0; again < 6; again++) {
            var now = stands();
            boolean right = true;
            for (int i = 0; i < now.length; i++) if (now[i] != was[i]) { right = false; level.setBlock(new BlockPos(i & 31, (i >> 10) + LOW, i >> 5 & 31), was[i], QUIET); }
            if (right) break;
        }
        forget();
        untouched();
    }
    /** Things vanilla did something for, and those it was only ever asked about: an answer nobody can get wrong proves nothing. */
    static final Set<String> stirred = new HashSet<>(), idle = new TreeSet<>();
    /** The nth seed. Seeds next to each other give nearly the same first roll, so these lie far apart. */
    static long seed(int n) { return net.minecraft.world.level.levelgen.RandomSupport.mixStafford13(n + 1L) & 0xFFFFFFFFFFFFL; }

    static void question(String thing, String rest, String answer) throws IOException {
        if (lies != null) lies.tell();
        asked.write("Q " + thing + (rest.isEmpty() ? "" : " " + rest)); asked.write('\n');
        said.write(answer); said.write('\n');
        questions++;
        for (String one : thing.split("\\+")) if (answer.isEmpty()) idle.add(one); else stirred.add(one);
    }
}
