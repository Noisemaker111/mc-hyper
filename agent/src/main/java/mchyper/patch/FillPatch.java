// Part of "worldgen-chunks.terrain": whether the game's block writes and height maps are its own code, which writing a new chunk's sections whole stands in for (src/game/.../HyperFill).
package mchyper.patch;

import java.util.*;
import mchyper.bridge.Terrain;

public final class FillPatch extends FamilyPatch {
    private static final String LEVELGEN = "net/minecraft/world/level/levelgen/", CHUNKS = "net/minecraft/world/level/chunk/", OBJ = "Ljava/lang/Object;", STATE = "Lnet/minecraft/world/level/block/state/BlockState;",
        DATA = "L" + CHUNKS + "PalettedContainer$Data;";
    /** "name descriptor hashes"; a second hash is NeoForge's build of the same code. */
    private static final Map<String, String[]> SHAPES = new HashMap<String, String[]>();
    static {
        SHAPES.put(CHUNKS + "LevelChunkSection", new String[] { "setBlockState (III" + STATE + "Z)" + STATE + " e7191c4fb3f8e71d,8dfbf9d4f79d260b" });
        SHAPES.put(CHUNKS + "PalettedContainer", new String[] { "getAndSetUnchecked (III" + OBJ + ")" + OBJ + " 938656fd344eb314", "getAndSet (I" + OBJ + ")" + OBJ + " 35d8d55d496a5b9d", "onResize (I" + OBJ + ")I aeab80a1e462d582",
            "createOrReuseData (" + DATA + "I)" + DATA + " 74f37507b7e204f6,1620ea65d1458405" });
        SHAPES.put(LEVELGEN + "Heightmap", new String[] { "update (III" + STATE + ")Z 7e93b861ae0acd53", "setHeight (III)V 12807dd74ea96b58" });
    }

    @Override public String id() { return Terrain.ID; }

    @Override public boolean wants(String name, byte[] bytes) { return SHAPES.containsKey(name); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] bytes) {
        String why = "";
        for (String one : SHAPES.get(name)) {
            String[] p = one.split(" ");
            if (why.isEmpty()) why = Hooks.verified(loader, bytes, name, p[0], p[1], Arrays.asList(p[2].split(",")));
        }
        Terrain.writes(name, why);
        return new ZipSwap.Result(null, why.isEmpty() ? "checked: new chunks can be written whole; nothing to rewrite here" : "new chunks are written block by block: " + why);
    }
}
