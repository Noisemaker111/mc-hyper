package com.mojang.blaze3d.vertex;
public class VertexBuffer implements AutoCloseable {
    public enum Usage { STATIC, DYNAMIC }
    /** The mesh last put on the card, and each place it was drawn at since. */
    public static MeshData mesh;
    public static final java.util.List<org.joml.Matrix4f> DRAWN = new java.util.ArrayList<>();
    public VertexBuffer(Usage how) {}
    public void upload(MeshData what) { mesh = what; }
    public void bind() {}
    public static void unbind() {}
    public void drawWithShader(org.joml.Matrix4f where, org.joml.Matrix4f lens, net.minecraft.client.renderer.ShaderInstance with) { DRAWN.add(new org.joml.Matrix4f(where)); }
    public void close() {}
}
