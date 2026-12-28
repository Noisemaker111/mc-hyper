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

    /** The level and engine asked last that were found to be the game's own kinds. */
    private static Class<?> level, engine;
    /** Questions since the last one that was checked; threads may lose a few. */
    private static int since;

    @Override public int atLeast(Object of, Object at, int less, int want) {
        if (of.getClass() != level && !known(of) || !Brights.PART.on()) return -1;
        LevelReader l = (LevelReader) of;
        BlockPos p = (BlockPos) at;
        LevelLightEngine e = l.getLightEngine();
        int x = p.getX() + 29000000, z = p.getZ() + 29000000;
        if (e == null || e.getClass() != engine && !lit(e) || (x | z) < 0 || x >= 58000000 || z >= 58000000) { Brights.PART.fallback(); return -1; } // far out the game has a word of its own
        int off = less == Integer.MIN_VALUE ? l.getSkyDarken() : less;
        if ((++since & 63) == 0) return checked(l, e, p, off, want);
        return look(e, p, off, want);
    }

    private static boolean known(Object of) {
        if (!OWN.get(of.getClass())) return false;
        level = of.getClass();
        return true;
    }

    private static boolean lit(LevelLightEngine e) {
        if (!ENGINE.get(e.getClass())) return false;
        engine = e.getClass();
        return true;
    }

    private static int checked(LevelReader l, LevelLightEngine e, BlockPos p, int off, int want) {
        Brights.PART.count(64);
        for (int i = 0; ; i++) { // another thread may have lit the place between the two looks
            int got = look(e, p, off, want);
            boolean real = l.getRawBrightness(p, off) >= want;
            if (real != got > 0) {
                if (i < 3) continue;
                Brights.PART.mismatch("light at " + p.getX() + " " + p.getY() + " " + p.getZ() + " less " + off + " is " + (real ? "" : "not ") + "at least " + want);
            }
            Brights.PART.verified();
            return real ? 15 : 0;
        }
    }

    private static int look(LevelLightEngine e, BlockPos p, int less, int want) {
        LightEngine<?, ?> sky = e.skyEngine, block = e.blockEngine;
        if (sky != null && 15 - less >= want && sky.getLightValue(p) - less >= want) return 15;
        return block != null && block.getLightValue(p) >= want ? 15 : 0;
    }
}
