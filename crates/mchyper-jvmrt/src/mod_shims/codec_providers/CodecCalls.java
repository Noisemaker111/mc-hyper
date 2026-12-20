import com.mojang.serialization.JavaOps;
import java.util.List;
import net.minecraft.Util;
import net.minecraft.network.chat.ComponentSerialization;
import net.minecraft.world.phys.Vec3;

public final class CodecCalls {
    public static int text() {
        return ComponentSerialization.CODEC != null ? 1 : 0;
    }

    private static int check(Vec3 v) {
        return v.x() == -2.5 && v.y() == 9.0 && v.z() == 0.125 ? 1 : 0;
    }

    public static int roundTrip() {
        var codec = Vec3.CODEC;
        var ops = JavaOps.INSTANCE;
        var output = (List<?>) codec.encodeStart(ops, new Vec3(-2.5, 9.0, 0.125)).getOrThrow();
        if (output.size() != 3 || (double) output.get(0) != -2.5
                || (double) output.get(1) != 9.0 || (double) output.get(2) != 0.125) return 0;
        return check(codec.parse(ops, output).getOrThrow());
    }

    public static int decode() {
        return check(Vec3.CODEC.parse(JavaOps.INSTANCE, List.of(-2.5, 9.0, 0.125)).getOrThrow());
    }

    public static int shortList() {
        var result = Vec3.CODEC.parse(JavaOps.INSTANCE, List.of(-2.5, 9.0));
        return result.resultOrPartial().isEmpty()
                && "Input is not a list of 3 elements".equals(result.error().orElseThrow().message()) ? 1 : 0;
    }

    public static int longList() {
        var result = Vec3.CODEC.parse(JavaOps.INSTANCE, List.of(-2.5, 9.0, 0.125, 7.75));
        return "Input is not a list of 3 elements".equals(result.error().orElseThrow().message())
                ? check(result.resultOrPartial().orElseThrow()) : 0;
    }

    public static int badType() {
        var result = Vec3.CODEC.parse(JavaOps.INSTANCE, List.of(1.0, "oops", 3.0));
        return result.isError() && result.result().isEmpty()
                && result.error().orElseThrow().message().contains("oops") ? 1 : 0;
    }

    public static int strings() {
        var input = List.of("sky", "stone");
        if (Util.fixedSize(input, 2).getOrThrow() != input) return 0;
        var result = Util.fixedSize(input, 1);
        var prefix = result.resultOrPartial().orElseThrow();
        return "Input is not a list of 1 elements".equals(result.error().orElseThrow().message())
                && prefix.size() == 1 && "sky".equals(prefix.get(0)) ? 1 : 0;
    }

    private static final class ThrowingList extends java.util.AbstractList<String> {
        int calls;
        public int size() {
            if (++calls == 2) throw new IllegalStateException();
            return 1;
        }
        public String get(int index) { throw new AssertionError(); }
    }

    public static int callbacks() {
        var input = new ThrowingList();
        try {
            Util.fixedSize(input, 2);
            return 0;
        } catch (IllegalStateException expected) {
            return input.calls == 2 ? 1 : 0;
        }
    }

    public static void main(String[] methods) throws Exception {
        for (String name : methods) {
            System.out.println(name + "=" + CodecCalls.class.getMethod(name).invoke(null));
        }
    }
}
