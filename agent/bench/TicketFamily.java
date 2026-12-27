// The game's own DistanceManager letting go of tickets that ran out (purgeStaleTickets), with the tickets of a world's players and forced chunks standing and the kinds that end coming all the
// time: chunks asked for in passing, portals and teleports, on loaded chunks and beyond them. Which go, in which order, and what the game's trackers make of it is compared.
import java.lang.reflect.*;
import java.util.*;
import it.unimi.dsi.fastutil.longs.*;
import net.minecraft.core.BlockPos;
import net.minecraft.server.level.*;
import net.minecraft.world.level.ChunkPos;

public class TicketFamily {
  static final int TICKS = 400, LAPS = 8, WIDE = 44;
  static long seen;
  static final long[] found = new long[4];
  static void saw(long v) { seen = seen * 0x100000001b3L ^ v; }

  static class Keeper extends DistanceManager {
    Keeper() { super(Runnable::run, Runnable::run); }
    @Override protected boolean isChunkToRemove(long at) { return false; }
    @Override protected ChunkHolder getChunk(long at) { return null; }
    @Override protected ChunkHolder updateChunkScheduling(long at, int level, ChunkHolder h, int was) { found[0]++; saw(at * 31 + level * 7 + was); return null; }
    void purge() { purgeStaleTickets(); }
  }

  @SuppressWarnings("unchecked") public static void main(String[] a) throws Throwable {
    java.io.PrintStream out = System.out;
    MovementFamily.boot();
    Meter m = null;
    Set<String> digests = new HashSet<>();
    Field map = MovementFamily.open(DistanceManager.class.getDeclaredField("tickets")), loading = MovementFamily.open(DistanceManager.class.getDeclaredField("ticketTracker"));
    for (int lap = 0; lap < LAPS; lap++) {
      if (lap <= LAPS / 2) m = new Meter();
      seen = 1;
      Arrays.fill(found, 0);
      Random r = new Random(5);
      Keeper k = new Keeper();
      for (int z = 0; z < WIDE; z++) for (int x = 0; x < WIDE; x++) k.addTicket(TicketType.PLAYER, new ChunkPos(x, z), 31, new ChunkPos(x, z));
      for (int i = 0; i < 200; i++) { ChunkPos p = new ChunkPos(r.nextInt(400) - 200, r.nextInt(400) - 200); k.addTicket(TicketType.FORCED, p, 31, p); }
      Object tracker = loading.get(k);
      Method run = MovementFamily.open(tracker.getClass().getDeclaredMethod("runDistanceUpdates", int.class)), ticks = MovementFamily.open(TickingTracker.class.getDeclaredMethod("runAllUpdates"));
      Object ticking = TickFamily.get(k, DistanceManager.class, "tickingTicketsTracker");
      Long2ObjectOpenHashMap<Collection<Ticket<?>>> all = (Long2ObjectOpenHashMap<Collection<Ticket<?>>>) map.get(k);
      List<ChunkPos> leave = new ArrayList<>();
      for (int t = 0; t < TICKS; t++) {
        ChunkPos[] asked = new ChunkPos[24];
        for (int i = 0; i < asked.length; i++) asked[i] = i < 20 ? new ChunkPos(r.nextInt(WIDE), r.nextInt(WIDE)) : i == 23 && t % 40 == 0 ? new ChunkPos(0, 0) : new ChunkPos(r.nextInt(120) - 40, r.nextInt(120) - 40);
        boolean portal = t % 60 == 7, port = t % 25 == 3;
        for (ChunkPos p : asked) if (all.get(p.toLong()) == null) found[1]++;
        m.start0(t == 0);
        for (ChunkPos p : asked) k.addTicket(TicketType.UNKNOWN, p, 33, p);
        if (portal) k.addRegionTicket(TicketType.PORTAL, asked[21], 3, new BlockPos(t, 0, 0));
        if (port) k.addRegionTicket(TicketType.POST_TELEPORT, asked[22], 1, t);
        k.purge();
        m.pause();
        if (t % 10 == 0) { ChunkPos p = new ChunkPos(r.nextInt(WIDE), r.nextInt(WIDE)); if (t % 20 == 0) { k.removeTicket(TicketType.PLAYER, p, 31, p); leave.add(p); } else if (!leave.isEmpty()) { p = leave.remove(0); k.addTicket(TicketType.PLAYER, p, 31, p); } }
        if (t == 220) for (int i = 0; i < WIDE * WIDE - 60; i++) { ChunkPos p = new ChunkPos(i % WIDE, i / WIDE); k.removeTicket(TicketType.PLAYER, p, 31, p); } // the players leave: a table far too large, then smaller
        run.invoke(tracker, Integer.MAX_VALUE);
        ticks.invoke(ticking);
        saw(all.size());
        if (t % 20 == 0) for (Long2ObjectMap.Entry<Collection<Ticket<?>>> e : all.long2ObjectEntrySet()) { found[2]++; saw(e.getLongKey()); long set = 0; for (Ticket<?> one : e.getValue()) set += one.toString().hashCode() * 0x9E3779B97F4A7C15L; saw(set); } // the game sorts a chunk's tickets of one level by where Java put their kinds, which no two starts share
      }
      m.stop0();
      digests.add(Long.toHexString(seen));
    }
    System.setOut(out);
    System.err.println("found: chunks whose level changed, chunks only asked for in passing, chunks looked over " + Arrays.toString(found));
    if (found[0] == 0 || found[1] == 0) throw new Error("something never happened");
    m.print("chunk-tick.ticket-expiry", TICKS, digests.size() == 1 ? digests.iterator().next() : "CHANGED-BETWEEN-LAPS");
    System.exit(0);
  }
}
