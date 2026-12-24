// Compile against the unmodified 1.21.1 inner Mojang server JAR.
// Mojang mappings: h = OctahedralGroup, h.a(h) = compose, h.a() = inverse.
package conformance;

public class VanillaGroup1211 {
  public static void main(String[] args) throws Exception {
    Class<?> group = Class.forName("h");
    var compose = group.getMethod("a", group);
    var inverse = group.getMethod("a");
    var identity = group.getField("a").get(null);
    int count = 0;
    for (Object g : (Object[]) group.getMethod("values").invoke(null)) {
      Object inv = inverse.invoke(g);
      if (compose.invoke(g, inv) != identity || compose.invoke(inv, g) != identity) {
        throw new AssertionError(((Enum<?>) g).name());
      }
      ++count;
    }
    System.out.println("OctahedralGroup inverses: " + count);
  }
}
