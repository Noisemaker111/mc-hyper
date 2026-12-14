package plat;

/** A value type with equals and hashCode, like a block position. */
public class Pos {
  public final int x;
  public Pos(int x) { this.x = x; }
  public Pos next(int d) { return new Pos(x + d); }
  @Override public boolean equals(Object o) { return o instanceof Pos && ((Pos) o).x == x; }
  @Override public int hashCode() { return x; }
}
