package mchyper;

/**
 * Questions only the server can answer. The VM stops at {@code ask}, the server answers between two steps of
 * the call ({@code plugin_bridge.blood}, which numbers the same ops), and the asking thread resumes.
 */
public final class Bridge {
    static final int BLOCK = 1;
    static final int SET_BLOCK = 2;
    static final int HIGHEST = 3;
    static final int PLAYER = 4;
    static final int SPAWN = 5;
    static final int CHUNK = 6, WORLD = 7, SLOT = 8, ACT = 9, MOB = 10, BLOCK_ENTITY = 11, ITEM = 12;

    public static native long ask(int op, int a, int b, int c, int d, int e);

    static int block(int dim, int x, int y, int z) {
        long state = ask(BLOCK, dim, x, y, z, 0);
        if (state < 0) throw new IllegalStateException("MC Hyper could not load the chunk at " + x + ", " + z);
        return (int) state;
    }

    /** World state the server holds; the second argument of {@link #world}. */
    static final int GAME_TIME = 0, TIME = 1, STORM = 2, THUNDER = 3, ENTITIES = 4, CHUNK_LOADED = 5, SAVE = 6,
            SET_TIME = 7, SET_STORM = 8, SET_THUNDER = 9, LOADED_COUNT = 10, LOADED_AT = 11, TPS = 12, TICK_TIME = 13, DIFFICULTY = 14,
            AUTOSAVE = 15, SET_DIFFICULTY = 16, PVP = 17;

    static long world(int what, int dim, int a, int b) { return ask(WORLD, what, dim, a, b, 0); }

    /** Whether the chunk has been generated, generating it first when asked. */
    static boolean chunk(int dim, int x, int z, boolean generate) {
        long made = ask(CHUNK, dim, x, z, generate ? 1 : 0, 0);
        if (made < 0) throw new IllegalStateException("MC Hyper could not read the region of chunk " + x + ", " + z);
        return made != 0;
    }

    static boolean setBlock(int dim, int x, int y, int z, int state) {
        return ask(SET_BLOCK, dim, x, y, z, state) >= 0;
    }
}
