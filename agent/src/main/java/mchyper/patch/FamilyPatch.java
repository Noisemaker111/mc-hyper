// One replaced family of game code. Add an implementation to ALL; the agent offers it every class and does the module, visibility and logging work.
package mchyper.patch;

import java.util.*;

public abstract class FamilyPatch {
    /** Every family patch, in the order they run on a class. */
    public static final List<FamilyPatch> ALL = Collections.unmodifiableList(Arrays.<FamilyPatch>asList(
        new PathPatch(), // before AroundPatch: a class written again can hold a constant further away, which is another shape
        new AroundPatch(),
        new GoalPatch(), // before AskPatch, which changes how the chunk cache is asked
        new AskPatch(),
        new ClimatePatch(),
        new SamplerPatch(),
        new SavePatch(), // before the patches that write PalettedContainer again
        new SurfacePatch(), // before the patches that write its sections, biomes and containers again
        new FillPatch(), // before the patches that follow what is written into PalettedContainer
        new CollidePatch(),
        new HeldPatch(),
        new LanePatch(),
        new LightPatch(),
        new MindPatch(),
        new MovePatch(),
        new NearPatch(), // after MovePatch, which checks and marks a section's add and remove
        new NbtPatch(),
        new QueuePatch(),
        new RecipePatch(),
        new RidersPatch(),
        new SidePatch(), // after LanePatch, which moves other steps of the same class
        new LandPatch(), // after SidePatch, which reads the same classes
        new SweepPatch(),
        new StackPatch(),
        new TagPatch(),
        new TerrainPatch(),
        new BeardPatch(),
        new TickPatch(), // after CollidePatch, which finds where a container stores its blocks
        new PackPatch(), // after CollidePatch and TickPatch, which compare other methods of the same class
        new LongsPatch(),
        new ZoomPatch(),
        new SpreadPatch(),
        new SkyPatch(),
        new SightPatch(),
        new CullPatch(), // after NearPatch, whose boxes it looks at
        new CacheSweepPatch(),
        new MeshPatch(),
        new WakePatch(),
        new WirePatch(),
        new EventPatch(),
        new LeafPatch(), // after those that compare a level, a block state or its class
        new FleePatch(), // late: it adds a call beside a rule, and the others compare whole methods
        new StreamPatch() // last, for the same reason: it changes a call inside them
    ));

    /** Family id from docs/dropin-map.md, then what is replaced: "worldgen-chunks.aquifer". */
    public abstract String id();

    /** Cheap test, run on every class the game loads: may this class hold the code? Recognise shape, not a mod's name. */
    public abstract boolean wants(String internalName, byte[] bytes);

    /** The {@link mchyper.bridge.Classes} fact a class must have before {@link #wants} is asked; every class has {@code -1}. */
    public long needs() { return -1; }

    /** Whether this class is offered whatever its facts: one whose code the family leans on. */
    public boolean leansOn(String internalName) { return false; }

    /** Patched bytes, or null bytes with the reason the class stays stock, or null when the class turns out to hold nothing for it. Must prove the shape on the bytes given: they already carry every mod's mixins. */
    public abstract ZipSwap.Result apply(ClassLoader loader, String internalName, byte[] bytes);
}
