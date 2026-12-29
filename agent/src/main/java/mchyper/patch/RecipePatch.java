// Family "block-entity.recipe-search": furnaces and machines look for a recipe among those that take what they hold, not among all of them
// (src/game/.../HyperRecipes, bridge/Recipes, known-recipes.txt). FastSuite's own search, which wakes a pool of threads each time, is answered the same way.
// No Blood: what is left is one look in a table and the recipe's own test.
package mchyper.patch;

import java.io.*;
import java.util.*;
import mchyper.bridge.Recipes;
import mchyper.map.ShapeHash;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class RecipePatch extends FamilyPatch implements Opcodes {
    private static final String C = "net/minecraft/world/item/crafting/", MANAGER = C + "RecipeManager", INGREDIENT = C + "Ingredient", HYPER = C + "HyperRecipes", INPUT = "L" + C + "RecipeInput;", LEVEL = "Lnet/minecraft/world/level/Level;", HOLDER = "L" + C + "RecipeHolder;",
        STREAM = "Ljava/util/stream/Stream;", OPTIONAL = "Ljava/util/Optional;", SUITE = "dev/shadowsoffire/fastsuite/CachedRecipeList", LISTS = "Ljava/util/List;", TYPE = "L" + C + "RecipeType;";
    private static final Map<String, List<String[]>> KNOWN = new HashMap<String, List<String[]>>();

    static {
        try {
            BufferedReader r = new BufferedReader(new InputStreamReader(mchyper.agent.Resources.open("mchyper/known-recipes.txt"), "UTF-8"));
            for (String l; (l = r.readLine()) != null; ) if (!l.isEmpty() && !l.startsWith("#")) know(l.split(" "));
            r.close();
        } catch (Exception e) { throw new IllegalStateException("known-recipes.txt", e); }
        know(new String[] { INGREDIENT + "$ItemValue", "getItems", "()Ljava/util/Collection;", "eaf2355e2f21407a" });
        know(new String[] { INGREDIENT + "$TagValue", "getItems", "()Ljava/util/Collection;", "091965542f27a2a2" });
        Recipes.PART.needed = 2;
    }

    private static void know(String[] l) {
        List<String[]> of = KNOWN.get(l[0]);
        if (of == null) KNOWN.put(l[0], of = new ArrayList<String[]>());
        of.add(l);
    }

    @Override public String id() { return Recipes.PART.id(); }

    @Override public boolean leansOn(String name) { return KNOWN.containsKey(name) || name.equals(MANAGER) || name.equals(INGREDIENT) || name.equals(SUITE); }

    @Override public boolean wants(String name, byte[] bytes) { return leansOn(name); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        try {
            if (KNOWN.containsKey(name)) {
                StringBuilder no = new StringBuilder();
                for (String[] k : KNOWN.get(name)) {
                    String why = Hooks.verified(loader, in, name, k[1], k[2], k[3]);
                    if (why.isEmpty()) Recipes.read(name, k[1]); else no.append(no.length() > 0 ? "; " : "always tried: ").append(why);
                }
                return no.length() > 0 ? new ZipSwap.Result(null, no.toString()) : new ZipSwap.Result(in, "its rule is the one that was read");
            }
            ClassNode c = Hooks.node(in);
            if (name.equals(INGREDIENT)) {
                String why = Hooks.verified(loader, in, name, "test", "(Lnet/minecraft/world/item/ItemStack;)Z", "dd64a0f9c98e13a3");
                if (!why.isEmpty()) throw new Exception(why);
                Recipes.PART.proved(name);
                return new ZipSwap.Result(in, "shape proved unchanged");
            }
            if (name.equals(SUITE)) suite(in, c); else manager(in, c);
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            if (name.equals(MANAGER)) Recipes.PART.proved(name);
            return new ZipSwap.Result(w.toByteArray(), "only recipes that take the first item held are tried; shadow-verified at run time");
        } catch (Exception e) {
            String why = name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage();
            if (!name.equals(SUITE)) Recipes.PART.refuse(why); // without its own list answered, FastSuite searches as it always did
            return new ZipSwap.Result(null, why);
        }
    }

    private static AbstractInsnNode next(AbstractInsnNode i) {
        do i = i.getNext(); while (i != null && i.getOpcode() < 0);
        return i;
    }

    private static boolean loads(AbstractInsnNode i, int local) { return i != null && i.getOpcode() == ALOAD && ((VarInsnNode) i).var == local; }

    private static boolean calls(AbstractInsnNode i, String name) { return i instanceof MethodInsnNode && ((MethodInsnNode) i).name.equals(name); }

    /** The one place where every recipe of a type is asked, in order, whether it matches; what mods do around it stays. */
    private static void manager(byte[] in, ClassNode c) throws Exception {
        MethodNode m = Hooks.method(c, "getRecipeFor", "(" + TYPE + INPUT + LEVEL + HOLDER + ")" + OPTIONAL);
        if (m == null) throw new Exception("getRecipeFor is missing");
        MethodInsnNode at = null;
        for (AbstractInsnNode i : m.instructions.toArray()) {
            if (!calls(i, "stream") || !((MethodInsnNode) i).desc.equals("()" + STREAM)) continue;
            AbstractInsnNode a = next(i), b = next(a), rule = next(b), filter = next(rule), first = next(filter);
            if (at != null || !loads(a, 2) || !loads(b, 3) || !(rule instanceof InvokeDynamicInsnNode) || !calls(filter, "filter") || !calls(first, "findFirst")) throw new Exception("getRecipeFor searches another way");
            Object to = ((InvokeDynamicInsnNode) rule).bsmArgs[1];
            Handle h = to instanceof Handle ? (Handle) to : null;
            if (h == null || !h.getOwner().equals(MANAGER)) throw new Exception("getRecipeFor asks something else of a recipe");
            MethodNode asks = Hooks.method(c, h.getName(), h.getDesc());
            StringBuilder s = new StringBuilder();
            for (AbstractInsnNode x = asks.instructions.getFirst(); x != null; x = x.getNext()) if (x.getOpcode() >= 0) s.append(x instanceof VarInsnNode ? "v" + ((VarInsnNode) x).var : x instanceof MethodInsnNode ? ((MethodInsnNode) x).name : "op" + x.getOpcode()).append(' ');
            if (!s.toString().equals("v2 value v0 v1 matches op" + IRETURN + " ")) throw new Exception("getRecipeFor asks something else of a recipe: " + s);
            AbstractInsnNode by = i.getPrevious();
            while (by != null && by.getOpcode() < 0) by = by.getPrevious();
            if (!calls(by, "byType")) throw new Exception("getRecipeFor searches another list");
            at = (MethodInsnNode) i;
        }
        if (at == null) throw new Exception("getRecipeFor searches another way");
        for (int v : new int[] { 2, 3, 0, 1 }) m.instructions.insertBefore(at, new VarInsnNode(ALOAD, v));
        m.instructions.set(at, new MethodInsnNode(INVOKESTATIC, HYPER, "stream", "(Ljava/util/Collection;" + INPUT + LEVEL + "L" + MANAGER + ";" + TYPE + ")" + STREAM, false));
        c.fields.add(new FieldNode(ACC_PUBLIC | ACC_SYNTHETIC | ACC_TRANSIENT, "mchyper$lists", "Ljava/lang/Object;", null, null));
        AroundPatch.define(c, "HyperRecipes", null);
    }

    /** FastSuite 6.0.7: the first match among the recipes it may try on other threads, then the first among the rest. */
    private static void suite(byte[] in, ClassNode c) throws Exception {
        String ask = "(" + INPUT + LEVEL + ")" + OPTIONAL;
        for (String[] p : new String[][] { { "getRecipeFor", ask, "60477cecdff7194f" }, { "<init>", "(" + TYPE + "Ljava/util/Collection;)V", "14d62623cfdca987" }, { "lambda$getRecipeFor$1", ask, "4b9ec33ce6a8dcdf" }, { "lambda$getRecipeFor$0", "(" + INPUT + LEVEL + HOLDER + ")Z", "1702347133c15fdd" } })
            if (!p[2].equals(String.valueOf(ShapeHash.ofMethod(in, p[0], p[1])))) throw new Exception(p[0] + " is not the code that was read");
        c.fields.add(new FieldNode(ACC_PRIVATE | ACC_SYNTHETIC | ACC_TRANSIENT, "mchyper$index", "Ljava/lang/Object;", null, null));
        MethodNode made = Hooks.method(c, "<init>", "(" + TYPE + "Ljava/util/Collection;)V"), m = Hooks.method(c, "getRecipeFor", ask);
        for (AbstractInsnNode i : made.instructions.toArray()) if (i.getOpcode() == RETURN) {
            InsnList l = new InsnList();
            l.add(new VarInsnNode(ALOAD, 0));
            for (String f : new String[] { "parallelRecipes", "serialRecipes" }) { l.add(new VarInsnNode(ALOAD, 0)); l.add(new FieldInsnNode(GETFIELD, SUITE, f, LISTS)); }
            l.add(new MethodInsnNode(INVOKESTATIC, HYPER, "index", "(" + LISTS + LISTS + ")Ljava/lang/Object;", false));
            l.add(new FieldInsnNode(PUTFIELD, SUITE, "mchyper$index", "Ljava/lang/Object;"));
            made.instructions.insertBefore(i, l);
        }
        InsnList l = new InsnList();
        LabelNode go = new LabelNode();
        l.add(new VarInsnNode(ALOAD, 0));
        l.add(new FieldInsnNode(GETFIELD, SUITE, "mchyper$index", "Ljava/lang/Object;"));
        l.add(new VarInsnNode(ALOAD, 1));
        l.add(new VarInsnNode(ALOAD, 2));
        l.add(new MethodInsnNode(INVOKESTATIC, HYPER, "find", "(Ljava/lang/Object;" + INPUT + LEVEL + ")" + OPTIONAL, false));
        l.add(new VarInsnNode(ASTORE, m.maxLocals));
        l.add(new VarInsnNode(ALOAD, m.maxLocals));
        l.add(new JumpInsnNode(IFNULL, go));
        l.add(new VarInsnNode(ALOAD, m.maxLocals));
        l.add(new InsnNode(ARETURN));
        AroundPatch.first(m, l, go);
    }
}
