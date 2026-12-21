// Compile-only stand-in for the game's vertex consumer interface. addVertex is remapped to the 11-argument vertex method the cuboid compiler
// calls; the hyper$ methods are injected by the agent (defaults on the interface, overrides on the UV-remapping wrapper).
package hyperclient.stub;

public interface VertexConsumer {
    void addVertex(float x, float y, float z, int color, float u, float v, int overlay, int light, float nx, float ny, float nz);

    /** 0 = any consumer (call addVertex as the stock code does); 2 = a UV-remapping wrapper (delegate + u/v mapping). */
    int hyper$kind();

    VertexConsumer hyper$delegate();

    float hyper$u(float u);

    float hyper$v(float v);
}
