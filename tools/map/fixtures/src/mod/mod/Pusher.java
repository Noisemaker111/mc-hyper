package mod;

import java.util.List;
import plat.Slots;

public class Pusher {
  /** F4 positive: each attempt scans the slots for a place, stopping when it finds one. */
  public static Object insert(Slots s, Object stack) {
    for (int i = 0; i < s.getSlots(); i++) {
      Object rest = s.insert(i, stack);
      if (rest == null) return null;
    }
    return stack;
  }
  public static void pushAll(Slots s, List<Object> items) { for (Object o : items) insert(s, o); }

  /** F4 negative: a walk over every slot (a copy), no attempt and no early end. */
  public static void copy(Slots from, List<Object> out) {
    for (int i = 0; i < from.getSlots(); i++) out.add(from.getStack(i));
  }
  public static void copyAll(List<Slots> all, List<Object> out) { for (Slots s : all) copy(s, out); }
}
