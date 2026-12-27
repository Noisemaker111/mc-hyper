// Whether a place is at least so bright: its light is the brighter of its block light and its sky light lessened by the time of day. At night the sky cannot reach most numbers, so only the
// block light is read; by day the sky is asked first and mostly settles it.
package net.minecraft.world.level.lighting;

import mchyper.bridge.Brights;
import net.minecraft.core.BlockPos;
import net.minecraft.world.level.*;

public final class HyperBright implements Brights.Asker {
    static void start() { Brights.asker = new HyperBright(); }

    /** Whether a kind of level finds its light the game's own way. */
    private static final ClassValue<Boolean> OWN = new ClassValue<Boolean>() {
        @Override protected Boolean computeValue(Class<?> c) {
            try {
                return LevelReader.class.isAssignableFrom(c) && c.getMethod("getMaxLocalRawBrightness", BlockPos.class).getDeclaringClass() == LevelReader.class
                    && c.getMethod("getMaxLocalRawBrightness", BlockPos.class, int.class).getDeclaringClass() == LevelReader.class && c.getMethod("getRawBrightness", BlockPos.class, int.class).getDeclaringClass() == BlockAndTintGetter.class;
            } catch (ReflectiveOperationException | LinkageError e) { return false; }
        }
    };
    private static final ClassValue<Boolean> ENGINE = new ClassValue<Boolean>() {
        @Override protected Boolean computeValue(Class<?> c) {
            try { return c.getMethod("getRawBrightness", BlockPos.class, int.class).getDeclaringClass() == LevelLightEngine.class; } catch (ReflectiveOperationException | LinkageError e) { return false; }
        }
    };

    @Override public int atLeast(Object of, Object at, int less, int want) {
        if (!Brights.PART.on() || !OWN.get(of.getClass())) return -1;
        LevelReader level = (LevelReader) of;
        BlockPos p = (BlockPos) at;
        LevelLightEngine e = level.getLightEngine();
        int x = p.getX(), z = p.getZ();
        if (e == null || !ENGINE.get(e.getClass()) || x < -29000000 || z < -29000000 || x >= 29000000 || z >= 29000000) { Brights.PART.fallback(); return -1; } // far out the game has a word of its own
        int off = less == Integer.MIN_VALUE ? level.getSkyDarken() : less;
        int got = look(e, p, off, want);
        if (Brights.PART.sample()) {
            for (int i = 0; ; i++) { // another thread may have lit the place between the two looks
                boolean real = level.getRawBrightness(p, off) >= want;
                if (real == got > 0) break;
                if (i == 3) { Brights.PART.mismatch("light at " + p.getX() + " " + p.getY() + " " + p.getZ() + " less " + off + " is " + (real ? "" : "not ") + "at least " + want); got = real ? 15 : 0; break; }
                got = look(e, p, off, want);
            }
            Brights.PART.verified();
        }
        return got;
    }

    private static int look(LevelLightEngine e, BlockPos p, int less, int want) {
        LightEngine<?, ?> sky = e.skyEngine, block = e.blockEngine;
        if (sky != null && 15 - less >= want && sky.getLightValue(p) - less >= want) return 15;
        return block != null && block.getLightValue(p) >= want ? 15 : 0;
    }
}
