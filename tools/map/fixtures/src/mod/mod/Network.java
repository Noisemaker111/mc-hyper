package mod;

import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import plat.Pos;

public class Network {
  /** F1 positive: a visited list kept in an ArrayList, checked and grown in the same loop. */
  public static List<Pos> walk(Pos start, int n) {
    List<Pos> seen = new ArrayList<>();
    List<Pos> todo = new ArrayList<>();
    todo.add(start);
    while (!todo.isEmpty()) {
      Pos p = todo.remove(todo.size() - 1);
      for (int d = -1; d <= 1; d += 2) {
        Pos q = p.next(d);
        if (Math.abs(q.x) < n && !seen.contains(q)) { seen.add(q); todo.add(q); }
      }
    }
    return seen;
  }

  /** F1 negative: the same walk with a hash set. */
  public static Set<Pos> walkSet(Pos start, int n) {
    Set<Pos> seen = new HashSet<>();
    List<Pos> todo = new ArrayList<>();
    todo.add(start);
    while (!todo.isEmpty()) {
      Pos p = todo.remove(todo.size() - 1);
      for (int d = -1; d <= 1; d += 2) {
        Pos q = p.next(d);
        if (Math.abs(q.x) < n && !seen.contains(q)) { seen.add(q); todo.add(q); }
      }
    }
    return seen;
  }
}
