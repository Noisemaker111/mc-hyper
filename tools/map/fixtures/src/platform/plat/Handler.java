package plat;

/** Something other mods read slot by slot. */
public interface Handler {
  int size();
  Object get(int slot);
}
