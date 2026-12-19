import java.io.*;
import java.lang.classfile.*;
import java.lang.classfile.instruction.*;
import java.lang.constant.*;
import java.nio.file.*;
import java.util.*;
import java.util.zip.ZipFile;
import static java.lang.constant.ConstantDescs.*;

// Reuse the indexed callers. Only copy closed, receiver-independent predicates.
// Neither the original class initializer nor unrelated methods enter the oracle.
public final class StackPredicates {
    static final ClassDesc TARGET = ClassDesc.of("StackFixture$Predicates");
    static final ClassDesc FIXTURE = ClassDesc.of("StackFixture");
    static final ClassDesc STACK = ClassDesc.of("net.minecraft.world.item.ItemStack");
    static final ClassDesc ITEM = ClassDesc.of("net.minecraft.world.item.Item");
    static final ClassDesc ITEMS = ClassDesc.of("net.minecraft.world.item.Items");
    static final MethodTypeDesc PREDICATE = MethodTypeDesc.of(CD_boolean, STACK);
    static final int STATIC = ClassFile.ACC_STATIC | ClassFile.ACC_PUBLIC;
    record Body(String id, String field, boolean instance, List<Instruction> ops) {}

    static Body isolate(String id, MethodModel m) {
        if (!m.methodTypeSymbol().equals(PREDICATE) || m.code().isEmpty()
                || (m.flags().flagsMask() & ClassFile.ACC_SYNCHRONIZED) != 0) return null;
        var code = m.code().get();
        if (!code.exceptionHandlers().isEmpty()) return null;
        boolean instance = (m.flags().flagsMask() & ClassFile.ACC_STATIC) == 0;
        var ops = code.elementStream().filter(Instruction.class::isInstance).map(Instruction.class::cast).toList();
        if (ops.size() != 4 || !(ops.get(0) instanceof LoadInstruction load)
                || load.typeKind() != TypeKind.REFERENCE || load.slot() != (instance ? 1 : 0)
                || !(ops.get(1) instanceof FieldInstruction field) || field.opcode() != Opcode.GETSTATIC
                || !field.owner().asSymbol().equals(ITEMS) || !field.typeSymbol().equals(ITEM)
                || field.name().equalsString("AIR")
                || !(ops.get(2) instanceof InvokeInstruction call) || call.opcode() != Opcode.INVOKEVIRTUAL
                || !call.owner().asSymbol().equals(STACK) || !call.name().equalsString("is")
                || !call.typeSymbol().equals(MethodTypeDesc.of(CD_boolean, ITEM))
                || ops.get(3).opcode() != Opcode.IRETURN) return null;
        return new Body(id, field.name().stringValue(), instance, ops);
    }

    static void emit(ClassBuilder cb, Body body) {
        // Preserve slot 1 for instance arguments. Slot 0 is proven unused.
        var type = body.instance ? PREDICATE.insertParameterTypes(0, CD_Object) : PREDICATE;
        cb.withMethodBody(body.id, type, STATIC, code -> body.ops.forEach(code::with));
        for (String kind : List.of("match", "other")) {
            String other = body.field.equals("PAPER") ? "DIAMOND" : "PAPER";
            cb.withMethodBody(body.id + kind, MethodTypeDesc.of(CD_int, CD_int), STATIC, code -> {
                if (body.instance) code.aconst_null();
                code.getstatic(ITEMS, kind.equals("match") ? body.field : other, ITEM)
                    .iload(0).invokestatic(FIXTURE, "consume", MethodTypeDesc.of(STACK, ITEM, CD_int))
                    .invokestatic(TARGET, body.id, type).ireturn();
            });
        }
    }

    public static void main(String[] args) throws Exception {
        var cf = ClassFile.of();
        var names = new ModNames(Exposure.Intermediary.of("1.21.1"));
        var bodies = new ArrayList<Body>();
        var origins = new ArrayList<String>();
        Path dir = Path.of(args[0]);
        String key = Files.readAllLines(dir.resolve("summary.txt")).getFirst();
        if (!key.matches("[0-9a-f]{64}")) throw new IOException("Invalid index key");
        var index = dir.resolveSibling("cache").resolve(key);
        int callers = 0;
        for (String row : Files.readAllLines(dir.resolve("inputs.tsv"))) {
            String[] input = row.split("\t");
            Path file = Path.of(input[2]);
            if (!ApiDemand.digest(file).equals(input[1])) throw new IOException("Changed input " + file);
            var candidates = new TreeSet<String>();
            var methods = new HashSet<String>();
            new ApiDemand().read(index.resolve(input[1]), Integer.parseInt(input[0]), Writer.nullWriter(),
                (owner, method, op, target) -> {
                    if (op.equals("INVOKEVIRTUAL") && (target.equals("net/minecraft/class_1799.method_31574:(Lnet/minecraft/class_1792;)Z")
                            || target.equals("net/minecraft/world/item/ItemStack.is:(Lnet/minecraft/world/item/Item;)Z"))) {
                        candidates.add(owner);
                        methods.add(owner + "." + method);
                    }
                });
            callers += methods.size();
            try (var zip = new ZipFile(file.toFile())) {
                for (String owner : candidates) {
                    byte[] raw;
                    try (var stream = zip.getInputStream(zip.getEntry(owner + ".class"))) {
                        raw = stream.readAllBytes();
                    }
                    var mapped = cf.parse(names.cls(raw, Map.of(), new ModNames.Counts(), new String[1]));
                    for (var m : mapped.methods()) {
                        var body = isolate("predicate" + bodies.size(), m);
                        if (body == null) continue;
                        bodies.add(body);
                        origins.add(body.id + "\t" + input[1] + "\t" + owner + "." + m.methodName().stringValue()
                            + ":" + m.methodType().stringValue() + "\t" + body.field + "\tinstance=" + body.instance);
                    }
                }
            }
        }
        if (bodies.isEmpty()) throw new IOException("No closed item predicates in " + callers + " callers");
        var bytes = cf.build(TARGET, cb -> {
            var snapshot = MethodTypeDesc.of(CD_int);
            cb.withMethodBody("snapshot", snapshot, STATIC, code -> code.invokestatic(FIXTURE, "snapshot", snapshot).ireturn());
            bodies.forEach(body -> emit(cb, body));
        });
        Files.write(Path.of("classes", TARGET.displayName() + ".class"), bytes);
        Files.write(Path.of("predicates.tsv"), origins);
        System.out.println("Isolated " + bodies.size() + " of " + callers + " item predicates");
    }
}
