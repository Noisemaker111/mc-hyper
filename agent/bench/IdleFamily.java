// The same chunk tick as TickFamily with the game's own holders of chunks, which are asked after every tick for blocks and light to send: most have none. What each sends, and in which order, is compared.
public class IdleFamily {
  public static void main(String[] a) throws Throwable {
    TickFamily.holders = true;
    TickFamily.main(a);
  }
}
