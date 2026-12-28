// Family "block-tick.scheduled-queue": a chunk's scheduled ticks (leaves, water, redstone, machines) wait in a heap and a set made for them (src/game/.../HyperQueue,
// HyperTickSet) in place of Java's PriorityQueue and a hash set of objects. Only what the constructors make is changed; every method of the game's stays.
// No Blood: a tick is a Java object that goes in and comes out one at a time, so a call into Blood for each would cost more than the work.
package mchyper.patch;

import java.util.*;
import mchyper.bridge.Queues;
import mchyper.map.ShapeHash;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class QueuePatch extends FamilyPatch implements Opcodes {
    private static final String T = "net/minecraft/world/ticks/", CHUNK = T + "LevelChunkTicks", TICK = T + "ScheduledTick", SAME = TICK + "$1", HEAP = "java/util/PriorityQueue", SET = "it/unimi/dsi/fastutil/objects/ObjectOpenCustomHashSet";
    private static final Map<String, String[]> SHAPES = new HashMap<String, String[]>();
    static {
        SHAPES.put(CHUNK, new String[] { "<init> ()V 26a0436ef589ae1f", "<init> (Ljava/util/List;)V 50543e40910e15f8", "poll ()L" + TICK + "; bc43a09eaabb610b", "schedule (L" + TICK + ";)V 6d96227f6ebfaec9", "scheduleUnchecked (L" + TICK + ";)V 610942aca0968c79",
            "removeIf (Ljava/util/function/Predicate;)V 5a71f697aac25b6e", "save (JLjava/util/function/Function;)Lnet/minecraft/nbt/ListTag; a2b9f25557aa9189" });
        SHAPES.put(TICK, new String[] { "lambda$static$0 (L" + TICK + ";L" + TICK + ";)I 876031908744fe5d", "<clinit> ()V c6b95ad71d56c4e3", "<init> (Ljava/lang/Object;Lnet/minecraft/core/BlockPos;JLnet/minecraft/world/ticks/TickPriority;J)V 2fbc2e32c6c1d175" });
        SHAPES.put(SAME, new String[] { "hashCode (L" + TICK + ";)I d8032443c2a2a5be", "equals (L" + TICK + ";L" + TICK + ";)Z 325297093ec51c06" });
        Queues.PART.needed = 3;
    }

    @Override public String id() { return Queues.PART.id(); }

    @Override public boolean wants(String name, byte[] bytes) { return SHAPES.containsKey(name); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        try {
            for (String one : SHAPES.get(name)) {
                String[] p = one.split(" ");
                if (!p[2].equals(ShapeHash.ofMethod(in, p[0], p[1]))) throw new Exception(p[0] + " is not the code it was written for");
            }
            if (name.equals(TICK) || name.equals(SAME)) { Queues.PART.proved(name); return new ZipSwap.Result(in, "shape proved unchanged"); }
            ClassNode c = Hooks.node(in);
            int made = 0;
            for (MethodNode m : c.methods) if (m.name.equals("<init>")) for (AbstractInsnNode i : m.instructions.toArray()) {
                boolean heap = is(i, HEAP);
                if (!heap && !is(i, SET)) continue;
                AbstractInsnNode dup = i.getNext(), order = dup.getNext(), init = order.getNext();
                String of = order instanceof FieldInsnNode ? ((FieldInsnNode) order).name : "";
                if (dup.getOpcode() != DUP || !of.equals(heap ? "DRAIN_ORDER" : "UNIQUE_TICK_HASH") || init.getOpcode() != INVOKESPECIAL) throw new Exception("its ticks wait in another order");
                m.instructions.remove(i);
                m.instructions.remove(dup);
                m.instructions.set(init, heap ? new MethodInsnNode(INVOKESTATIC, T + "HyperQueue", "make", "(Ljava/util/Comparator;)Ljava/util/Queue;", false)
                    : new MethodInsnNode(INVOKESTATIC, T + "HyperTickSet", "make", "(Lit/unimi/dsi/fastutil/Hash$Strategy;)Ljava/util/Set;", false));
                made++;
            }
            if (made != 4) throw new Exception("its ticks wait in " + made + " places");
            AroundPatch.define(c, "HyperTickSet HyperQueue", null);
            Queues.PART.proved(name);
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            return new ZipSwap.Result(w.toByteArray(), "scheduled ticks wait in a heap and a set made for them; shadow-verified at run time");
        } catch (Exception e) {
            String why = name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage();
            Queues.PART.refuse(why);
            return new ZipSwap.Result(null, why);
        }
    }

    private static boolean is(AbstractInsnNode i, String type) { return i.getOpcode() == NEW && ((TypeInsnNode) i).desc.equals(type); }
}
