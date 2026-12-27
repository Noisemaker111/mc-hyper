// A walking creature's path search in one Blood call (blood-dropin/path.blood): the mover's numbers and the sections around go in, the nodes of the
// best way come out and become the game's own. The game searches itself whenever a block, a fluid or a mover there is not its own plain kind.
package net.minecraft.world.level.pathfinder;

import java.nio.ByteBuffer;
import java.util.*;
import mchyper.bridge.*;
import net.minecraft.core.BlockPos;
import net.minecraft.util.profiling.ProfilerFiller;
import net.minecraft.world.entity.*;
import net.minecraft.world.level.*;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.phys.AABB;

final class HyperPath {
    private HyperPath() {}

    // sizes and places as in path.blood
    private static final int NODES = 8192, NODE = 8784, WIDTH = 7, FOUND = NODE + NODES * WIDTH, F_NODE = 128, TABLE = 32768, ASKED = TABLE * 4, MOST_ASKED = 256, MOST = 16, CELLS = 4096;
    private static final ByteBuffer G = Moves.room((8 + CELLS) * 4), P = Moves.room((20 + MOST * 3) * 4), D = Moves.room(13 * 8), M = Moves.room((FOUND + MOST * 2) * 4), F = Moves.room((F_NODE + NODES * 5) * 4), T = Moves.room((ASKED + MOST_ASKED * 7) * 8);
    private static final long GA = Moves.address(G), PA = Moves.address(P), DA = Moves.address(D), MA = Moves.address(M), FA = Moves.address(F), TA = Moves.address(T);
    private static final PalettedContainer<?>[] STATES = new PalettedContainer<?>[CELLS];
    private static final PathType[] TYPES = PathType.values();
    private static final String[] NAMES = ("BLOCKED OPEN WALKABLE WALKABLE_DOOR TRAPDOOR POWDER_SNOW DANGER_POWDER_SNOW FENCE LAVA WATER WATER_BORDER RAIL UNPASSABLE_RAIL DANGER_FIRE DAMAGE_FIRE DANGER_OTHER DAMAGE_OTHER"
        + " DOOR_OPEN DOOR_WOOD_CLOSED DOOR_IRON_CLOSED BREACH LEAVES STICKY_HONEY COCOA DAMAGE_CAUTIOUS DANGER_TRAPDOOR").split(" ");
    private static int stamp;
    static {
        boolean same = TYPES.length == NAMES.length;
        for (int i = 0; same && i < NAMES.length; i++) same = TYPES[i].name().equals(NAMES[i]);
        if (!same) Around.SEARCH.refuse("the path types are not the game's own");
    }

    /** What the finder's inner {@code findPath} answers, or null when the game must search. */
    static Path find(PathFinder by, ProfilerFiller profiler, Node start, Map<Target, BlockPos> to, float range, int reach, float times) {
        NodeEvaluator e = by.nodeEvaluator;
        if (!Around.SEARCH.on() || !Around.PATH.on() || e.getClass() != WalkNodeEvaluator.class || by.getClass() != PathFinder.class || !Moves.on(BlockCollisions.class)) return null;
        Path got = search(by, e, profiler, start, to, range, reach, times);
        if (got == null) Around.SEARCH.fallback();
        return got;
    }

    private static Path search(PathFinder by, NodeEvaluator e, ProfilerFiller profiler, Node start, Map<Target, BlockPos> to, float range, int reach, float times) {
        Mob mob = e.mob;
        CollisionGetter l = e.currentContext.level();
        int n = to.size(), fall = mob.getMaxFallDistance(), wide = e.entityWidth, visits = (int) (by.maxVisitedNodes * times);
        double width = mob.getBbWidth();
        float up = mob.maxUpStep();
        AABB b = mob.getBoundingBox();
        if (n < 1 || n > MOST || l.getClass() != PathNavigationRegion.class || mob.level().isDebug() || fall > 60 || wide > 8 || e.entityHeight > 16 || !(range > 0 && range < 100) || !HyperAround.plain(mob)
            || mob.level().getWorldBorder().getDistanceToBorder(mob) < 2 * Math.max(Math.max(b.maxX - b.minX, b.maxZ - b.minZ), Math.max(width, 1)) + 1) return null;
        HyperAround.learnKinds();
        BlockPos at = mob.blockPosition();
        P.putInt(0, start.x).putInt(4, start.y).putInt(8, start.z).putInt(12, at.getX()).putInt(16, at.getY()).putInt(20, at.getZ()).putInt(24, wide).putInt(28, e.entityHeight)
            .putInt(32, e.canPassDoors() ? 1 : 0).putInt(36, e.canOpenDoors() ? 1 : 0).putInt(40, e.canFloat() ? 1 : 0).putInt(44, e.canWalkOverFences() ? 1 : 0).putInt(48, fall).putInt(52, reach).putInt(56, visits)
            .putInt(64, n).putInt(68, (int) Math.floor(Math.max(1.0F, up))).putInt(72, mob.level().getMinBuildHeight());
        Target[] targets = to.keySet().toArray(new Target[0]);
        for (int i = 0; i < n; i++) P.putInt(80 + i * 12, targets[i].x).putInt(84 + i * 12, targets[i].y).putInt(88 + i * 12, targets[i].z);
        D.putDouble(0, mob.getX()).putDouble(8, mob.getY()).putDouble(16, mob.getZ()).putDouble(24, b.minX).putDouble(32, b.minY).putDouble(40, b.minZ).putDouble(48, b.maxX).putDouble(56, b.maxY).putDouble(64, b.maxZ)
            .putDouble(72, width).putDouble(80, mob.getBbHeight()).putDouble(88, Math.max(1.125, (double) up)).putDouble(96, range);
        for (int i = 0; i < TYPES.length; i++) F.putFloat(i * 4, mob.getPathfindingMalus(TYPES[i])).putFloat((26 + i) * 4, TYPES[i].getMalus());
        int cells = grid(l, start, at, (int) range + wide + 4, Math.min(fall, 24) + 12, e.entityHeight + 20);
        if (cells < 0) return null;
        long r;
        P.putInt(60, ++stamp).putInt(76, 0);
        for (int built = 0; ; P.putInt(76, 1)) {
            r = PathNative.find(Moves.maps(), Moves.mapWords(), GA, 8 + cells, HyperAround.TYPESA, 768, HyperAround.TOPSA, 256, PA, 20 + n * 3, DA, 13, start.type.ordinal(), start.costMalus, MA, FOUND + MOST * 2, FA, F_NODE + NODES * 5, TA, ASKED + MOST_ASKED * 7);
            if (r == 2) { judge(l, mob); continue; }
            if (r >= 0) break;
            int cell = (int) (-r - 1), slot = built++ < 512 ? Moves.build(STATES[cell]) : 0;
            if (slot == 0) return null;
            G.putInt((8 + cell) * 4, slot);
        }
        if (r == 0) { Around.SEARCH.mismatch("a path search stopped in Blood"); return null; }
        if (r == 1) return null;
        boolean check = Around.SEARCH.sample();
        Path got = best(by, check ? new Node(start.x, start.y, start.z) : start, to, targets, (int) r - 2);
        if (!check) return got;
        Path want = by.mchyper$path(profiler, start, to, range, reach, times);
        Around.SEARCH.verified();
        String how = differ(got, want);
        if (how != null) Around.SEARCH.mismatch(mob.getClass().getName() + " from " + start.x + " " + start.y + " " + start.z + " to " + want.getTarget().getX() + " " + want.getTarget().getY() + " " + want.getTarget().getZ() + ": " + how);
        return want;
    }

    /** The game's own answer for the one box Blood stopped at: would this mover be in something there (WalkNodeEvaluator.hasCollisions). */
    private static void judge(CollisionGetter l, Mob mob) {
        int at = (ASKED + M.getInt(4 * 4) * 7) * 8;
        T.putLong(at + 48, l.noCollision(mob, new AABB(T.getDouble(at), T.getDouble(at + 8), T.getDouble(at + 16), T.getDouble(at + 24), T.getDouble(at + 32), T.getDouble(at + 40))) ? 0 : 1);
    }

    /** The map slots of the sections a search from there can look at; how many, or -1 when one is the game's. */
    private static int grid(CollisionGetter l, Node start, BlockPos at, int far, int down, int over) {
        int x0 = Math.min(start.x - far, at.getX() - 2) >> 4, z0 = Math.min(start.z - far, at.getZ() - 2) >> 4, y0 = Math.min(start.y, at.getY()) - down >> 4;
        int nx = (Math.max(start.x + far, at.getX() + 2) >> 4) - x0 + 1, nz = (Math.max(start.z + far, at.getZ() + 2) >> 4) - z0 + 1, ny = (Math.max(start.y, at.getY()) + over >> 4) - y0 + 1;
        if (nx * ny * nz > CELLS) return -1;
        int least = Integer.MAX_VALUE, most = Integer.MIN_VALUE;
        for (int k = 0; k < nz; k++) for (int i = 0; i < nx; i++) {
            BlockGetter c = l.getChunkForCollisions(x0 + i, z0 + k);
            LevelChunkSection[] all = null;
            int low = 0;
            if (c.getClass() == LevelChunk.class) {
                all = ((LevelChunk) c).getSections();
                low = c.getMinBuildHeight() >> 4;
                least = low;
                most = low + all.length - 1;
            } else if (!c.getClass().getName().equals("net.minecraft.world.level.chunk.EmptyLevelChunk")) return -1;
            for (int j = 0; j < ny; j++) {
                int slot = 0, s = y0 + j - low, cell = (j * nz + k) * nx + i;
                if (all != null && s >= 0 && s < all.length && !all[s].hasOnlyAir()) {
                    STATES[cell] = all[s].getStates();
                    slot = STATES[cell].mchyper$slot;
                    if (slot == 0) slot = -1;
                }
                G.putInt((8 + cell) * 4, slot);
            }
        }
        if (least > most) return -1;
        G.putInt(0, x0).putInt(4, y0).putInt(8, z0).putInt(12, nx).putInt(16, ny).putInt(20, nz).putInt(24, least).putInt(28, most);
        return nx * ny * nz;
    }

    // ---- the answer ----

    /** The choice the game's search ends with: of the targets reached the one with the fewest nodes, else the way that ends nearest. */
    private static Path best(PathFinder by, Node start, Map<Target, BlockPos> to, Target[] targets, int count) {
        Node[] made = new Node[count];
        made[0] = start;
        Path best = null;
        if (targets.length == 1) return way(by, made, to, targets[0], 0, M.getInt((FOUND + 1) * 4) != 0);
        Map<Target, Integer> reached = new HashMap<>(targets.length < 3 ? targets.length + 1 : (int) Math.ceil(targets.length / 0.75)); // the game's own set, for its order
        for (int i = 0; i < targets.length; i++) if (M.getInt((FOUND + i * 2 + 1) * 4) != 0) reached.put(targets[i], i);
        for (Map.Entry<Target, Integer> t : reached.entrySet()) {
            Path p = way(by, made, to, t.getKey(), t.getValue(), true);
            if (best == null || p.getNodeCount() < best.getNodeCount()) best = p;
        }
        if (best != null) return best;
        for (int i = 0; i < targets.length; i++) {
            Path p = way(by, made, to, targets[i], i, false);
            int c = best == null ? -1 : Double.compare(p.getDistToTarget(), best.getDistToTarget());
            if (c < 0 || c == 0 && p.getNodeCount() < best.getNodeCount()) best = p;
        }
        return best;
    }

    private static Path way(PathFinder by, Node[] made, Map<Target, BlockPos> to, Target t, int i, boolean reached) { return by.reconstructPath(node(made, M.getInt((FOUND + i * 2) * 4)), to.get(t), reached); }

    /** The game's node for one of Blood's, and those it came from. */
    private static Node node(Node[] made, int i) {
        Node end = null, later = null;
        for (int k = i; k >= 0; ) {
            int p = (NODE + k * WIDTH) * 4, q = (F_NODE + k * 5) * 4;
            Node o = made[k];
            boolean had = o != null && (k != 0 || o.closed);
            if (o == null) o = made[k] = new Node(M.getInt(p), M.getInt(p + 4), M.getInt(p + 8));
            if (later != null) later.cameFrom = o;
            if (end == null) end = o;
            if (had) break;
            o.type = TYPES[M.getInt(p + 12)];
            o.closed = M.getInt(p + 16) != 0;
            o.heapIdx = M.getInt(p + 20);
            o.g = F.getFloat(q); o.h = F.getFloat(q + 4); o.f = F.getFloat(q + 8); o.walkedDistance = F.getFloat(q + 12); o.costMalus = F.getFloat(q + 16);
            later = o;
            k = M.getInt(p + 24);
        }
        return end;
    }

    private static String differ(Path a, Path b) {
        if (a.getNodeCount() != b.getNodeCount() || a.canReach() != b.canReach() || !a.getTarget().equals(b.getTarget())) return a.getNodeCount() + " nodes in Blood, reached " + a.canReach() + "; " + b.getNodeCount() + " in the game, reached " + b.canReach();
        for (int i = 0; i < a.getNodeCount(); i++) {
            Node x = a.getNode(i), y = b.getNode(i);
            if (x.x != y.x || x.y != y.y || x.z != y.z || x.type != y.type || x.closed != y.closed || x.heapIdx != y.heapIdx || x.g != y.g || x.h != y.h || x.f != y.f || x.walkedDistance != y.walkedDistance || x.costMalus != y.costMalus)
                return "node " + i + " is " + show(x) + " in Blood, " + show(y) + " in the game";
        }
        return null;
    }

    private static String show(Node n) { return n.x + " " + n.y + " " + n.z + " " + n.type + " g" + n.g + " h" + n.h + " f" + n.f + " walked " + n.walkedDistance + " cost " + n.costMalus + " heap " + n.heapIdx + (n.closed ? " closed" : ""); }
}
