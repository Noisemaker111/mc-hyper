// Reads from a release's own server jar which numbers its entities' data has: every entity type, the fields of its
// class and of the classes above it in the order they are numbered, each with its serializer's number and what it is
// before anyone sets it. Nothing is run; it is all in the bytecode's static initializers and `defineSynchedData`.
//   java EntityData.java <server.jar> <Mojang's server mappings, or -> <out.txt>
// A line is `entity index=Class.FIELD:serializer=default ...`. Without mappings (before 1.14.4) a field is `Class.0`.
import java.io.*;
import java.lang.classfile.*;
import java.lang.classfile.constantpool.*;
import java.lang.classfile.instruction.*;
import java.lang.constant.*;
import java.nio.file.*;
import java.util.*;
import java.util.zip.*;

public class EntityData {
    record Field(String owner, String name, int serializer, String[] value) {}

    static final Map<String, ClassModel> classes = new HashMap<>();
    static final Map<String, String> named = new HashMap<>();
    static final Map<String, List<Field>> fields = new HashMap<>();

    static void read(byte[] jar) throws IOException {
        try (var in = new ZipInputStream(new ByteArrayInputStream(jar))) {
            for (ZipEntry e; (e = in.getNextEntry()) != null; ) {
                if (e.getName().startsWith("META-INF/versions/") && e.getName().endsWith(".jar")) read(in.readAllBytes());
                else if (e.getName().endsWith(".class") && (!e.getName().contains("/") || e.getName().startsWith("net/minecraft/"))) {
                    var c = ClassFile.of().parse(in.readAllBytes());
                    classes.put(c.thisClass().asInternalName(), c);
                }
            }
        }
    }

    /** `Class` or `Class.field` as Mojang calls it, without its package. */
    static String called(String owner, String field) {
        String c = named.getOrDefault(owner, owner);
        c = c.substring(Math.max(c.lastIndexOf('/'), c.lastIndexOf('.')) + 1);
        return field == null ? c : c + "." + named.getOrDefault(owner + "." + field, field);
    }

    static void mappings(Path file) throws IOException {
        String owner = "";
        var back = new HashMap<String, String>();
        for (String l : Files.readAllLines(file)) {
            if (l.startsWith("#")) continue;
            int at = l.indexOf(" -> ");
            if (!l.startsWith(" ")) {
                owner = l.substring(at + 4, l.length() - 1).replace('.', '/');
                named.put(owner, l.substring(0, at));
            } else if (!l.contains("(")) named.put(owner + "." + l.substring(at + 4), l.substring(l.lastIndexOf(' ', at - 1) + 1, at));
        }
    }

    static List<CodeElement> code(MethodModel m) { return m.code().map(c -> c.elementList().stream().filter(e -> e instanceof Instruction).toList()).orElse(List.of()); }

    static Optional<MethodModel> method(ClassModel c, String name) { return c.methods().stream().filter(m -> m.methodName().equalsString(name)).findFirst(); }

    static String above(ClassModel c) { return c.superclass().map(ClassEntry::asInternalName).orElse(""); }

    static boolean under(String c, String root) {
        for (; classes.containsKey(c); c = above(classes.get(c))) if (c.equals(root)) return true;
        return false;
    }

    /** What the instructions leave on the stack, in words. */
    static String value(List<CodeElement> code) {
        var out = new ArrayList<String>();
        for (var e : code) {
            if (e instanceof ConstantInstruction c) out.add("" + c.constantValue());
            else if (e instanceof FieldInstruction f) out.add((f.opcode() == Opcode.GETSTATIC ? "" : "this.") + called(f.owner().asInternalName(), f.name().stringValue()));
            else if (e instanceof InvokeInstruction i && !i.name().equalsString("valueOf") && !i.owner().asInternalName().startsWith("java/lang/")) out.add(called(i.owner().asInternalName(), null) + "." + i.name().stringValue() + "()");
            else if (e instanceof NewObjectInstruction n && !n.className().asInternalName().startsWith("java/lang/")) out.add("new " + called(n.className().asInternalName(), null));
        }
        return out.isEmpty() ? "?" : String.join("+", out).replace(' ', '_');
    }

    public static void main(String[] a) throws Exception {
        read(Files.readAllBytes(Path.of(a[0])));
        if (!a[1].equals("-")) mappings(Path.of(a[1]));

        // `defineId(Class, serializer)`, called from the static initializer of every class with data.
        var calls = new HashMap<String, Integer>();
        for (var c : classes.values()) for (var e : method(c, "<clinit>").map(EntityData::code).orElse(List.of()))
            if (e instanceof InvokeInstruction i && i.opcode() == Opcode.INVOKESTATIC && i.type().stringValue().matches("\\(Ljava/lang/Class;L([^;]+);\\)L([^;]+);"))
                calls.merge(i.owner().asInternalName() + " " + i.type().stringValue(), 1, Integer::sum);
        var numbers = new HashMap<String, Integer>();
        String accessor = null;
        if (!calls.isEmpty()) {
            String[] define = calls.entrySet().stream().max(Map.Entry.comparingByValue()).get().getKey().split(" ");
            String serializer = define[1].substring(define[1].indexOf(";L") + 2, define[1].indexOf(";)"));
            accessor = define[1].substring(define[1].indexOf(")L") + 1);
            // The serializers' numbers are the order they are registered in.
            for (var c : classes.values()) {
                String last = null;
                var found = new HashMap<String, Integer>();
                for (var e : method(c, "<clinit>").map(EntityData::code).orElse(List.of())) {
                    if (e instanceof FieldInstruction f && f.opcode() == Opcode.GETSTATIC && f.type().stringValue().equals("L" + serializer + ";")) last = f.owner().asInternalName() + "." + f.name().stringValue();
                    else if (e instanceof InvokeInstruction i && i.type().stringValue().equals("(L" + serializer + ";)V") && last != null) found.put(last, found.size());
                }
                if (found.size() > numbers.size()) { numbers.clear(); numbers.putAll(found); }
            }
            for (var c : classes.values()) {
                String owner = c.thisClass().asInternalName(), last = null;
                int defined = 0;
                for (var e : method(c, "<clinit>").map(EntityData::code).orElse(List.of())) {
                    if (e instanceof FieldInstruction f && f.opcode() == Opcode.GETSTATIC && numbers.containsKey(f.owner().asInternalName() + "." + f.name().stringValue())) last = f.owner().asInternalName() + "." + f.name().stringValue();
                    else if (e instanceof InvokeInstruction i && i.owner().asInternalName().equals(define[0]) && i.type().stringValue().equals(define[1])) defined++;
                    else if (e instanceof FieldInstruction f && f.opcode() == Opcode.PUTSTATIC && defined > 0) {
                        // Until 1.13 a boat's two paddles were one array.
                        for (int n = 0; n < defined; n++) fields.computeIfAbsent(owner, k -> new ArrayList<>()).add(new Field(owner, f.name().stringValue() + (n == 0 ? "" : "_" + n), numbers.get(last), new String[] {"?"}));
                        defined = 0;
                    }
                }
            }
        }

        // What each starts as: `define(FIELD, value)`; 1.8 numbers its fields there too.
        var literal = new HashMap<String, TreeMap<Integer, String>>();
        // Of the two methods with that shape only one adds: the one the entity's own constructor calls again and again.
        String add = "";
        int most = 0;
        if (accessor == null) for (var c : classes.values()) for (var m : c.methods()) if (m.methodName().equalsString("<init>")) {
            var each = new HashMap<String, Integer>();
            for (var e : code(m)) if (e instanceof InvokeInstruction i && i.type().stringValue().equals("(ILjava/lang/Object;)V")) each.merge(i.owner().asInternalName() + "." + i.name().stringValue(), 1, Integer::sum);
            for (var e : each.entrySet()) if (e.getValue() > most) { most = e.getValue(); add = e.getKey(); }
        }
        for (var c : classes.values()) for (var m : c.methods()) {
            var held = new ArrayList<CodeElement>();
            Field of = null;
            for (var e : code(m)) {
                if (e instanceof FieldInstruction f && f.opcode() == Opcode.GETSTATIC && f.type().stringValue().equals(accessor)) {
                    of = fields.getOrDefault(f.owner().asInternalName(), List.of()).stream().filter(x -> x.name.equals(f.name().stringValue())).findFirst().orElse(null);
                    held.clear();
                } else if (e instanceof InvokeInstruction i && of != null && i.type().stringValue().startsWith("(" + accessor + "Ljava/lang/Object;)")) {
                    // `set` has the same shape, but only `define` is called where the entity is made.
                    if (of.value[0].equals("?")) of.value[0] = value(held);
                    of = null;
                } else held.add(e);
            }
            if (accessor != null) continue;
            held.clear();
            for (var e : code(m)) {
                if (e instanceof InvokeInstruction i && i.type().stringValue().equals("(ILjava/lang/Object;)V") && add.equals(i.owner().asInternalName() + "." + i.name().stringValue()) && held.size() > 1) {
                    int at = -1;
                    for (int k = held.size() - 1; k >= 0; k--) if (gives(held.get(k), i.owner().asInternalName())) { at = k; break; }
                    if (at >= 0 && at + 1 < held.size() && held.get(at + 1) instanceof ConstantInstruction n) {
                        var rest = held.subList(at + 2, held.size());
                        String type = rest.stream().filter(x -> x instanceof InvokeInstruction v && v.owner().asInternalName().matches("java/lang/(Byte|Short|Integer|Float)") && (v.name().equalsString("valueOf") || v.name().equalsString("<init>"))).map(x -> called(((InvokeInstruction) x).owner().asInternalName(), null)).findFirst().orElse("?");
                        literal.computeIfAbsent(c.thisClass().asInternalName(), k -> new TreeMap<>()).put((Integer) n.constantValue(), type + "=" + value(rest));
                    }
                    held.clear();
                } else if (e instanceof InvokeInstruction i && i.type().stringValue().equals("(II)V") && held.size() > 1 && held.getLast() instanceof ConstantInstruction t && held.get(held.size() - 2) instanceof ConstantInstruction n && t.constantValue() instanceof Integer
                    && held.stream().anyMatch(x -> gives(x, i.owner().asInternalName()))) {
                    literal.computeIfAbsent(c.thisClass().asInternalName(), k -> new TreeMap<>()).putIfAbsent((Integer) n.constantValue(), "type" + t.constantValue() + "=none");
                    held.clear();
                } else held.add(e);
            }
        }

        // The class each entity type makes: from the constructor or the class next to its name where types are registered.
        String root = fields.isEmpty() ? null : fields.keySet().stream().filter(k -> fields.keySet().stream().filter(o -> under(o, k)).count() > fields.size() / 2).max(Comparator.comparingInt(k -> fields.get(k).size())).orElse(null);
        if (root != null) while (fields.containsKey(above(classes.get(root)))) root = above(classes.get(root));
        var types = new TreeMap<String, String>();
        for (var c : classes.values()) {
            var found = new TreeMap<String, String>();
            for (var m : c.methods()) {
                if (!m.methodName().equalsString("<clinit>")) continue;
                String name = null;
                for (var e : code(m)) {
                    if (e instanceof ConstantInstruction k && k.constantValue() instanceof String s) name = s;
                    // From 26.2 a type goes by its key: `register(EntityTypeIds.COW, ...)`.
                    if (e instanceof FieldInstruction f && f.opcode() == Opcode.GETSTATIC && f.owner().asInternalName().endsWith("/EntityTypeIds")) name = f.name().stringValue().toLowerCase(Locale.ROOT);
                    String made = null;
                    if (e instanceof InvokeDynamicInstruction d) for (var arg : d.bootstrapArgs()) if (arg instanceof DirectMethodHandleDesc h) {
                        String owner = h.owner().descriptorString().replaceAll("^L|;$", "");
                        if (h.methodName().equals("<init>")) made = owner;
                        else if (owner.equals(c.thisClass().asInternalName())) made = makes(c, h.methodName(), h.lookupDescriptor());
                    }
                    if (e instanceof InvokeInstruction i && i.opcode() == Opcode.INVOKESTATIC && i.owner().equals(c.thisClass()) && name != null && !found.containsKey(name)) made = makes(c, i.name().stringValue(), i.type().stringValue());
                    if (made != null && name != null && root != null && under(made, root)) found.putIfAbsent(name, made);
                }
            }
            if (found.size() > types.size()) { types.clear(); types.putAll(found); }
        }
        // Until 1.12 a call names both: `register(92, "cow", EntityCow.class, "Cow")`, before 1.11 `addMapping(EntityCow.class, "Cow", 92)`.
        if (types.size() < 20) {
            types.clear();
            for (var c : classes.values()) {
                var found = new TreeMap<String, String>();
                for (var m : c.methods()) {
                    String made = null, name = null;
                    for (var e : code(m)) {
                        if (e instanceof ConstantInstruction k && k.constantValue() instanceof ClassDesc d) made = d.descriptorString().replaceAll("^L|;$", "");
                        else if (e instanceof ConstantInstruction k && k.constantValue() instanceof String s) name = name == null ? s : name;
                        // The minecarts are named by what they carry: `addMapping(EntityMinecartChest.class, Type.CHEST.getName(), 43)`.
                        else if (e instanceof FieldInstruction f && f.opcode() == Opcode.GETSTATIC && made != null && name == null) name = lastWord(f);
                        else if (e instanceof InvokeInstruction i && made != null && i.opcode() == Opcode.INVOKEVIRTUAL) continue;
                        else if (e instanceof InvokeInstruction i) {
                            if (i.type().stringValue().contains("Ljava/lang/Class;") && i.type().stringValue().contains("Ljava/lang/String;") && made != null && name != null && (root != null ? under(made, root) : entity(made, literal))) found.putIfAbsent(name, made);
                            made = name = null;
                        }
                    }
                }
                if (found.size() > types.size()) { types.clear(); types.putAll(found); }
            }
        }
        // Players, and before 1.14 fishing bobbers, are of no type that names their class.
        for (var c : classes.values()) for (var m : c.methods()) if (m.methodName().equalsString("<init>") && m.methodType().stringValue().contains("com/mojang/authlib/GameProfile")) {
            String k = c.thisClass().asInternalName();
            if (root != null ? under(k, root) : entity(k, literal)) {
                while ((root != null ? fields.getOrDefault(k, List.of()).isEmpty() : !literal.containsKey(k)) && classes.containsKey(above(classes.get(k)))) k = above(classes.get(k));
                types.put("player", k);
            }
        }

        var out = new StringBuilder();
        // What colour each effect's particles are: the number after its name where effects are registered.
        for (var c : classes.values()) for (var m : c.methods()) {
            var colors = new LinkedHashMap<String, Integer>();
            String name = null;
            for (var e : code(m)) if (e instanceof ConstantInstruction k) {
                if (k.constantValue() instanceof String s && s.matches("[a-z_]+")) name = s;
                else if (k.constantValue() instanceof Integer n && n > 1000 && name != null) { colors.putIfAbsent(name, n); name = null; }
            }
            if (colors.containsKey("night_vision") && colors.containsKey("jump_boost")) { out.append("#effects"); colors.forEach((k, v) -> out.append(' ').append(k).append('=').append(v)); out.append('\n'); break; }
        }
        for (var t : types.entrySet()) {
            var chain = new ArrayDeque<String>();
            for (String k = t.getValue(); classes.containsKey(k); k = above(classes.get(k))) chain.push(k);
            out.append(t.getKey());
            if (root == null) {
                var all = new TreeMap<Integer, String>();
                for (String k : chain) if (literal.containsKey(k)) for (var e : literal.get(k).entrySet()) all.put(e.getKey(), called(k, null) + ":" + e.getValue());
                all.forEach((k, v) -> out.append(' ').append(k).append('=').append(v));
            } else {
                int at = 0;
                for (String k : chain) {
                    int n = 0;
                    for (var f : fields.getOrDefault(k, List.of())) {
                        String name = named.isEmpty() && k.length() < 5 ? called(k, null) + "." + n : called(k, f.name);
                        out.append(' ').append(at++).append('=').append(name).append(':').append(f.serializer).append('=').append(f.value[0]);
                        n++;
                    }
                }
            }
            out.append('\n');
        }
        Files.writeString(Path.of(a[2]), out);
        System.out.println(a[0].replaceAll(".*/([^/]+)/server.jar|.*/", "$1") + ": " + types.size() + " types, " + numbers.size() + " serializers");
    }

    /** Whether an instruction puts an object of that class on the stack. */
    static boolean gives(CodeElement e, String type) {
        return e instanceof FieldInstruction f && f.opcode() == Opcode.GETFIELD && f.type().stringValue().equals("L" + type + ";") || e instanceof InvokeInstruction i && i.type().stringValue().endsWith(")L" + type + ";");
    }

    static boolean entity(String c, Map<String, TreeMap<Integer, String>> literal) {
        for (; classes.containsKey(c); c = above(classes.get(c))) if (literal.getOrDefault(c, new TreeMap<>()).containsKey(0)) return true;
        return false;
    }

    /** The last text an enum's constant is made with. */
    static String lastWord(FieldInstruction of) {
        var c = classes.get(of.owner().asInternalName());
        String word = null;
        if (c != null) for (var e : method(c, "<clinit>").map(EntityData::code).orElse(List.of())) {
            if (e instanceof ConstantInstruction k && k.constantValue() instanceof String s) word = s;
            else if (e instanceof FieldInstruction f && f.opcode() == Opcode.PUTSTATIC && f.name().equalsString(of.name().stringValue())) return word;
        }
        return null;
    }

    /** The class a factory method of the entity types makes. */
    static String makes(ClassModel c, String name, String type) {
        for (var m : c.methods()) if (m.methodName().equalsString(name) && m.methodType().equalsString(type)) for (var e : code(m)) {
            if (e instanceof NewObjectInstruction n) return n.className().asInternalName();
            if (e instanceof InvokeDynamicInstruction d) for (var arg : d.bootstrapArgs()) if (arg instanceof DirectMethodHandleDesc h && h.owner().descriptorString().equals("L" + c.thisClass().asInternalName() + ";") && !h.methodName().equals(name)) {
                String made = makes(c, h.methodName(), h.lookupDescriptor());
                if (made != null) return made;
            }
        }
        return null;
    }
}
