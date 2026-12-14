package mod;

import java.util.ArrayDeque;
import java.util.Deque;
import java.util.HashSet;
import java.util.Set;
import plat.Pos;

/** F2 negative: the same walk, reached from no platform callback. */
public class Util {
  public static int walkOnce(Pos start) {
    Set<Pos> visited = new HashSet<>();
    Deque<Pos> queue = new ArrayDeque<>();
    queue.add(start);
    while (!queue.isEmpty()) {
      Pos p = queue.poll();
      for (int d = -1; d <= 1; d += 2) {
        Pos n = p.next(d);
        if (Math.abs(n.x) < 100 && visited.add(n)) queue.add(n);
      }
    }
    return visited.size();
  }
}
