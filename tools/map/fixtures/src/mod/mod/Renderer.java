package mod;

import java.util.List;
import plat.PoseStack;
import plat.Pos;

/** F3 negative: the call repeated per element is not repeat-safe. */
public class Renderer {
  private final PoseStack poses = new PoseStack();
  public void draw(List<Pos> all) { for (Pos p : all) if (p.x > 0) poses.pushPose(); }
}
