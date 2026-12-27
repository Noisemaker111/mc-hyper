// Whether a creature picked to spawn may appear at a place (NaturalSpawner.isValidSpawnPostitionForType). The game works out the place's biome and structures and lists their creatures, then
// looks whether the creature can stand there at all, which it mostly cannot. Here the cheap look comes first where nobody can tell, and the list the creature was just picked from is used once more.
package net.minecraft.world.level;

import mchyper.bridge.*;
import net.minecraft.core.BlockPos;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.util.random.WeightedRandomList;
import net.minecraft.world.entity.*;
import net.minecraft.world.level.biome.MobSpawnSettings.SpawnerData;
import net.minecraft.world.level.chunk.ChunkGenerator;
import net.neoforged.neoforge.common.NeoForge;
import net.neoforged.neoforge.event.EventHooks;
import net.neoforged.neoforge.event.level.LevelEvent;

public final class HyperSpawn {
    /** The list made last, before mods had their say, and where. The game makes one position for each attempt and moves it about, so a list never outlives its attempt. */
    private static final class Last {
        BlockPos at, stood;
        int x, y, z;
        MobCategory kind;
        WeightedRandomList<SpawnerData> list;
        EntityType<?> stands;
        boolean asking;
    }

    private static final ThreadLocal<Last> LAST = ThreadLocal.withInitial(Last::new);

    /** Whether a generator lists creatures with the game's own code. */
    private static final ClassValue<Boolean> OWN = new ClassValue<Boolean>() {
        @Override protected Boolean computeValue(Class<?> c) {
            try {
                for (; c != ChunkGenerator.class; c = c.getSuperclass()) for (java.lang.reflect.Method m : c.getDeclaredMethods()) if (m.getName().equals("getMobsAt")) return false;
                return true;
            } catch (LinkageError e) { return false; }
        }
    };

    /** Stands in for the event's posting in {@code mobsAt}. */
    static WeightedRandomList<SpawnerData> potential(LevelAccessor l, MobCategory c, BlockPos p, WeightedRandomList<SpawnerData> list) {
        if (Spawns.PART.on()) {
            Last t = LAST.get();
            t.list = list;
            if (t.asking) return list;
            t.at = p;
            t.x = p.getX();
            t.y = p.getY();
            t.z = p.getZ();
            t.kind = c;
        }
        return EventHooks.getPotentialSpawns(l, c, p, list);
    }

    /** Stands in for {@code canSpawnMobAt}; "no" may also mean that the creature cannot stand there, which the game asks next and answers the same way. */
    static boolean may(ServerLevel l, StructureManager s, ChunkGenerator g, MobCategory c, SpawnerData d, BlockPos p) {
        if (!Spawns.PART.on()) return NaturalSpawner.mchyper$open$canSpawnMobAt(l, s, g, c, d, p);
        Last t = LAST.get();
        WeightedRandomList<SpawnerData> list = t.at == p && t.kind == c && t.x == p.getX() && t.y == p.getY() && t.z == p.getZ() ? t.list : null;
        t.list = null;
        t.at = null;
        t.stands = null;
        if (!OWN.get(g.getClass())) {
            Spawns.PART.fallback();
            return NaturalSpawner.mchyper$open$canSpawnMobAt(l, s, g, c, d, p);
        }
        boolean check = Spawns.PART.sample();
        SpawnPlacementType how = SpawnPlacements.getPlacementType(d.type);
        if ((how == SpawnPlacementTypes.ON_GROUND || how == SpawnPlacementTypes.IN_WATER || how == SpawnPlacementTypes.IN_LAVA) && Events.unheard(NeoForge.EVENT_BUS, LevelEvent.PotentialSpawns.class)) {
            if (!SpawnPlacements.isSpawnPositionOk(d.type, l, p)) return false;
            t.stands = d.type;
            t.stood = p;
        }
        if (list != null && check) {
            WeightedRandomList<SpawnerData> real = made(t, l, s, g, c, p);
            Spawns.PART.verified();
            if (!real.equals(list)) {
                Spawns.PART.mismatch("another list of creatures at " + p.getX() + " " + p.getY() + " " + p.getZ());
                list = real;
            }
        }
        if (list == null) list = made(t, l, s, g, c, p);
        return EventHooks.getPotentialSpawns(l, c, p, list).unwrap().contains(d);
    }

    /** The game's own list, before mods have their say. */
    private static WeightedRandomList<SpawnerData> made(Last t, ServerLevel l, StructureManager s, ChunkGenerator g, MobCategory c, BlockPos p) {
        t.asking = true;
        try { return NaturalSpawner.mchyper$open$mobsAt(l, s, g, c, p, null); } finally { t.asking = false; t.list = null; }
    }

    /** Stands in for {@code SpawnPlacements.isSpawnPositionOk} right after {@link #may}: answered already when that said yes. */
    static boolean stands(EntityType<?> type, LevelReader l, BlockPos p) {
        if (Spawns.PART.on()) {
            Last t = LAST.get();
            boolean known = t.stands == type && t.stood == p;
            t.stands = null;
            t.stood = null;
            if (known) return true;
        }
        return SpawnPlacements.isSpawnPositionOk(type, l, p);
    }
}
