// Family "event-dispatch": NeoForge's event bus asks each handler in turn through a wrapper, a cancel check that reads an annotation by reflection, and an
// interface call nothing can see through. No Blood: the handlers are mods' Java. For an event posted often the list becomes one generated method.
package mchyper.patch;

import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.lang.reflect.Method;
import java.util.*;
import java.util.function.*;
import mchyper.bridge.Events;
import mchyper.map.ShapeHash;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

/**
 * The method calls the same handlers in the same order with the same event, checks for a cancelled event where the bus's wrappers do, and hands an
 * exception to the bus's own handler with the same index. The bus and its three wrappers must be the code this was written from.
 */
public final class EventPatch extends FamilyPatch implements Opcodes {
    private static final String B = "net/neoforged/bus/", BUS = B + "EventBus", EVENT = B + "api/Event", LISTENER = B + "api/EventListener", CANCEL = B + "api/ICancellableEvent", FAILED = B + "api/IEventExceptionHandler",
        POST = "(L" + EVENT + ";[L" + LISTENER + ";)L" + EVENT + ";", RUN = "mchyper/bridge/Events$Run", EVENTS = "mchyper/bridge/Events", ARGS = "(Ljava/lang/Object;Ljava/lang/Object;[Ljava/lang/Object;)V";
    /** Class, method, descriptor, shape hash. */
    private static final String[][] PINS = {
        { BUS, "post", POST, "b90fb192378381e6" },
        { B + "SubscribeEventListener", "invoke", "(L" + EVENT + ";)V", "208eba4ff50cdd3e" },
        { B + "ConsumerEventHandler", "invoke", "(L" + EVENT + ";)V", "2fa0639b8447819e" },
        { B + "ConsumerEventHandler$WithPredicate", "invoke", "(L" + EVENT + ";)V", "ab27832ccbcdb2d2" },
    };

    @Override public String id() { return Events.ID; }

    @Override public boolean wants(String name, byte[] bytes) { return name.equals(BUS); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        for (String[] p : PINS) {
            byte[] b = p[0].equals(name) ? in : Hooks.original(loader, p[0]);
            String is = b == null ? "not at hand" : ShapeHash.ofMethod(b, p[1], p[2]);
            if (!p[3].equals(is)) return new ZipSwap.Result(null, p[0].substring(B.length()) + "." + p[1] + " is not the code this was written from (" + is + ")");
        }
        if (!TrackSweep.supported()) return new ZipSwap.Result(null, "needs Java 15's hidden classes");
        ClassNode c = Hooks.node(in);
        MethodNode post = Hooks.method(c, "post", POST), init = Hooks.method(c, "<clinit>", "()V");
        if (init == null) return new ZipSwap.Result(null, "no class initialiser");
        LabelNode stock = new LabelNode();
        InsnList l = new InsnList();
        l.add(new VarInsnNode(ALOAD, 1));
        l.add(new VarInsnNode(ALOAD, 2));
        l.add(new MethodInsnNode(INVOKESTATIC, EVENTS, "of", "(Ljava/lang/Object;[Ljava/lang/Object;)L" + RUN + ";", false));
        l.add(new InsnNode(DUP));
        l.add(new JumpInsnNode(IFNULL, stock));
        l.add(new VarInsnNode(ALOAD, 0));
        l.add(new VarInsnNode(ALOAD, 1));
        l.add(new VarInsnNode(ALOAD, 2));
        l.add(new MethodInsnNode(INVOKEVIRTUAL, RUN, "run", ARGS, false));
        l.add(new VarInsnNode(ALOAD, 1));
        l.add(new InsnNode(ARETURN));
        l.add(stock);
        l.add(new FrameNode(F_SAME1, 0, null, 1, new Object[] { RUN }));
        l.add(new InsnNode(POP));
        post.instructions.insert(l);
        InsnList d = new InsnList();
        d.add(new MethodInsnNode(INVOKESTATIC, "java/lang/invoke/MethodHandles", "lookup", "()Ljava/lang/invoke/MethodHandles$Lookup;", false));
        d.add(new MethodInsnNode(INVOKESTATIC, EVENTS, "start", "(Ljava/lang/invoke/MethodHandles$Lookup;)V", false));
        init.instructions.insert(d);
        ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
        c.accept(w);
        Events.maker = new Events.Maker() { @Override public Events.Run make(MethodHandles.Lookup bus, Object[] handlers) throws Throwable { return EventPatch.make(bus, handlers); } };
        return new ZipSwap.Result(w.toByteArray(), "an event posted often calls its handlers directly");
    }

    private static Object read(MethodHandles.Lookup bus, Object o, String field) throws Throwable {
        // in the bus's own module, so its lookup may look into every class of it; Java 9 has the call, this is compiled for 8
        Class<?> c = o.getClass();
        java.lang.reflect.Field f = null;
        for (Class<?> k = c; f == null; k = k.getSuperclass()) try { f = k.getDeclaredField(field); } catch (NoSuchFieldException higher) { if (k.getSuperclass() == null) throw higher; }
        MethodHandles.Lookup in = (MethodHandles.Lookup) MethodHandles.class.getMethod("privateLookupIn", Class.class, MethodHandles.Lookup.class).invoke(null, f.getDeclaringClass(), bus);
        return in.findGetter(f.getDeclaringClass(), field, f.getType()).invoke(o);
    }

    private static final int GROUP = 8;

    /** One class for these handlers: each is a constant, so the compiler sees which code it is and can put it in place. */
    static Events.Run make(MethodHandles.Lookup bus, Object[] handlers) throws Throwable {
        String self = BUS + "$McHyperRun";
        ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
        w.visit(V11, ACC_FINAL | ACC_SUPER | ACC_SYNTHETIC, self, null, RUN, null);
        MethodVisitor k = w.visitMethod(ACC_PUBLIC, "<init>", "()V", null, null);
        k.visitCode();
        k.visitVarInsn(ALOAD, 0);
        k.visitMethodInsn(INVOKESPECIAL, RUN, "<init>", "()V", false);
        k.visitInsn(RETURN);
        k.visitMaxs(0, 0);
        k.visitEnd();
        MethodVisitor run = w.visitMethod(ACC_PUBLIC, "run", ARGS, null, null);
        run.visitCode();
        List<Object> held = new ArrayList<Object>();
        List<String> types = new ArrayList<String>();
        for (int from = 0; from < handlers.length; from += GROUP) {
            for (int a = 1; a < 4; a++) run.visitVarInsn(ALOAD, a);
            run.visitMethodInsn(INVOKESTATIC, self, "g" + from, ARGS, false);
            MethodVisitor m = w.visitMethod(ACC_PRIVATE | ACC_STATIC, "g" + from, ARGS, null, null);
            m.visitCode();
            Label start = new Label(), end = new Label(), failed = new Label();
            m.visitInsn(ICONST_0);
            m.visitVarInsn(ISTORE, 3);
            m.visitVarInsn(ALOAD, 1);
            m.visitTypeInsn(CHECKCAST, EVENT);
            m.visitVarInsn(ASTORE, 4);
            m.visitTryCatchBlock(start, end, failed, null);
            m.visitLabel(start);
            Object[] locals = { "java/lang/Object", "java/lang/Object", "[Ljava/lang/Object;", INTEGER, EVENT };
            for (int i = from; i < Math.min(handlers.length, from + GROUP); i++) {
                m.visitIntInsn(SIPUSH, i);
                m.visitVarInsn(ISTORE, 3);
                Object h = handlers[i];
                String is = h.getClass().getName();
                Label next = new Label();
                boolean skips = false;
                if (is.equals("net.neoforged.bus.SubscribeEventListener")) {
                    Object to = read(bus, h, "handler"), info = read(bus, h, "subInfo");
                    if (to == null) continue; // the wrapper does nothing either
                    Method all = info.getClass().getInterfaces()[0].getMethod("receiveCanceled"); // the annotation's own type
                    if (!(Boolean) all.invoke(info)) {
                        m.visitVarInsn(ALOAD, 4);
                        m.visitTypeInsn(CHECKCAST, CANCEL);
                        m.visitMethodInsn(INVOKEINTERFACE, CANCEL, "isCanceled", "()Z", true);
                        m.visitJumpInsn(IFNE, next);
                        skips = true;
                    }
                    h = to;
                } else if (is.equals("net.neoforged.bus.ConsumerEventHandler$WithPredicate")) {
                    constant(m, self, held, types, read(bus, h, "predicate"), "java/util/function/Predicate");
                    m.visitVarInsn(ALOAD, 4);
                    m.visitMethodInsn(INVOKEINTERFACE, "java/util/function/Predicate", "test", "(Ljava/lang/Object;)Z", true);
                    m.visitJumpInsn(IFEQ, next);
                    skips = true;
                }
                if (is.startsWith("net.neoforged.bus.ConsumerEventHandler")) {
                    constant(m, self, held, types, read(bus, h, "consumer"), "java/util/function/Consumer");
                    m.visitVarInsn(ALOAD, 4);
                    m.visitMethodInsn(INVOKEINTERFACE, "java/util/function/Consumer", "accept", "(Ljava/lang/Object;)V", true);
                } else {
                    constant(m, self, held, types, h, LISTENER);
                    m.visitVarInsn(ALOAD, 4);
                    m.visitMethodInsn(INVOKEVIRTUAL, LISTENER, "invoke", "(L" + EVENT + ";)V", false);
                }
                if (skips) {
                    m.visitLabel(next);
                    m.visitFrame(F_NEW, 5, locals, 0, new Object[0]);
                }
            }
            m.visitInsn(NOP); // the range is never empty
            m.visitLabel(end);
            m.visitInsn(RETURN);
            m.visitLabel(failed);
            m.visitFrame(F_NEW, 5, locals, 1, new Object[] { "java/lang/Throwable" });
            m.visitVarInsn(ASTORE, 5);
            m.visitVarInsn(ALOAD, 0);
            m.visitTypeInsn(CHECKCAST, BUS);
            m.visitFieldInsn(GETFIELD, BUS, "exceptionHandler", "L" + FAILED + ";");
            m.visitVarInsn(ALOAD, 0);
            m.visitTypeInsn(CHECKCAST, B + "api/IEventBus");
            m.visitVarInsn(ALOAD, 4);
            m.visitVarInsn(ALOAD, 2);
            m.visitTypeInsn(CHECKCAST, "[L" + LISTENER + ";");
            m.visitVarInsn(ILOAD, 3);
            m.visitVarInsn(ALOAD, 5);
            m.visitMethodInsn(INVOKEINTERFACE, FAILED, "handleException", "(L" + B + "api/IEventBus;L" + EVENT + ";[L" + LISTENER + ";ILjava/lang/Throwable;)V", true);
            m.visitVarInsn(ALOAD, 5);
            m.visitInsn(ATHROW);
            m.visitMaxs(0, 0);
            m.visitEnd();
        }
        run.visitInsn(RETURN);
        run.visitMaxs(0, 0);
        run.visitEnd();
        MethodVisitor s = w.visitMethod(ACC_STATIC, "<clinit>", "()V", null, null);
        s.visitCode();
        s.visitMethodInsn(INVOKESTATIC, EVENTS, "constants", "()[Ljava/lang/Object;", false);
        s.visitVarInsn(ASTORE, 0);
        for (int i = 0; i < held.size(); i++) {
            w.visitField(ACC_PRIVATE | ACC_STATIC | ACC_FINAL, "c" + i, "L" + types.get(i) + ";", null, null).visitEnd();
            s.visitVarInsn(ALOAD, 0);
            s.visitIntInsn(SIPUSH, i);
            s.visitInsn(AALOAD);
            s.visitTypeInsn(CHECKCAST, types.get(i));
            s.visitFieldInsn(PUTSTATIC, self, "c" + i, "L" + types.get(i) + ";");
        }
        s.visitInsn(RETURN);
        s.visitMaxs(0, 0);
        s.visitEnd();
        w.visitEnd();
        Events.constants(held.toArray());
        try { return (Events.Run) TrackSweep.defineHidden(bus, w.toByteArray()); } finally { Events.constants(null); }
    }

    private static void constant(MethodVisitor m, String self, List<Object> held, List<String> types, Object o, String type) {
        m.visitFieldInsn(GETSTATIC, self, "c" + held.size(), "L" + type + ";");
        held.add(o);
        types.add(type);
    }
}
