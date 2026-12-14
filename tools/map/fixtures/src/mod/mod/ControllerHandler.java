package mod;

import java.util.ArrayList;
import java.util.List;
import plat.Handler;

/** F1 held list: every slot read checks membership in a list the object keeps (another mod loops over get). */
public class ControllerHandler implements Handler {
  private final List<Object> handlers = new ArrayList<>();
  public void link(Object h) { handlers.add(h); }
  @Override public int size() { return handlers.size(); }
  @Override public Object get(int slot) {
    Object h = handlers.get(slot % handlers.size());
    if (!handlers.contains(h)) return null;
    return h;
  }
  /** negative: nobody calls this in a loop */
  public boolean has(Object o) { return handlers.contains(o); }
}
