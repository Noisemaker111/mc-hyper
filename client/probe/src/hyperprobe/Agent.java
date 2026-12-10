// Client probe agent: wraps LWJGL's OpenGL/Vulkan/SDL/GLFW entry points (library API, not game names) with read-only counters.
package hyperprobe;

import java.io.File;
import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.security.ProtectionDomain;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.jar.JarFile;

import org.objectweb.asm.ClassReader;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.Opcodes;
import org.objectweb.asm.Type;
import org.objectweb.asm.tree.AbstractInsnNode;
import org.objectweb.asm.tree.ClassNode;
import org.objectweb.asm.tree.InsnList;
import org.objectweb.asm.tree.InsnNode;
import org.objectweb.asm.tree.LdcInsnNode;
import org.objectweb.asm.tree.MethodInsnNode;
import org.objectweb.asm.tree.MethodNode;
import org.objectweb.asm.tree.VarInsnNode;

/**
 * -javaagent:probe.jar=out=FILE,log=FILE,boot=probe-boot.jar[,shots=DIR,w=W,h=H]
 *
 * Discovery is by library structure: a "terminal" LWJGL method is a native method or one that calls
 * org.lwjgl.system.JNI directly, so each driver call passes through exactly one terminal method and is counted once.
 * Natives are wrapped with the JVM's native-method prefix; everything else gets a call at method entry.
 * The wrappers only read arguments; every call still reaches the driver unchanged.
 */
public final class Agent {
    static final String PREFIX = "hyperprobe$";
    static final String BRIDGE = "hyperprobe/boot/Bridge";

    /** name -> {kind, argA, argB}; arg -1 = none, -2 = constant 1. Frame hooks use kind 100+frameKind. */
    static final Map<String, int[]> HOOKS = new HashMap<>();

    static void h(String name, int kind, int a, int b) {
        HOOKS.put(name, new int[]{kind, a, b, -1});
    }

    static void h3(String name, int kind, int a, int b, int c) {
        HOOKS.put(name, new int[]{kind, a, b, c});
    }

    static {
        int D = 1, M = 2, UIF = 3, U = 4, C = 5, MAP = 6, TEX = 7, SUB = 8, VKC = 9, VKC2 = 10, B = 11, MESH = 12, MESHM = 13, VKMAP = 14;
        // OpenGL draws
        h("glDrawArrays", D, 2, -1);
        h("glDrawArraysInstanced", D, 2, 3);
        h("glDrawArraysInstancedBaseInstance", D, 2, 3);
        h("glDrawElements", D, 1, -1);
        h("glDrawElementsInstanced", D, 1, 4);
        h("glDrawElementsBaseVertex", D, 1, -1);
        h("glDrawElementsInstancedBaseVertex", D, 1, 4);
        h("glDrawElementsInstancedBaseInstance", D, 1, 4);
        h("glDrawElementsInstancedBaseVertexBaseInstance", D, 1, 4);
        h("glDrawRangeElements", D, 3, -1);
        h("glDrawRangeElementsBaseVertex", D, 3, -1);
        h("glDrawArraysIndirect", M, -2, -1);
        h("glDrawElementsIndirect", M, -2, -1);
        int MC = 15, VKM = 16;
        h3("glMultiDrawArrays", MC, 3, 2, -1);
        h3("glMultiDrawElements", MC, 4, 1, -1);
        h3("glMultiDrawElementsBaseVertex", MC, 4, 1, -1);
        h("glMultiDrawArraysIndirect", M, 2, -1);
        h("glMultiDrawElementsIndirect", M, 3, -1);
        h("glMultiDrawArraysIndirectCount", M, 3, -1);
        h("glMultiDrawElementsIndirectCount", M, 4, -1);
        h("glMultiDrawArraysIndirectCountARB", M, 3, -1);
        h("glMultiDrawElementsIndirectCountARB", M, 4, -1);
        h("glDrawMeshTasksNV", MESH, 1, -1);
        h("glDrawMeshTasksIndirectNV", MESHM, -2, -1);
        h("glMultiDrawMeshTasksIndirectNV", MESHM, 1, -1);
        h("glMultiDrawMeshTasksIndirectCountNV", MESHM, 2, -1);
        h("glDrawMeshTasksEXT", MESH, 0, -1);
        h("glDrawMeshTasksIndirectEXT", MESHM, -2, -1);
        h("glMultiDrawMeshTasksIndirectEXT", MESHM, 1, -1);
        h("glMultiDrawMeshTasksIndirectCountEXT", MESHM, 2, -1);
        // OpenGL uploads and copies
        h("glBufferData", UIF, 1, 2);
        h("glNamedBufferData", UIF, 1, 2);
        h("glBufferStorage", UIF, 1, 2);
        h("glNamedBufferStorage", UIF, 1, 2);
        h("glBufferSubData", U, 2, -1);
        h("glNamedBufferSubData", U, 2, -1);
        h("glCopyBufferSubData", C, 4, -1);
        h("glCopyNamedBufferSubData", C, 4, -1);
        h("glMapBufferRange", MAP, 2, 3);
        h("glMapNamedBufferRange", MAP, 2, 3);
        h("glTexSubImage2D", TEX, 4, 5);
        h("glTextureSubImage2D", TEX, 4, 5);
        h("glUseProgram", B, -1, -1);
        h("glBindVertexArray", B, -1, -1);
        h("glBindProgramPipeline", B, -1, -1);
        // Vulkan
        h("vkCmdDraw", D, 1, 2);
        h("vkCmdDrawIndexed", D, 1, 2);
        h("vkCmdDrawIndirect", M, 3, -1);
        h("vkCmdDrawIndexedIndirect", M, 3, -1);
        for (String s : new String[]{"", "KHR", "AMD"}) {
            h("vkCmdDrawIndirectCount" + s, M, 5, -1);
            h("vkCmdDrawIndexedIndirectCount" + s, M, 5, -1);
        }
        h3("vkCmdDrawMultiEXT", VKM, 1, 2, 5);
        h3("vkCmdDrawMultiIndexedEXT", VKM, 1, 2, 5);
        h("vkCmdDrawMeshTasksEXT", MESH, 1, -1);
        h("vkCmdDrawMeshTasksIndirectEXT", MESHM, 3, -1);
        h("vkCmdDrawMeshTasksIndirectCountEXT", MESHM, 5, -1);
        h("vkCmdCopyBuffer", VKC, 3, 4);
        h("vkCmdCopyBuffer2", VKC2, 1, -1);
        h("vkCmdCopyBuffer2KHR", VKC2, 1, -1);
        h("vkCmdUpdateBuffer", U, 3, -1);
        h("vkMapMemory", VKMAP, 3, -1);
        h("vkQueueSubmit", SUB, 1, -1);
        h("vkQueueSubmit2", SUB, 1, -1);
        h("vkQueueSubmit2KHR", SUB, 1, -1);
        h("vkCmdBindPipeline", B, -1, -1);
        // Frame boundaries: 1 GLFW swap, 2 SDL GL swap, 3 Vulkan present
        h("glfwSwapBuffers", 101, 0, -1);
        h("SDL_GL_SwapWindow", 102, 0, -1);
        h("vkQueuePresentKHR", 103, -1, -1);
    }

    static volatile ClassLoader lwjglLoader;
    static final List<String> hooked = new ArrayList<>();

    public static void premain(String args, Instrumentation inst) throws Exception {
        Map<String, String> opts = new HashMap<>();
        if (args != null) {
            for (String kv : args.split(",")) {
                int i = kv.indexOf('=');
                if (i > 0) {
                    opts.put(kv.substring(0, i), kv.substring(i + 1));
                }
            }
        }
        String boot = opts.get("boot");
        if (boot == null) {
            File self = new File(Agent.class.getProtectionDomain().getCodeSource().getLocation().toURI());
            boot = new File(self.getParentFile(), "probe-boot.jar").getPath();
        }
        inst.appendToBootstrapClassLoaderSearch(new JarFile(boot));
        Probe.start(opts);
        Transformer t = new Transformer();
        inst.addTransformer(t, true);
        if (inst.isNativeMethodPrefixSupported()) {
            inst.setNativeMethodPrefix(t, PREFIX);
        } else {
            Probe.note("native-prefix-unsupported", "");
        }
    }

    static String normalize(String name) {
        if (name.length() > 3 && name.charAt(0) == 'n'
                && (name.startsWith("ngl") || name.startsWith("nvk") || name.startsWith("nSDL_") || name.startsWith("nglfw"))) {
            return name.substring(1);
        }
        return name;
    }

    static final class Transformer implements ClassFileTransformer {
        @Override
        public byte[] transform(ClassLoader loader, String name, Class<?> redefined, ProtectionDomain pd, byte[] bytes) {
            if (name == null || !name.startsWith("org/lwjgl/")) {
                return null;
            }
            boolean gl = name.startsWith("org/lwjgl/opengl/");
            boolean vk = name.startsWith("org/lwjgl/vulkan/");
            boolean win = name.equals("org/lwjgl/glfw/GLFW") || name.equals("org/lwjgl/sdl/SDLVideo");
            if (!gl && !vk && !win) {
                return null;
            }
            if (gl && lwjglLoader == null) {
                lwjglLoader = loader;
            }
            if (win && lwjglLoader == null) {
                lwjglLoader = loader;
            }
            try {
                return rewrite(name, bytes, gl || vk);
            } catch (Throwable e) {
                Probe.note("transform-failed", name + ": " + e);
                return null;
            }
        }
    }

    static final Map<String, Integer> apiIds = new HashMap<>();

    static synchronized int apiId(String name) {
        Integer id = apiIds.get(name);
        if (id == null) {
            if (apiIds.size() >= hyperprobe.boot.Bridge.api.length) {
                return -1;
            }
            id = apiIds.size();
            apiIds.put(name, id);
            hyperprobe.boot.Bridge.apiNames[id] = name;
        }
        return id;
    }

    static boolean callsJni(MethodNode m) {
        for (AbstractInsnNode in = m.instructions.getFirst(); in != null; in = in.getNext()) {
            if (in instanceof MethodInsnNode && ((MethodInsnNode) in).owner.equals("org/lwjgl/system/JNI")) {
                return true;
            }
        }
        return false;
    }

    static byte[] rewrite(String cls, byte[] bytes, boolean countCalls) {
        ClassNode cn = new ClassNode();
        new ClassReader(bytes).accept(cn, 0);
        List<MethodNode> added = new ArrayList<>();
        boolean changed = false;
        for (MethodNode m : cn.methods) {
            if ((m.access & Opcodes.ACC_STATIC) == 0) {
                continue;
            }
            boolean nat = (m.access & Opcodes.ACC_NATIVE) != 0;
            if (!nat && !callsJni(m)) {
                continue;
            }
            int[] hook = HOOKS.get(normalize(m.name));
            Type[] params = Type.getArgumentTypes(m.desc);
            InsnList pre = new InsnList();
            if (countCalls) {
                pre.add(new MethodInsnNode(Opcodes.INVOKESTATIC, BRIDGE, "call", "()V", false));
            }
            if (hook != null) {
                int id = apiId(normalize(m.name));
                if (id >= 0) {
                    pre.add(new LdcInsnNode(id));
                    pre.add(new MethodInsnNode(Opcodes.INVOKESTATIC, BRIDGE, "api", "(I)V", false));
                }
                if (hook[0] > 100) {
                    pre.add(new LdcInsnNode(hook[0] - 100));
                    pre.add(argLong(params, hook[1]));
                    pre.add(new MethodInsnNode(Opcodes.INVOKESTATIC, BRIDGE, "frame", "(IJ)V", false));
                } else if (hook[0] == 15 || hook[0] == 16) {
                    pre.add(new LdcInsnNode(hook[0]));
                    pre.add(argLong(params, hook[1]));
                    pre.add(argLong(params, hook[2]));
                    pre.add(argLong(params, hook[3]));
                    pre.add(new MethodInsnNode(Opcodes.INVOKESTATIC, BRIDGE, "ev3", "(IJJJ)V", false));
                } else {
                    pre.add(new LdcInsnNode(hook[0]));
                    pre.add(argLong(params, hook[1]));
                    pre.add(argLong(params, hook[2]));
                    pre.add(new MethodInsnNode(Opcodes.INVOKESTATIC, BRIDGE, "ev", "(IJJ)V", false));
                }
                synchronized (hooked) {
                    hooked.add(cls.substring(cls.lastIndexOf('/') + 1) + "." + m.name + m.desc + (nat ? " native" : ""));
                }
            }
            if (pre.size() == 0) {
                continue;
            }
            changed = true;
            if (nat) {
                MethodNode w = new MethodNode(m.access & ~Opcodes.ACC_NATIVE, m.name, m.desc, m.signature,
                        m.exceptions.toArray(new String[0]));
                m.name = PREFIX + m.name;
                w.instructions.add(pre);
                int slot = 0;
                for (Type p : params) {
                    w.instructions.add(new VarInsnNode(p.getOpcode(Opcodes.ILOAD), slot));
                    slot += p.getSize();
                }
                w.instructions.add(new MethodInsnNode(Opcodes.INVOKESTATIC, cn.name, m.name, m.desc, false));
                w.instructions.add(new InsnNode(Type.getReturnType(m.desc).getOpcode(Opcodes.IRETURN)));
                added.add(w);
            } else {
                m.instructions.insert(pre);
            }
        }
        if (!changed) {
            return null;
        }
        cn.methods.addAll(added);
        ClassWriter cw = new ClassWriter(ClassWriter.COMPUTE_MAXS);
        cn.accept(cw);
        return cw.toByteArray();
    }

    /** Loads parameter idx widened to long; -1 = 0, -2 = 1. Non-numeric parameters load 0. */
    static InsnList argLong(Type[] params, int idx) {
        InsnList l = new InsnList();
        if (idx < 0 || idx >= params.length) {
            l.add(new LdcInsnNode(idx == -2 ? 1L : 0L));
            return l;
        }
        int slot = 0;
        for (int i = 0; i < idx; i++) {
            slot += params[i].getSize();
        }
        Type p = params[idx];
        switch (p.getSort()) {
            case Type.LONG:
                l.add(new VarInsnNode(Opcodes.LLOAD, slot));
                break;
            case Type.INT:
            case Type.SHORT:
            case Type.BYTE:
            case Type.CHAR:
                l.add(new VarInsnNode(Opcodes.ILOAD, slot));
                l.add(new InsnNode(Opcodes.I2L));
                break;
            default:
                l.add(new LdcInsnNode(0L));
                break;
        }
        return l;
    }
}
