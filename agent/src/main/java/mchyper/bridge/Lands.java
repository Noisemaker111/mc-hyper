// What features (ores, plants, trees) ask of the land they are placed in (patch/LandPatch): the parts, each on only when all the game's code it stands in for is the game's own.
package mchyper.bridge;

public final class Lands {
    private Lands() {}

    public static final Around.Part READS = new Around.Part("worldgen-chunks.land-reads"), LAYERS = new Around.Part("worldgen-chunks.ground-layers"),
        FACES = new Around.Part("worldgen-chunks.face-spread"), PLACED = new Around.Part("worldgen-chunks.placement-walk"),
        ORES = new Around.Part("worldgen-chunks.ore-vein");

    /** Run by a patched class's initialiser: defines the class beside it; where that fails the part stays stock. */
    public static void define(java.lang.invoke.MethodHandles.Lookup in, String name) {
        String why = GameClasses.all(in, name);
        if (why != null) (name.equals("HyperLand") ? READS : name.equals("HyperLayers") ? LAYERS : name.equals("HyperPlaced") ? PLACED : name.equals("HyperOre") ? ORES : FACES).refuse(why);
    }
}
