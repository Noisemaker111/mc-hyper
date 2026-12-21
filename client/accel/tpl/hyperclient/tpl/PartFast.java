// Hot path merged into the game's model part class (methods renamed hyper$*, stubs remapped to the classes found by structure).
//
// Emits exactly what the stock cuboid compiler emits, with the same calls in the same order: every vertex position goes through the same
// JOML Matrix4f.transformPosition on the same floats, every face normal through the same Pose.transformNormal, every UV through the
// wrapper's own mapping calls, and the result through the same 11-argument addVertex. What it skips is repeated work whose result is
// already known: a cuboid's 24 face vertices share 8 corners (transformed once each, same inputs -> same bits), all faces with one
// direction share one normal (transformed once per part, not once per face), and the Cube -> Polygon -> Vertex object walk and the
// per-vertex dispatch through the UV wrapper become flat arrays and one direct call. Bridge.compile builds the arrays by running the
// stock compiler once and checks every part against it (fail closed: any difference keeps that part on the stock path).
package hyperclient.tpl;

import hyperclient.boot.Bridge;
import hyperclient.stub.ModelPart;
import hyperclient.stub.Pose;
import hyperclient.stub.VertexConsumer;
import org.joml.Matrix4f;
import org.joml.Vector3f;
import org.joml.Vector3fc;

final class PartFast {
    private PartFast() {
    }

    /** Called at the head of the part's compile method; true = done (stock body skipped), false = run the stock body. */
    static boolean fast(ModelPart self, Pose pose, VertexConsumer buffer, int light, int overlay, int color) {
        if (!Bridge.on) {
            return false;
        }
        Object c = self.hyper$c;
        if (c == null) {
            c = Bridge.compile(self, pose, buffer);
            self.hyper$c = c;
        }
        if (!(c instanceof Object[])) {
            Bridge.stockParts++;
            return false;
        }
        Object[] g = (Object[]) c;
        emit(g, pose, buffer, light, overlay, color);
        Bridge.fastParts++;
        return true;
    }

    static void emit(Object[] g, Pose pose, VertexConsumer buffer, int light, int overlay, int color) {
        float[] pos = (float[]) g[0];
        float[] uv = (float[]) g[1];
        int[] pi = (int[]) g[2];
        int[] ni = (int[]) g[3];
        Object[] normals = (Object[]) g[4];
        int nv = pi.length;
        Vector3f s = new Vector3f();
        float[] n = new float[normals.length * 3];
        for (int i = 0, k = 0; i < normals.length; i++, k += 3) {
            Vector3f r = pose.transformNormal((Vector3fc) normals[i], s);
            n[k] = r.x();
            n[k + 1] = r.y();
            n[k + 2] = r.z();
        }
        Matrix4f m = pose.pose();
        float[] t = new float[pos.length];
        for (int k = 0; k < pos.length; k += 3) {
            Vector3f r = m.transformPosition(pos[k], pos[k + 1], pos[k + 2], s);
            t[k] = r.x();
            t[k + 1] = r.y();
            t[k + 2] = r.z();
        }
        if (buffer.hyper$kind() == 2) {
            // The UV wrapper's own addVertex is delegate.addVertex(x, y, z, color, map.u(u), map.v(v), ...): same calls, one hop fewer.
            VertexConsumer d = buffer.hyper$delegate();
            for (int i = 0; i < nv; i++) {
                int p = pi[i] * 3, q = ni[i] * 3;
                d.addVertex(t[p], t[p + 1], t[p + 2], color, buffer.hyper$u(uv[2 * i]), buffer.hyper$v(uv[2 * i + 1]), overlay, light, n[q], n[q + 1], n[q + 2]);
            }
        } else {
            for (int i = 0; i < nv; i++) {
                int p = pi[i] * 3, q = ni[i] * 3;
                buffer.addVertex(t[p], t[p + 1], t[p + 2], color, uv[2 * i], uv[2 * i + 1], overlay, light, n[q], n[q + 1], n[q + 2]);
            }
        }
    }
}
