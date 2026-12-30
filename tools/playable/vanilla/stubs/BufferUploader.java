package com.mojang.blaze3d.vertex;
public class BufferUploader {
    /** Each mesh, the number of the texture it would be drawn with, the colour over the whole of it, the part of the window it is held to, and the two rules it is mixed with what is there by. */
    public static final java.util.List<Object[]> KEPT = new java.util.ArrayList<>();
    /** Who draws it, for whoever wants to know. */
    public static java.util.function.Supplier<Object[]> WHO = () -> new Object[2];
    public static void drawWithShader(MeshData mesh) { Object[] who = WHO.get(); KEPT.add(new Object[] { mesh, com.mojang.blaze3d.systems.RenderSystem.getShaderTexture(0), com.mojang.blaze3d.systems.RenderSystem.getShaderColor().clone(), org.lwjgl.opengl.GL11.only, org.lwjgl.opengl.GL11.mixed ? org.lwjgl.opengl.GL11.from * 1000 + org.lwjgl.opengl.GL11.to : 0, who[0], who[1] }); }
    public static void reset() {}
}
