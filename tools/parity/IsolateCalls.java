import java.lang.classfile.*;
import java.lang.classfile.instruction.*;
import java.lang.constant.*;
import java.nio.file.*;
import java.util.*;
import java.util.jar.*;
import java.util.regex.Pattern;
import static java.lang.constant.ConstantDescs.*;

// Only self-contained integer code. Rebase receiver field owners while
// retaining field aliasing. No initialization of game classes or dependencies.
public final class IsolateCalls {
    static final ClassDesc TARGET = ClassDesc.of("Isolated");
    static final Pattern SIMPLE = Pattern.compile(
        "I(LOAD|STORE)(_\\d)?|I(ADD|SUB|MUL|DIV|REM|NEG|SHL|SHR|USHR|AND|OR|XOR|INC|2B|2C|2S|RETURN)"
        + "|IF(_ICMP)?(EQ|NE|LT|GT|LE|GE)|GOTO|DUP|DUP_X1|POP|RETURN");
    record Body(String descriptor, boolean isStatic, CodeModel code, Map<String,String> fields) {}

    // Accept a single counted loop only if its local starts at a constant,
    // the exit compares it to a fixed limit, and every back edge advances it.
    static boolean bounded(List<Instruction> ops, Map<Label,Integer> labels) {
        int head = -1, back = -1;
        for (int i = 0; i < ops.size(); i++) {
            if (!(ops.get(i) instanceof BranchInstruction b) || labels.get(b.target()) > i) continue;
            if (back >= 0 || b.opcode() != Opcode.GOTO) return false;
            head = labels.get(b.target());
            back = i;
        }
        if (back < 0) return true;
        if (head < 2 || back < head + 4
                || !(ops.get(head - 2) instanceof ConstantInstruction init)
                || !(init.constantValue() instanceof Integer start)
                || !(ops.get(head - 1) instanceof StoreInstruction store)
                || !(ops.get(head) instanceof LoadInstruction load) || store.slot() != load.slot()
                || !(ops.get(head + 1) instanceof ConstantInstruction limit)
                || !(limit.constantValue() instanceof Integer end)
                || !(ops.get(head + 2) instanceof BranchInstruction exit) || labels.get(exit.target()) <= back
                || !(ops.get(back - 1) instanceof IncrementInstruction step) || step.slot() != load.slot())
            return false;
        if (!(exit.opcode() == Opcode.IF_ICMPGE && step.constant() == 1
                || exit.opcode() == Opcode.IF_ICMPLE && step.constant() == -1)) return false;
        // Keep the oracle within the loader's per-frame instruction budget.
        if (Math.abs((long)end - start) * (back - head + 1) + ops.size() >= 2_000_000) return false;
        for (int i = 0; i < back; i++) {
            Instruction op = ops.get(i);
            if (op instanceof BranchInstruction b) {
                int target = labels.get(b.target());
                if (target == back || i < head && target >= head - 1 && target < back) return false;
            }
            if (i >= head && op instanceof StoreInstruction s && s.slot() == load.slot()) return false;
            if (i >= head && i < back - 1 && op instanceof IncrementInstruction n && n.slot() == load.slot()) return false;
        }
        return true;
    }

    static Body isolate(String owner, MethodModel m, boolean isStatic) {
        if (m.code().isEmpty() || (m.flags().flagsMask() & ClassFile.ACC_SYNCHRONIZED) != 0) return null;
        var code = m.code().get();
        if (!code.exceptionHandlers().isEmpty()) return null;
        var fields = new LinkedHashMap<String,String>();
        var labels = new HashMap<Label,Integer>();
        var ops = new ArrayList<Instruction>();
        boolean writes = false;
        for (var e : code) {
            if (e instanceof LabelTarget l) labels.put(l.label(), ops.size());
            if (!(e instanceof Instruction i)) continue;
            ops.add(i);
            if (i instanceof ConstantInstruction c && c.constantValue() instanceof Integer) continue;
            if (!isStatic) {
                if (i.opcode() == Opcode.ALOAD_0) continue;
                if (i instanceof FieldInstruction f && f.owner().asInternalName().equals(owner)
                        && f.type().equalsString("I") && (f.opcode() == Opcode.GETFIELD || f.opcode() == Opcode.PUTFIELD)) {
                    fields.computeIfAbsent(f.name().stringValue(), k -> "f" + fields.size());
                    writes |= f.opcode() == Opcode.PUTFIELD;
                    continue;
                }
            }
            if (!SIMPLE.matcher(i.opcode().name()).matches()) return null;
        }
        if ((!isStatic && !writes) || !bounded(ops, labels)) return null;
        return new Body(m.methodType().stringValue(), isStatic, code, fields);
    }

    public static void main(String[] args) throws Exception {
        var cf = ClassFile.of();
        var bodies = new LinkedHashMap<String,Body>();
        var origins = new ArrayList<String>();
        int inspected = 0;
        try (var jar = new JarFile(args[0])) {
            for (var e : (Iterable<JarEntry>)jar.stream()::iterator) {
                if (!e.getName().endsWith(".class")) continue;
                ClassModel c;
                try (var in = jar.getInputStream(e)) { c = cf.parse(in.readAllBytes()); }
                String owner = c.thisClass().asInternalName();
                for (var m : c.methods()) {
                    boolean isStatic = (m.flags().flagsMask() & ClassFile.ACC_STATIC) != 0;
                    String desc = m.methodType().stringValue();
                    if (m.methodName().stringValue().startsWith("<") ||
                            !(isStatic ? desc.matches("\\(I{1,3}\\)I") : desc.matches("\\(I{0,3}\\)[IV]"))) continue;
                    inspected++;
                    var body = isolate(owner, m, isStatic);
                    if (body == null) continue;
                    String id = "probe" + bodies.size();
                    bodies.put(id, body);
                    origins.add(id + "\t" + owner + "." + m.methodName().stringValue() + ":" + desc + "\t" + body.fields);
                }
            }
        }
        int slots = bodies.values().stream().mapToInt(b -> b.fields.size()).max().orElseThrow();
        Path dir = Path.of(args[1]);
        byte[] result = cf.build(TARGET, cb -> {
            cb.withMethodBody("<init>", MethodTypeDesc.of(CD_void), ClassFile.ACC_PUBLIC,
                code -> code.aload(0).invokespecial(CD_Object, "<init>", MethodTypeDesc.of(CD_void)).return_());
            for (int i = 0; i < slots; i++) cb.withField("f" + i, CD_int, ClassFile.ACC_PUBLIC);
            bodies.forEach((id, body) -> cb.withMethod(id, MethodTypeDesc.ofDescriptor(body.descriptor),
                ClassFile.ACC_PUBLIC | (body.isStatic ? ClassFile.ACC_STATIC : 0),
                mb -> mb.transformCode(body.code, (code, element) -> {
                    if (element instanceof FieldInstruction f)
                        code.fieldAccess(f.opcode(), TARGET, body.fields.get(f.name().stringValue()), CD_int);
                    else code.with(element);
                })));
        });
        Files.write(dir.resolve("Isolated.class"), result);
        Files.write(dir.resolve("origins.tsv"), origins);
        long writes = bodies.values().stream().filter(b -> !b.isStatic).count();
        System.out.println("Isolated " + bodies.size() + " of " + inspected + " integer signatures, including " + writes + " field writers");
    }
}
