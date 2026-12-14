package mod;

import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Deque;
import java.util.List;
import plat.Block;
import plat.Pos;

/** F2 positive: every neighbour change walks the whole network. */
public class PipeBlock extends Block {
  @Override public void neighborChanged(Pos pos) { markDirty(pos); }
  static void markDirty(Pos start) {
    List<Pos> visited = new ArrayList<>();
    Deque<Pos> queue = new ArrayDeque<>();
    queue.add(start);
    while (!queue.isEmpty()) {
      Pos p = queue.poll();
      for (int d = -1; d <= 1; d += 2) {
        Pos n = p.next(d);
        if (Math.abs(n.x) < 100 && !visited.contains(n)) { visited.add(n); queue.add(n); }
      }
    }
  }
}
