import com.google.gson.JsonParser;
import com.mojang.serialization.JsonOps;
import com.mojang.serialization.JavaOps;
import java.util.List;
import net.minecraft.Util;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.ComponentSerialization;
import net.minecraft.world.phys.Vec3;

public final class CodecCalls {
    public static int text() {
        return ComponentSerialization.CODEC != null ? 1 : 0;
    }

    public static int textRoundTrip() throws Exception {
        var base = Component.literal("hello").withStyle(s -> s.withBold(true).withColor(0xFF5555));
        base.append(Component.literal(" world").withStyle(s -> s.withItalic(true).withUnderlined(true)));
        var child = Component.literal("child").withStyle(s -> s.withObfuscated(false).withBold(false));
        child.append(Component.literal("deep"));
        base.append(child);

        if (base.getSiblings().size() != 2 || child.getSiblings().size() != 1)
            throw new AssertionError("lost children before encoding");
        var codec = ComponentSerialization.CODEC;
        var ops = JsonOps.INSTANCE;
        var encoded = codec.encodeStart(ops, base);
        var json = encoded.getOrThrow(msg -> new RuntimeException("encode: " + msg));
        var fields = json.getAsJsonObject();
        if (!fields.has("extra") || !fields.has("color") || !fields.has("bold") ||
                fields.getAsJsonArray("extra").size() != 2) return -6;
        var decoded = codec.parse(ops, json).getOrThrow(msg -> new RuntimeException("decode: " + msg));

        if (decoded.getSiblings().size()!=2) return -7;
        if (!decoded.getStyle().isBold()) return -8;
        var json2 = codec.encodeStart(ops, decoded).getOrThrow(msg -> new RuntimeException("re-encode: " + msg));
        if (!json.equals(json2)) throw new IllegalStateException(json.toString() + " vs " + json2.toString());
        if (!"hello worldchilddeep".equals(decoded.getString())) return -2;
        if (decoded.getSiblings().isEmpty()) return -3;

        var badColor = codec.parse(ops, JsonParser.parseString("{\"text\":\"ok\",\"color\":\"not-a-color\"}"));
        if (!badColor.isError()) return -4;

        var badNested = codec.parse(ops, JsonParser.parseString("{\"text\":\"ok\",\"extra\":[{\"text\":\"x\",\"color\":\"nope\"}]}"));
        if (!badNested.isError()) return -5;
        return 1;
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
        // Bootstrap installs a logging PrintStream. Keep the comparison
        // output on the original stream so each method has an exact row.
        var results = System.out;
        if (List.of(methods).contains("textRoundTrip")) {
            var resources = java.nio.file.Path.of(System.getenv("MCHYPER_STOCK_RESOURCES"));
            var digest = java.security.MessageDigest.getInstance("SHA-1")
                    .digest(java.nio.file.Files.readAllBytes(resources));
            if (!"30c73b1c5da787909b2f73340419fdf13b9def88".equals(java.util.HexFormat.of().formatHex(digest)))
                throw new AssertionError("wrong stock resources");
            net.minecraft.SharedConstants.tryDetectVersion();
            net.minecraft.server.Bootstrap.bootStrap();
        }
        for (String name : methods) {
            results.println(name + "=" + CodecCalls.class.getMethod(name).invoke(null));
        }
    }
}
