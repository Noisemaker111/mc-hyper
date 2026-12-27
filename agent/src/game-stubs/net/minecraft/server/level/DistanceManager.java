// Compile-time shape of the game's class; never packed.
package net.minecraft.server.level;

/** patch/TicketPatch adds the mchyper members and makes the fields visible. */
public abstract class DistanceManager {
    public Object mchyper$dated;
    public it.unimi.dsi.fastutil.longs.Long2ObjectOpenHashMap<net.minecraft.util.SortedArraySet<Ticket<?>>> tickets;
    public TickingTracker tickingTicketsTracker;
    public ChunkTicketTracker ticketTracker;
    public long ticketTickCounter;
    public static int mchyper$open$getTicketLevelAt(net.minecraft.util.SortedArraySet<Ticket<?>> of) { return 0; }
    class ChunkTicketTracker { public void update(long at, int level, boolean nearer) { } }
    public int getNaturalSpawnChunkCount() { return 0; }
    public boolean hasPlayersNearby(long at) { return false; }
    public boolean shouldForceTicks(long at) { return false; }
}
