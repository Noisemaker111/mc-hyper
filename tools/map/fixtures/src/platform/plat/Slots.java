package plat;

/** An inventory with numbered slots. */
public interface Slots {
  int getSlots();
  Object getStack(int slot);
  Object insert(int slot, Object stack);
}
