import java.lang.classfile.*;
import java.lang.classfile.instruction.*;
import java.lang.constant.*;
import java.nio.file.*;
import java.util.*;
import java.util.jar.*;

// Move only self-contained arithmetic bodies to a neutral class. No game
// class initialization, dependencies, remapped calls or hand-coded answers.
public final class IsolateCalls {
    static boolean eligible(CodeModel code) {
        if (!code.exceptionHandlers().isEmpty()) return false;
        for (var e : code) {
            if (!(e instanceof Instruction i)) continue;
            if (i instanceof ConstantInstruction c && c.constantValue() instanceof Integer) continue;
            if (!i.opcode().name().matches("I(LOAD|STORE)(_\\d)?|I(ADD|SUB|MUL|NEG|SHL|SHR|USHR|AND|OR|XOR|INC|2B|2C|2S|RETURN)|IF(_ICMP)?(EQ|NE|LT|GT|LE|GE)|GOTO|DUP|POP")) return false;
        }
        return true;
    }
    public static void main(String[] args) throws Exception {
        var cf = ClassFile.of();
        var bodies = new LinkedHashMap<String,CodeModel>();
        var origins = new ArrayList<String>();
        int inspected = 0;
        try (var jar = new JarFile(args[0])) {
            for (var e : (Iterable<JarEntry>)jar.stream()::iterator) {
                if (!e.getName().endsWith(".class")) continue;
                ClassModel c;
                try (var in = jar.getInputStream(e)) { c = cf.parse(in.readAllBytes()); }
                for (var m : c.methods()) {
                    if ((m.flags().flagsMask() & ClassFile.ACC_STATIC) == 0 || !m.methodType().equalsString("(I)I")) continue;
                    inspected++;
                    if (m.code().isEmpty() || !eligible(m.code().get())) continue;
                    String id = "probe" + bodies.size();
                    bodies.put(id, m.code().get());
                    origins.add(id + "\t" + c.thisClass().asInternalName() + "." + m.methodName().stringValue() + ":(I)I");
                }
            }
        }
        if (bodies.isEmpty()) throw new AssertionError("No eligible methods");
        Path dir = Path.of(args[1]);
        byte[] result = cf.build(ClassDesc.of("Isolated"), cb -> bodies.forEach((id, body) ->
            cb.withMethod(id, MethodTypeDesc.ofDescriptor("(I)I"), ClassFile.ACC_PUBLIC | ClassFile.ACC_STATIC,
                mb -> mb.with(body))));
        Files.write(dir.resolve("Isolated.class"), result);
        Files.write(dir.resolve("origins.tsv"), origins);
        System.out.println("Isolated " + bodies.size() + " of " + inspected + " static (I)I methods");
    }
}
