package mod;

import java.util.ArrayList;
import java.util.List;
import plat.BlockEntity;
import plat.Pos;

/** F3 positive: a rebuild that notifies once per linked member through a lambda. */
public class Controller extends BlockEntity {
  private final List<Pos> linked = new ArrayList<>();
  public void rebuild() { linked.forEach(p -> register(p)); }
  private void register(Pos p) { if (p.x >= 0) setChanged(); }
}
