// NeoForge's own event bus posting to handlers of every kind it knows: 24 small ones, as mods add for every creature every tick. The digest holds which handler saw which event, in order, with cancelling, handlers coming and going, and one that throws.
import java.security.MessageDigest;
import java.util.*;
import java.util.function.Consumer;
import net.neoforged.bus.api.*;

public class EventFamily {
  public static class Tick extends Event { long who; Tick(long w) { who = w; } }
  public static class Hurt extends Event implements ICancellableEvent { long who; Hurt(long w) { who = w; } }

  static long seen = 17;
  static void see(int handler, long who) { seen = seen * 31 + handler * 1000003L + who; }

  public static class Marked {
    @SubscribeEvent(priority = EventPriority.HIGH) public static void tick(Tick e) { if (e.who % 3 == 0) see(100, e.who); }
    @SubscribeEvent public static void hurt(Hurt e) { see(101, e.who); }
    @SubscribeEvent(receiveCanceled = true, priority = EventPriority.LOWEST) public static void always(Hurt e) { see(102, e.who + (e.isCanceled() ? 7 : 0)); }
  }
  public static class Held {
    final int id; Held(int i) { id = i; }
    @SubscribeEvent public void tick(Tick e) { if (e.who % 5 == 1) see(id, e.who); }
    @SubscribeEvent(priority = EventPriority.LOW) public void hurt(Hurt e) { see(id, e.who); }
  }

  public static void main(String[] a) throws Exception {
    List<String> failed = new ArrayList<>();
    IEventBus bus = BusBuilder.builder().setExceptionHandler((b, e, list, i, t) -> failed.add(e.getClass().getSimpleName() + " " + list.length + " " + i + " " + t.getMessage() + " " + (list[i] != null))).build();
    bus.register(Marked.class);
    for (int i = 0; i < 6; i++) bus.register(new Held(200 + i));
    // each from its own place in the code, as mods' are
    bus.addListener(Tick.class, (Tick e) -> { if (e.who % 7 == 0) see(1, e.who); });
    bus.addListener(Tick.class, (Tick e) -> { if (e.who % 7 == 1) see(2, e.who); });
    bus.addListener(Tick.class, (Tick e) -> { if (e.who % 7 == 2) see(3, e.who); });
    bus.addListener(Tick.class, (Tick e) -> { if (e.who % 7 == 3) see(4, e.who); });
    bus.addListener(Tick.class, (Tick e) -> { if (e.who % 7 == 4) see(5, e.who); });
    bus.addListener(EventPriority.LOWEST, Tick.class, (Tick e) -> { if (e.who % 9 == 5) see(6, e.who); });
    bus.addListener(EventPriority.HIGHEST, Hurt.class, (Hurt e) -> { if (e.who % 4 == 0) e.setCanceled(true); });
    bus.addListener(Hurt.class, (Hurt e) -> see(7, e.who));
    bus.addListener(EventPriority.LOW, true, Hurt.class, (Hurt e) -> see(8, e.who));
    Meter tick = new Meter(), hurt = new Meter();
    int n = 200_000;
    for (int lap = 0; lap < 12; lap++) {
      tick.start(); for (int i = 0; i < n; i++) bus.post(new Tick(i)); tick.stop();
      hurt.start(); for (int i = 0; i < n; i++) bus.post(new Hurt(i)); hurt.stop();
    }
    // one comes, throws now and then, and goes; posts go on meanwhile
    Consumer<Tick> angry = e -> { if (e.who % 977 == 0) throw new IllegalStateException("at " + e.who); see(9, e.who); };
    int thrown = 0;
    bus.addListener(Tick.class, angry);
    for (int i = 0; i < 20_000; i++) try { bus.post(new Tick(i)); } catch (IllegalStateException e) { thrown++; }
    bus.unregister(angry);
    for (int i = 0; i < 20_000; i++) bus.post(new Tick(i));
    MessageDigest d = MessageDigest.getInstance("SHA-256");
    String digest = HexFormat.of().formatHex(d.digest((seen + " " + thrown + " " + failed).getBytes()));
    tick.print("event-dispatch.tick", n, digest);
    hurt.print("event-dispatch.cancellable", n, digest);
  }
}
