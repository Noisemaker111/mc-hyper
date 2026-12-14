package plat;

import java.util.ArrayDeque;

/** Not repeat-safe: every call adds to a deque. */
public class PoseStack {
  private final ArrayDeque<Object> stack = new ArrayDeque<>();
  public void pushPose() { stack.addLast(new Object()); }
}
