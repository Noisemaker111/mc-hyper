// Compile-time shape of the game's class; never packed.
package net.minecraft.world.level.levelgen;

import java.util.List;
import java.util.function.*;
import net.minecraft.core.*;
import net.minecraft.resources.*;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.levelgen.placement.CaveSurface;
import net.minecraft.world.level.levelgen.synth.NormalNoise;

public class SurfaceRules {
    interface Condition { boolean test(); }
    public interface ConditionSource extends Function<Context, Condition> { }
    public interface RuleSource extends Function<Context, SurfaceRule> { }
    protected interface SurfaceRule { BlockState tryApply(int x, int y, int z); }
    protected static final class Context {
        final Condition temperature = null;
        protected Context(SurfaceSystem s, RandomState r, ChunkAccess c, NoiseChunk n, Function<BlockPos, Holder<Biome>> biomes, Registry<Biome> all, WorldGenerationContext w) { }
        protected void updateXZ(int x, int z) { }
        protected void updateY(int above, int below, int water, int x, int y, int z) { }
        protected int getMinSurfaceLevel() { return 0; }
    }
    enum AbovePreliminarySurface { INSTANCE }
    enum Bandlands { INSTANCE }
    enum Hole { INSTANCE }
    enum Steep { INSTANCE }
    enum Temperature { INSTANCE }
    static final class BiomeConditionSource { final Predicate<ResourceKey<Biome>> biomeNameTest = null; }
    static final class BlockRuleSource { public BlockState resultState() { return null; } }
    static final class NoiseThresholdConditionSource {
        public ResourceKey<NormalNoise.NoiseParameters> noise() { return null; }
        public double minThreshold() { return 0; }
        public double maxThreshold() { return 0; }
    }
    static final class NotConditionSource { public ConditionSource target() { return null; } }
    static final class SequenceRuleSource { public List<RuleSource> sequence() { return null; } }
    static final class TestRuleSource { public ConditionSource ifTrue() { return null; } public RuleSource thenRun() { return null; } }
    static final class StoneDepthCheck {
        public int offset() { return 0; }
        public boolean addSurfaceDepth() { return false; }
        public int secondaryDepthRange() { return 0; }
        public CaveSurface surfaceType() { return null; }
    }
    static final class VerticalGradientConditionSource {
        public ResourceLocation randomName() { return null; }
        public VerticalAnchor trueAtAndBelow() { return null; }
        public VerticalAnchor falseAtAndAbove() { return null; }
    }
    static final class WaterConditionSource { public int offset() { return 0; } public int surfaceDepthMultiplier() { return 0; } public boolean addStoneDepth() { return false; } }
    static final class YConditionSource { public VerticalAnchor anchor() { return null; } public int surfaceDepthMultiplier() { return 0; } public boolean addStoneDepth() { return false; } }
}
