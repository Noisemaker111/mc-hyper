// Family "chunk-tick.ticket-expiry": only tickets that can run out are looked at each tick (src/game/.../HyperTickets). No Blood: it is a short list of Java objects and the game's own calls.
package mchyper.patch;

import java.util.*;
import mchyper.bridge.Tickets;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class TicketPatch extends FamilyPatch implements Opcodes {
    private static final String S = "net/minecraft/server/level/", MANAGER = S + "DistanceManager", TICKET = S + "Ticket", OURS = S + "HyperTickets", SET = "Lnet/minecraft/util/SortedArraySet;", ADD = "(JL" + TICKET + ";)V";
    /** Class to "name descriptor hash" of the methods that must be the game's own; a second hash is NeoForge's build. */
    private static final Map<String, String[]> SHAPES = new HashMap<String, String[]>();
    static {
        SHAPES.put(MANAGER, new String[] { "purgeStaleTickets ()V f749539d93ac60e6", "addTicket " + ADD + " 471280abfeb2ce43,39a7093b771ebad9", "getTickets (J)" + SET + " 1f890fb09a0d2b54", "getTicketLevelAt (" + SET + ")I 735b551da6778965" });
        SHAPES.put(TICKET, new String[] { "timedOut (J)Z 94ccdcae0d9466c3", "setCreatedTick (J)V 5aae2f90951d010b" });
        Tickets.PART.needed = SHAPES.size() + 1;
    }

    @Override public String id() { return Tickets.PART.id(); }

    @Override public boolean wants(String name, byte[] bytes) { return SHAPES.containsKey(name); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        try {
            for (String one : SHAPES.get(name)) {
                String[] p = one.split(" ");
                String why = Hooks.pinned(loader, in, name, p[0], p[1], Arrays.asList(p[2].split(",")));
                if (!why.isEmpty()) throw new Exception(why);
            }
            if (name.equals(TICKET)) { Tickets.PART.proved(name); return new ZipSwap.Result(in, "shape proved unchanged"); }
            ClassNode c = Hooks.node(in);
            int n = 0;
            for (FieldNode f : c.fields) if (Arrays.asList("tickets", "tickingTicketsTracker", "ticketTracker", "ticketTickCounter").contains(f.name)) { f.access = f.access & ~(ACC_PRIVATE | ACC_PROTECTED) | ACC_PUBLIC; n++; }
            if (n != 4) throw new Exception("it keeps its tickets another way");
            c.fields.add(new FieldNode(ACC_PUBLIC | ACC_SYNTHETIC | ACC_TRANSIENT, "mchyper$dated", "Ljava/lang/Object;", null, null));
            Hooks.door(c, Hooks.method(c, "getTicketLevelAt", "(" + SET + ")I"));
            InsnList l = new InsnList();
            LabelNode go = new LabelNode();
            l.add(new VarInsnNode(ALOAD, 0));
            l.add(new MethodInsnNode(INVOKESTATIC, OURS, "purge", "(L" + MANAGER + ";)Z", false));
            l.add(new JumpInsnNode(IFEQ, go));
            l.add(new InsnNode(RETURN));
            AroundPatch.first(Hooks.method(c, "purgeStaleTickets", "()V"), l, go);
            AroundPatch.define(c, "HyperTickets", null);
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            Tickets.PART.proved(name);
            return new ZipSwap.Result(w.toByteArray(), "only tickets that can run out are looked at; shadow-verified at run time");
        } catch (Exception e) {
            String why = name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage();
            Tickets.PART.refuse(why);
            return new ZipSwap.Result(null, why);
        }
    }

    /** The other half, once every family has compared the method that gives a chunk a ticket: each one with an end is noted. */
    static final class Told extends FamilyPatch {
        @Override public String id() { return Tickets.PART.id() + "-noted"; }

        @Override public boolean wants(String name, byte[] bytes) { return name.equals(MANAGER); }

        @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
            ClassNode c = Hooks.node(in);
            boolean first = false;
            for (FieldNode f : c.fields) first |= f.name.equals("mchyper$dated");
            if (!first) return new ZipSwap.Result(null, "nobody asks for it");
            InsnList l = new InsnList();
            l.add(new VarInsnNode(ALOAD, 0));
            l.add(new VarInsnNode(LLOAD, 1));
            l.add(new VarInsnNode(ALOAD, 3));
            l.add(new MethodInsnNode(INVOKESTATIC, OURS, "dated", "(L" + MANAGER + ";" + ADD.substring(1), false));
            Hooks.method(c, "addTicket", ADD).instructions.insert(l);
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            Tickets.PART.proved("noted");
            return new ZipSwap.Result(w.toByteArray(), "a ticket that can run out is noted");
        }
    }
}
