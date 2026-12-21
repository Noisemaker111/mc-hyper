// Headless check of the accelerator against the real game classes (no window, no GPU): every entity and block-entity model the game defines
// (LayerDefinitions.createRoots), random poses, three consumer kinds; stock path (Bridge.on = false) vs fast path, compared byte for byte.
// Then a timing pass over a farm's mob mix and a storage room's block entities. Run by `bun tools/client-accel.ts test`.
// This file is test code: it names 26.x classes on purpose (it is compiled against one client jar); the agent itself never does.
package hyperclient.test;

import com.mojang.blaze3d.vertex.BufferBuilder;
import com.mojang.blaze3d.vertex.ByteBufferBuilder;
import com.mojang.blaze3d.vertex.DefaultVertexFormat;
import com.mojang.blaze3d.vertex.MeshData;
import com.mojang.blaze3d.vertex.PoseStack;
import com.mojang.blaze3d.vertex.VertexConsumer;
import com.mojang.renderpearl.api.pipeline.PrimitiveTopology;
import hyperclient.boot.Bridge;
import java.nio.ByteBuffer;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Random;
import net.minecraft.SharedConstants;
import net.minecraft.client.model.geom.LayerDefinitions;
import net.minecraft.client.model.geom.ModelLayerLocation;
import net.minecraft.client.model.geom.ModelPart;
import net.minecraft.client.model.geom.builders.LayerDefinition;
import net.minecraft.client.renderer.SpriteCoordinateExpander;
import net.minecraft.client.renderer.texture.UvMapping;
import net.minecraft.server.Bootstrap;

public final class ModelTest {
    static final class Map01 implements UvMapping {
        final float u0, u1, v0, v1;

        Map01(float u0, float u1, float v0, float v1) {
            this.u0 = u0;
            this.u1 = u1;
            this.v0 = v0;
            this.v1 = v1;
        }

        @Override
        public float getU(float f) {
            float d = u1 - u0;
            return u0 + d * f;
        }

        @Override
        public float getV(float f) {
            float d = v1 - v0;
            return v0 + d * f;
        }
    }

    /** A consumer the agent knows nothing about: records every 11-argument vertex call's bits. */
    static final class Rec implements VertexConsumer {
        final List<int[]> v = new ArrayList<>();

        @Override
        public void addVertex(float x, float y, float z, int c, float u, float w, int o, int l, float nx, float ny, float nz) {
            v.add(new int[]{Float.floatToRawIntBits(x), Float.floatToRawIntBits(y), Float.floatToRawIntBits(z), c, Float.floatToRawIntBits(u),
                Float.floatToRawIntBits(w), o, l, Float.floatToRawIntBits(nx), Float.floatToRawIntBits(ny), Float.floatToRawIntBits(nz)});
        }

        public VertexConsumer addVertex(float x, float y, float z) {
            throw new UnsupportedOperationException();
        }

        public VertexConsumer setColor(int r, int g, int b, int a) {
            throw new UnsupportedOperationException();
        }

        public VertexConsumer setColor(int c) {
            throw new UnsupportedOperationException();
        }

        public VertexConsumer setUv(float u, float v) {
            throw new UnsupportedOperationException();
        }

        public VertexConsumer setUv1(int u, int v) {
            throw new UnsupportedOperationException();
        }

        public VertexConsumer setUv2(int u, int v) {
            throw new UnsupportedOperationException();
        }

        public VertexConsumer setUv3(float u, float v) {
            throw new UnsupportedOperationException();
        }

        public VertexConsumer setNormal(float x, float y, float z) {
            throw new UnsupportedOperationException();
        }

        public VertexConsumer setLineWidth(float w) {
            throw new UnsupportedOperationException();
        }

        public VertexConsumer setOverlay(int o) {
            throw new UnsupportedOperationException();
        }

        public VertexConsumer setLight(int l) {
            throw new UnsupportedOperationException();
        }
    }

    record Model(String name, ModelPart root, List<ModelPart> parts) {
    }

    static void pose(Model m, Random r, PoseStack ps) {
        for (ModelPart p : m.parts) {
            p.resetPose();
            if (r.nextInt(4) > 0) {
                p.xRot = (r.nextFloat() - 0.5f) * 7;
                p.yRot = (r.nextFloat() - 0.5f) * 7;
                p.zRot = r.nextInt(3) == 0 ? 0 : (r.nextFloat() - 0.5f) * 7;
            }
            if (r.nextInt(3) == 0) {
                p.x += r.nextFloat() * 4 - 2;
                p.y += r.nextFloat() * 4 - 2;
                p.z += r.nextFloat() * 4 - 2;
            }
            int s = r.nextInt(12);
            if (s == 0) {
                p.xScale = p.yScale = p.zScale = 0; // degenerate: NaN normals after normalize
            } else if (s == 1) {
                p.xScale = 1.7f;
                p.yScale = -0.6f;
                p.zScale = 0.9f;
            }
        }
        ps.translate((r.nextFloat() - 0.5f) * 60, (r.nextFloat() - 0.5f) * 30, (r.nextFloat() - 0.5f) * 60);
        ps.last().rotate(new org.joml.Quaternionf().rotationXYZ(r.nextFloat() * 6, r.nextFloat() * 6, r.nextFloat() * 6));
        if (r.nextBoolean()) {
            ps.scale(-1, -1, 1);
        }
    }

    static byte[] bytes(MeshData d) {
        if (d == null) {
            return new byte[0];
        }
        ByteBuffer b = d.vertexBuffer();
        byte[] out = new byte[b.remaining()];
        b.duplicate().get(out);
        d.close();
        return out;
    }

    /** Byte compare, skipping each vertex's padding byte (offset 35 of 36: written by no one, read by no shader). Returns differing bytes. */
    static long diffBytes(byte[] a, byte[] b) {
        if (a.length != b.length) {
            return Math.max(a.length, b.length);
        }
        long d = 0;
        for (int i = 0; i < a.length; i++) {
            if (i % 36 != 35 && a[i] != b[i]) {
                d++;
            }
        }
        return d;
    }

    public static void main(String[] args) throws Exception {
        int trials = args.length > 0 ? Integer.parseInt(args[0]) : 40;
        int benchIters = args.length > 1 ? Integer.parseInt(args[1]) : 2000;
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        Map<ModelLayerLocation, LayerDefinition> roots = LayerDefinitions.createRoots();
        List<Model> models = new ArrayList<>();
        for (Map.Entry<ModelLayerLocation, LayerDefinition> e : roots.entrySet()) {
            ModelPart root = e.getValue().bakeRoot();
            models.add(new Model(e.getKey().toString(), root, root.getAllParts()));
        }
        System.out.println("{\"models\":" + models.size() + "}");
        ByteBufferBuilder ba = new ByteBufferBuilder(1 << 24), bb = new ByteBufferBuilder(1 << 24);
        long vertices = 0, badBytes = 0, badModels = 0, recCalls = 0;
        List<String> bad = new ArrayList<>();
        for (int t = 0; t < trials; t++) {
            for (Model m : models) {
                long seed = t * 1000003L + m.name.hashCode();
                Random r = new Random(seed);
                int light = r.nextInt(), overlay = r.nextInt(), color = r.nextInt(), kind = t % 3;
                Map01 map = new Map01(r.nextFloat(), r.nextFloat(), r.nextFloat(), r.nextFloat());
                byte[][] out = new byte[2][];
                Rec[] recs = new Rec[2];
                for (int pass = 0; pass < 2; pass++) {
                    Bridge.on = pass == 1;
                    PoseStack ps = new PoseStack();
                    pose(m, new Random(seed), ps);
                    BufferBuilder buf = new BufferBuilder(pass == 0 ? ba : bb, PrimitiveTopology.QUADS, DefaultVertexFormat.ENTITY);
                    if (kind == 2) {
                        recs[pass] = new Rec();
                        m.root.render(ps, recs[pass], light, overlay, color);
                        out[pass] = new byte[0];
                    } else {
                        VertexConsumer c = kind == 1 ? new SpriteCoordinateExpander(buf, map) : buf;
                        m.root.render(ps, c, light, overlay, color);
                    }
                    out[pass] = bytes(buf.build());
                }
                long d = diffBytes(out[0], out[1]);
                if (kind == 2) {
                    recCalls += recs[0].v.size();
                    if (recs[0].v.size() != recs[1].v.size()) {
                        d += 1 + Math.abs(recs[0].v.size() - recs[1].v.size());
                    } else {
                        for (int i = 0; i < recs[0].v.size(); i++) {
                            if (!java.util.Arrays.equals(recs[0].v.get(i), recs[1].v.get(i))) {
                                d++;
                            }
                        }
                    }
                }
                vertices += out[0].length / 36 + (kind == 2 ? recs[0].v.size() : 0);
                if (d != 0) {
                    badBytes += d;
                    badModels++;
                    if (bad.size() < 20) {
                        bad.add(m.name + " trial " + t + " kind " + kind + ": " + d);
                    }
                }
            }
        }
        Bridge.on = true;
        System.out.println("{\"parity\":{\"trials\":" + trials + ",\"modelRenders\":" + (long) trials * models.size() + ",\"vertices\":" + vertices
                + ",\"recordedCalls\":" + recCalls + ",\"differingBytes\":" + badBytes + ",\"differingRenders\":" + badModels + ",\"examples\":\"" + String.join("; ", bad)
                + "\",\"partsCompiled\":" + Bridge.compiled + ",\"partsRefused\":" + Bridge.refused + ",\"notes\":" + Bridge.notes.size() + "}}");
        for (String n : Bridge.notes) {
            if (!n.startsWith("agent") && !n.startsWith("consumer") && !n.startsWith("uv wrapper")) {
                System.out.println("{\"note\":\"" + n.replace("\"", "'") + "\"}");
            }
        }
        rawBench(ba, benchIters);
        bench(models, ba, benchIters, "farm", "cow", "pig", "sheep", "chicken", "villager", "creeper", "horse");
        bench(models, ba, benchIters, "storage", "chest", "shulker", "skull", "decorated_pot");
        ba.close();
        bb.close();
    }

    /** The buffer's own cost: ns per 11-argument addVertex on a BufferBuilder with constant arguments (no model, no transform). */
    static void rawBench(ByteBufferBuilder buf, int iters) {
        double best = Double.MAX_VALUE;
        for (int round = 0; round < 6; round++) {
            long t0 = System.nanoTime();
            for (int it = 0; it < iters; it++) {
                BufferBuilder b = new BufferBuilder(buf, PrimitiveTopology.QUADS, DefaultVertexFormat.ENTITY);
                for (int i = 0; i < 10000; i++) {
                    b.addVertex(i * 0.1f, 1.5f, -2.25f, -1, 0.25f, 0.75f, 0xA0000, 0xF000F0, 0f, 1f, 0f);
                }
                b.build().close();
            }
            best = Math.min(best, (System.nanoTime() - t0) / (iters * 10000.0));
        }
        System.out.printf("{\"bench\":\"raw addVertex\",\"ns_per_vertex\":%.2f}%n", best);
    }

    /** ns per vertex and µs per model, stock vs fast, over the models whose layer name contains one of the words (through a UV wrapper, as in game). */
    static void bench(List<Model> all, ByteBufferBuilder buf, int iters, String label, String... words) {
        List<Model> ms = new ArrayList<>();
        for (Model m : all) {
            for (String w : words) {
                if (m.name.contains(w) && !m.name.contains("armor") && !m.name.contains("saddle")) {
                    ms.add(m);
                    break;
                }
            }
        }
        Random r = new Random(7);
        PoseStack[] poses = new PoseStack[ms.size()];
        for (int i = 0; i < ms.size(); i++) {
            poses[i] = new PoseStack();
            pose(ms.get(i), r, poses[i]);
        }
        Map01 map = new Map01(0.1f, 0.2f, 0.3f, 0.4f);
        double[] ns = new double[2];
        long verts = 0;
        for (int round = 0; round < 6; round++) {
            for (int pass = 0; pass < 2; pass++) {
                Bridge.on = pass == 1;
                long t0 = System.nanoTime();
                long v = 0;
                for (int it = 0; it < iters; it++) {
                    BufferBuilder b = new BufferBuilder(buf, PrimitiveTopology.QUADS, DefaultVertexFormat.ENTITY);
                    VertexConsumer c = new SpriteCoordinateExpander(b, map);
                    for (int i = 0; i < ms.size(); i++) {
                        ms.get(i).root.render(poses[i], c, 0xF000F0, 0xA0000, -1);
                    }
                    MeshData d = b.build();
                    if (d != null) {
                        v += d.drawState().vertexCount();
                        d.close();
                    }
                }
                long dt = System.nanoTime() - t0;
                if (round >= 2) {
                    ns[pass] += dt;
                    if (pass == 0) {
                        verts += v;
                    }
                }
            }
        }
        Bridge.on = true;
        long renders = 4L * iters * ms.size();
        System.out.printf("{\"bench\":\"%s\",\"models\":%d,\"verticesPerModel\":%.1f,\"stock_ns_per_vertex\":%.2f,\"fast_ns_per_vertex\":%.2f,"
                + "\"stock_us_per_model\":%.3f,\"fast_us_per_model\":%.3f,\"speedup\":%.2f}%n", label, ms.size(), (double) verts / renders,
                ns[0] / verts, ns[1] / verts, ns[0] / renders / 1000, ns[1] / renders / 1000, ns[0] / ns[1]);
    }
}
