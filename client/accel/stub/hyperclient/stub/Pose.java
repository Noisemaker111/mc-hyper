// Compile-only stand-in for the game's pose (matrix stack entry); pose() and transformNormal() are remapped to the methods the cuboid compiler calls.
package hyperclient.stub;

import org.joml.Matrix4f;
import org.joml.Vector3f;
import org.joml.Vector3fc;

public final class Pose {
    public Matrix4f pose() {
        throw new AssertionError();
    }

    public Vector3f transformNormal(Vector3fc normal, Vector3f dest) {
        throw new AssertionError();
    }
}
