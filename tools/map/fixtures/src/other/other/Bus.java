package other;

import plat.Handler;

/** Another mod reading every slot of any Handler: makes Handler.get a per-element call. */
public class Bus {
  public static int count(Handler h) {
    int c = 0;
    for (int i = 0; i < h.size(); i++) if (h.get(i) != null) c++;
    return c;
  }
}
