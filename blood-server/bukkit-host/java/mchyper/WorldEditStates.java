package mchyper;

import com.google.common.collect.ForwardingTable;
import com.google.common.collect.HashBasedTable;
import com.google.common.collect.Table;
import java.lang.reflect.Method;
import java.util.List;
import java.util.Map;
import org.objectweb.asm.ClassReader;
import org.objectweb.asm.ClassVisitor;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.Label;
import org.objectweb.asm.MethodVisitor;
import org.objectweb.asm.Opcodes;

/**
 * Which state a WorldEdit block state becomes with one property changed. WorldEdit writes a table of that for each of
 * the game's 26,000 states as it starts, looking every neighbour up by a map of all its properties. A block's states are
 * in counting order, so the neighbour is found from the state's own number when it is asked for.
 */
public final class WorldEditStates extends ForwardingTable<Object, Object, Object> {
    /** A block's states in order, and its properties: the last one counts fastest. */
    private static final class Block {
        final Object map;
        final Object[] states, properties;
        final List<?>[] values;
        final int[] strides;
        int next;

        Block(Map<?, ?> map, Map<?, ?> first) throws ReflectiveOperationException {
            this.map = map;
            states = map.values().toArray();
            properties = first.keySet().toArray();
            values = new List<?>[properties.length];
            strides = new int[properties.length];
            Method all = properties.length == 0 ? null
                    : Class.forName("com.sk89q.worldedit.registry.state.Property", false, properties[0].getClass().getClassLoader()).getMethod("getValues");
            int stride = 1;
            for (int i = properties.length - 1; i >= 0; i--) {
                values[i] = (List<?>) all.invoke(properties[i]);
                strides[i] = stride;
                stride *= values[i].size();
            }
            if (stride != states.length) throw new IllegalStateException("states out of order");
        }
    }

    private static Block last;

    private final Block block;
    private final int number;

    private WorldEditStates(Block block, int number) {
        this.block = block;
        this.number = number;
    }

    /** {@code state}'s table, one of {@code map}'s states; null when they are not in counting order. */
    public static Table<?, ?, ?> of(Object state, Map<?, ?> map, Map<?, ?> values) throws ReflectiveOperationException {
        Block block = last;
        if (block == null || block.map != map) {
            try {
                block = last = new Block(map, values);
            } catch (IllegalStateException unordered) {
                return null;
            }
        }
        int number = block.next;
        if (number >= block.states.length || block.states[number] != state) return null;
        for (int i = 0; i < block.properties.length; i++) {
            List<?> all = block.values[i];
            if (values.get(block.properties[i]) != all.get(number / block.strides[i] % all.size())) return null;
        }
        if (++block.next == block.states.length) last = null;
        return new WorldEditStates(block, number);
    }

    @Override public Object get(Object property, Object value) {
        for (int i = 0; i < block.properties.length; i++) {
            if (!block.properties[i].equals(property)) continue;
            int to = block.values[i].indexOf(value), from = number / block.strides[i] % block.values[i].size();
            return to < 0 || to == from ? null : block.states[number + (to - from) * block.strides[i]];
        }
        return null;
    }

    /** The table written out, for whoever asks for more than one neighbour. */
    @Override protected Table<Object, Object, Object> delegate() {
        Table<Object, Object, Object> table = HashBasedTable.create();
        for (int i = 0; i < block.properties.length; i++) {
            for (Object value : block.values[i]) {
                Object other = get(block.properties[i], value);
                if (other != null) table.put(block.properties[i], value, other);
            }
        }
        return table;
    }

    private static final String STATE = "com/sk89q/worldedit/world/block/BlockState";

    /** {@code BlockState} with {@link #of} asked first in the method that writes its table. */
    static byte[] hook(byte[] state) {
        ClassReader in = new ClassReader(state);
        ClassWriter out = new ClassWriter(in, 0);
        in.accept(new ClassVisitor(Opcodes.ASM9, out) {
            @Override public MethodVisitor visitMethod(int access, String name, String descriptor, String signature, String[] thrown) {
                MethodVisitor method = super.visitMethod(access, name, descriptor, signature, thrown);
                if (!name.equals("populate") || !descriptor.equals("(Ljava/util/Map;)V")) return method;
                return new MethodVisitor(Opcodes.ASM9, method) {
                    @Override public void visitCode() {
                        super.visitCode();
                        Label written = new Label();
                        visitVarInsn(Opcodes.ALOAD, 0);
                        visitVarInsn(Opcodes.ALOAD, 1);
                        visitVarInsn(Opcodes.ALOAD, 0);
                        visitFieldInsn(Opcodes.GETFIELD, STATE, "values", "Ljava/util/Map;");
                        visitMethodInsn(Opcodes.INVOKESTATIC, "mchyper/WorldEditStates", "of",
                                "(Ljava/lang/Object;Ljava/util/Map;Ljava/util/Map;)Lcom/google/common/collect/Table;", false);
                        visitInsn(Opcodes.DUP);
                        visitJumpInsn(Opcodes.IFNULL, written);
                        visitVarInsn(Opcodes.ALOAD, 0);
                        visitInsn(Opcodes.SWAP);
                        visitFieldInsn(Opcodes.PUTFIELD, STATE, "states", "Lcom/google/common/collect/Table;");
                        visitInsn(Opcodes.RETURN);
                        visitLabel(written);
                        visitFrame(Opcodes.F_SAME1, 0, null, 1, new Object[] {"com/google/common/collect/Table"});
                        visitInsn(Opcodes.POP);
                    }
                };
            }
        }, 0);
        return out.toByteArray();
    }
}
