package plat;

/** A change notification: repeat-safe (sets a flag, forwards to a static hook that only reads). */
public class BlockEntity {
  protected boolean dirty;
  protected Pos pos = new Pos(0);
  public void setChanged() { dirty = true; changed(pos); }
  static void changed(Pos p) { if (p.x > 1000) System.getProperty("x"); }
}
