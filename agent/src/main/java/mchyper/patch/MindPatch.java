// Family "entity-tick.brain": which of a creature's behaviours could start, from its memories as bits, is one Blood call (src/game/.../HyperMind, blood-dropin/minds.blood).
// Every write of a memory, a behaviour's status, the active activities or the behaviours themselves is reported as it is made.
package mchyper.patch;

import java.util.*;
import mchyper.bridge.Minds;
import mchyper.map.ShapeHash;
import org.objectweb.asm.*;
import org.objectweb.asm.tree.*;

public final class MindPatch extends FamilyPatch implements Opcodes {
    private static final String AI = "net/minecraft/world/entity/ai/", BRAIN = AI + "Brain", B = AI + "behavior/", GATE = B + "GateBehavior", MEMORY = AI + "memory/MemoryModuleType", MIND = AI + "HyperMind", BRIDGE = "mchyper/bridge/Minds", OBJ = "Ljava/lang/Object;",
        LEVEL = "Lnet/minecraft/server/level/ServerLevel;", LIVING = "Lnet/minecraft/world/entity/LivingEntity;";

    /** Class to the methods that must be the game's own, "name descriptor hash", ";;" between them. */
    private static final Map<String, String> SHAPES = new HashMap<String, String>();
    static {
        SHAPES.put("net/minecraft/world/entity/ai/Brain", "clearMemories ()V 8df78eecb8b08bbf;;eraseMemory (Lnet/minecraft/world/entity/ai/memory/MemoryModuleType;)V 81103a5cc0f49c89;;setMemoryInternal (Lnet/minecraft/world/entity/ai/memory/MemoryModuleType;Ljava/util/Optional;)V a228810b27a80f6e;;getMemoryInternal (Lnet/minecraft/world/entity/ai/memory/MemoryModuleType;)Ljava/util/Optional; decae6f8e0db912e;;checkMemory (Lnet/minecraft/world/entity/ai/memory/MemoryModuleType;Lnet/minecraft/world/entity/ai/memory/MemoryStatus;)Z c3e6bc98215022f8;;getRunningBehaviors ()Ljava/util/List; 699965e6e81c1374;;setActiveActivity (Lnet/minecraft/world/entity/schedule/Activity;)V 0b57013fca744873;;addActivityAndRemoveMemoriesWhenStopped (Lnet/minecraft/world/entity/schedule/Activity;Lcom/google/common/collect/ImmutableList;Ljava/util/Set;Ljava/util/Set;)V 145339b862652616;;removeAllBehaviors ()V 2159a50a7ca0599b;;forgetOutdatedMemories ()V 063d2ae0c8fa7569;;startEachNonRunningBehavior (Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/entity/LivingEntity;)V 64db125b4e3c44ba;;tickEachRunningBehavior (Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/entity/LivingEntity;)V 73851adb8f254649;;lambda$clearMemories$1 (Lnet/minecraft/world/entity/ai/memory/MemoryModuleType;)V 6a5f14c673993fac");
        SHAPES.put("net/minecraft/world/entity/ai/behavior/Behavior", "getStatus ()Lnet/minecraft/world/entity/ai/behavior/Behavior$Status; a94afbcbe90e972e;;tryStart (Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/entity/LivingEntity;J)Z 5d8af49b1f4b7f56;;tickOrStop (Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/entity/LivingEntity;J)V 8bac6f7b6285ddb7;;doStop (Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/entity/LivingEntity;J)V 5e00c88d396d6580;;hasRequiredMemories (Lnet/minecraft/world/entity/LivingEntity;)Z 045bcdd590507259");
        SHAPES.put("net/minecraft/world/entity/ai/behavior/OneShot", "getStatus ()Lnet/minecraft/world/entity/ai/behavior/Behavior$Status; 17fc147f741688a3;;tryStart (Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/entity/LivingEntity;J)Z f4287ea7bafd661d;;tickOrStop (Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/entity/LivingEntity;J)V 0ab755dc74560e68;;doStop (Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/entity/LivingEntity;J)V cca932fc8c9c6ed3");
        SHAPES.put("net/minecraft/world/entity/ai/behavior/GateBehavior", "getStatus ()Lnet/minecraft/world/entity/ai/behavior/Behavior$Status; f553287aa1a75d4c;;hasRequiredMemories (Lnet/minecraft/world/entity/LivingEntity;)Z 6c04b4f7d0717365;;tryStart (Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/entity/LivingEntity;J)Z d7811e1c0c4f3cf0;;tickOrStop (Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/entity/LivingEntity;J)V 1878e99116bb346d;;doStop (Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/entity/LivingEntity;J)V f350610f8572d4c2");
        SHAPES.put("net/minecraft/world/entity/ai/behavior/ShufflingList", "shuffle ()Lnet/minecraft/world/entity/ai/behavior/ShufflingList; 71816aef822c2249;;stream ()Ljava/util/stream/Stream; b840b23cf532e258");
        SHAPES.put("net/minecraft/world/entity/ai/behavior/GateBehavior$RunningPolicy$1", "apply (Ljava/util/stream/Stream;Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/entity/LivingEntity;J)V 922a2ccbc26ac026;;lambda$apply$1 (Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/entity/LivingEntity;JLnet/minecraft/world/entity/ai/behavior/BehaviorControl;)Z 33d5cbf41ed97a94;;lambda$apply$0 (Lnet/minecraft/world/entity/ai/behavior/BehaviorControl;)Z 96fc8a642ba6fa73");
        SHAPES.put("net/minecraft/world/entity/ai/behavior/GateBehavior$RunningPolicy$2", "apply (Ljava/util/stream/Stream;Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/entity/LivingEntity;J)V f61864a8dc31c30c;;lambda$apply$1 (Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/entity/LivingEntity;JLnet/minecraft/world/entity/ai/behavior/BehaviorControl;)V 77482bd6ff641be8;;lambda$apply$0 (Lnet/minecraft/world/entity/ai/behavior/BehaviorControl;)Z 96fc8a642ba6fa73");
        SHAPES.put("net/minecraft/world/entity/ai/behavior/declarative/BehaviorBuilder$1", "trigger (Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/entity/LivingEntity;J)Z 7a0eee71b2feb766");
        SHAPES.put("net/minecraft/world/entity/ai/behavior/declarative/BehaviorBuilder$PureMemory$1", "tryTrigger (Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/entity/LivingEntity;J)Lnet/minecraft/world/entity/ai/behavior/declarative/MemoryAccessor; 50a45f522e82f6c4;;tryTrigger (Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/entity/LivingEntity;J)Ljava/lang/Object; 57a158d35554e95d");
        SHAPES.put("net/minecraft/world/entity/ai/behavior/declarative/BehaviorBuilder$Constant$1", "tryTrigger (Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/entity/LivingEntity;J)Ljava/lang/Object; 6c4d731684ae9e54");
        SHAPES.put("net/minecraft/world/entity/ai/behavior/declarative/BehaviorBuilder$Instance$1", "tryTrigger (Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/entity/LivingEntity;J)Ljava/lang/Object; 51bd058e82253ebe");
        SHAPES.put("net/minecraft/world/entity/ai/behavior/declarative/BehaviorBuilder$Instance$2", "tryTrigger (Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/entity/LivingEntity;J)Ljava/lang/Object; 15dedcd15d604400");
        SHAPES.put("net/minecraft/world/entity/ai/behavior/declarative/BehaviorBuilder$Instance$3", "tryTrigger (Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/entity/LivingEntity;J)Ljava/lang/Object; 4025d31215360dfa");
        SHAPES.put("net/minecraft/world/entity/ai/behavior/declarative/BehaviorBuilder$Instance$4", "tryTrigger (Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/entity/LivingEntity;J)Ljava/lang/Object; b5acc320a0fe11cc");
        SHAPES.put("net/minecraft/world/entity/ai/behavior/declarative/BehaviorBuilder$Instance$5", "tryTrigger (Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/world/entity/LivingEntity;J)Ljava/lang/Object; 009dd60bb049493b");
        SHAPES.put("net/minecraft/world/entity/ai/behavior/declarative/MemoryCondition$Present", "createAccessor (Lnet/minecraft/world/entity/ai/Brain;Ljava/util/Optional;)Lnet/minecraft/world/entity/ai/behavior/declarative/MemoryAccessor; 317721932b60e4e3");
        SHAPES.put("net/minecraft/world/entity/ai/behavior/declarative/MemoryCondition$Absent", "createAccessor (Lnet/minecraft/world/entity/ai/Brain;Ljava/util/Optional;)Lnet/minecraft/world/entity/ai/behavior/declarative/MemoryAccessor; d0214590a4897b12");
        SHAPES.put("net/minecraft/world/entity/ai/behavior/declarative/MemoryCondition$Registered", "createAccessor (Lnet/minecraft/world/entity/ai/Brain;Ljava/util/Optional;)Lnet/minecraft/world/entity/ai/behavior/declarative/MemoryAccessor; baa5aff96f66f180");
        SHAPES.put("net/minecraft/world/entity/ai/memory/ExpirableValue", "tick ()V 9580f289c7aca654;;hasExpired ()Z 31dc43ce0a571b18;;canExpire ()Z ac7b6bdd5e756990");
        SHAPES.put("net/minecraft/world/entity/ai/memory/MemoryModuleType", "<init> (Ljava/util/Optional;)V 576b189c5f40b497");
        SHAPES.put(B + "ShufflingList$WeightedEntry", "");
        Minds.PART.needed = SHAPES.size();
    }

    @Override public String id() { return Minds.PART.id(); }

    @Override public boolean wants(String name, byte[] bytes) { return SHAPES.containsKey(name); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String name, byte[] in) {
        try {
            if (!SHAPES.get(name).isEmpty()) for (String one : SHAPES.get(name).split(";;(?=[\\w<])")) {
                String[] p = one.split(" ");
                String is = ShapeHash.ofMethod(in, p[0], p[1]);
                if (!p[2].equals(is)) throw new Exception(p[0] + " is not the code the walk was ported from (" + is + ")");
            }
            ClassNode c = Hooks.node(in);
            String how = patch(c, name);
            Minds.PART.proved(name);
            if (how.isEmpty()) return new ZipSwap.Result(in, "shape proved unchanged");
            ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            c.accept(w);
            return new ZipSwap.Result(w.toByteArray(), how);
        } catch (Exception e) {
            String why = name.substring(name.lastIndexOf('/') + 1) + ": " + e.getMessage();
            Minds.PART.refuse(why);
            return new ZipSwap.Result(null, why);
        }
    }

    private static String patch(ClassNode c, String name) throws Exception {
        if (name.equals(BRAIN)) return brain(c);
        if (name.equals(MEMORY)) { field(c, "mchyper$id", "I"); return "a number for each kind of memory"; }
        if (name.endsWith("$WeightedEntry")) {
            field(c, "mchyper$needs", OBJ);
            show(c, "data");
            c.access |= ACC_PUBLIC;
            for (InnerClassNode i : c.innerClasses) if (i.name.equals(name)) i.access = i.access & ~(ACC_PRIVATE | ACC_PROTECTED) | ACC_PUBLIC;
            return "a part's memories kept with it";
        }
        if (name.equals(B + "ShufflingList")) { show(c, "entries"); return "its entries made visible"; }
        if (name.equals(B + "Behavior") || name.equals(B + "OneShot") || name.equals(GATE)) return behavior(c, name);
        return "";
    }

    private static String brain(ClassNode c) throws Exception {
        field(c, "mchyper$mind", OBJ);
        field(c, "mchyper$open", "I");
        field(c, "mchyper$turned", "Z");
        field(c, "mchyper$built", "Z");
        show(c, "memories", "availableBehaviorsByPriority", "activeActivities");
        int puts = 0;
        for (MethodNode m : c.methods) for (AbstractInsnNode i : m.instructions.toArray()) {
            if (i.getOpcode() != GETFIELD || !((FieldInsnNode) i).owner.equals(BRAIN)) continue;
            String f = ((FieldInsnNode) i).name;
            boolean memories = f.equals("memories"), behaviors = f.equals("availableBehaviorsByPriority"), on = f.equals("activeActivities");
            if (!memories && !behaviors && !on) continue;
            AbstractInsnNode next = i.getNext();
            while (next != null && next.getOpcode() < 0) next = next.getNext();
            if (next.getOpcode() != ARETURN) continue; // handed out, and what is done to it then is not seen
            InsnList l = new InsnList();
            l.add(new VarInsnNode(ALOAD, 0));
            l.add(new InsnNode(DUP));
            l.add(new FieldInsnNode(GETFIELD, BRAIN, "mchyper$open", "I"));
            l.add(new InsnNode(behaviors ? ICONST_2 : ICONST_1));
            l.add(new InsnNode(IOR));
            l.add(new FieldInsnNode(PUTFIELD, BRAIN, "mchyper$open", "I"));
            m.instructions.insert(i, l);
        }
        // what a mixin added may read the maps, not write them
        for (MethodNode m : c.methods) {
            Set<String> read = new HashSet<String>();
            boolean writes = false;
            for (AbstractInsnNode i : m.instructions) {
                if (i.getOpcode() == GETFIELD && ((FieldInsnNode) i).owner.equals(BRAIN)) read.add(((FieldInsnNode) i).name);
                if (i instanceof MethodInsnNode && Arrays.asList("put", "remove", "clear", "add", "addAll", "removeIf", "putAll", "computeIfAbsent", "replaceAll").contains(((MethodInsnNode) i).name) && ((MethodInsnNode) i).owner.startsWith("java/util/")) writes = true;
            }
            if (writes && (read.contains("memories") || read.contains("activeActivities") || read.contains("availableBehaviorsByPriority"))
                && !Arrays.asList("<init>", "setMemoryInternal", "lambda$clearMemories$1", "copyWithoutBehaviors", "setActiveActivity", "removeAllBehaviors", "addActivityAndRemoveMemoriesWhenStopped", "getRunningBehaviors").contains(m.name)) throw new Exception(m.name + " writes to the brain's maps");
        }
        for (MethodNode set : c.methods) if (set.name.equals("setMemoryInternal") || set.name.startsWith("lambda$clearMemories$")) for (AbstractInsnNode i : set.instructions.toArray()) if (i instanceof MethodInsnNode && ((MethodInsnNode) i).name.equals("put") && ((MethodInsnNode) i).owner.equals("java/util/Map")) {
            InsnList l = new InsnList();
            l.add(new VarInsnNode(ALOAD, 0));
            l.add(new FieldInsnNode(GETFIELD, BRAIN, "mchyper$mind", OBJ));
            l.add(new VarInsnNode(ALOAD, 1));
            if (set.name.startsWith("lambda")) l.add(new MethodInsnNode(INVOKESTATIC, "java/util/Optional", "empty", "()Ljava/util/Optional;", false)); else l.add(new VarInsnNode(ALOAD, 2));
            l.add(new MethodInsnNode(INVOKESTATIC, BRIDGE, "put", "(" + OBJ + OBJ + OBJ + ")V", false));
            set.instructions.insert(i, l);
            puts++;
        }
        if (puts != 2) throw new Exception("memories are set in " + puts + " places");
        flag(Hooks.method(c, "setActiveActivity", "(Lnet/minecraft/world/entity/schedule/Activity;)V"), "mchyper$turned", ICONST_1);
        flag(Hooks.method(c, "removeAllBehaviors", "()V"), "mchyper$built", ICONST_0);
        for (MethodNode m : c.methods) if (m.name.equals("addActivityAndRemoveMemoriesWhenStopped")) flag(m, "mchyper$built", ICONST_0);
        instead(Hooks.method(c, "forgetOutdatedMemories", "()V"), "forget", 0);
        instead(Hooks.method(c, "startEachNonRunningBehavior", "(" + LEVEL + LIVING + ")V"), "start", 2);
        instead(Hooks.method(c, "tickEachRunningBehavior", "(" + LEVEL + LIVING + ")V"), "tick", 2);
        AroundPatch.define(c, "HyperMind$1 HyperMind$Plan HyperMind$Answer HyperMind$Needs HyperMind", null);
        return "Blood says which behaviours could start; shadow-verified at run time";
    }

    private static void flag(MethodNode m, String name, int value) {
        InsnList l = new InsnList();
        l.add(new VarInsnNode(ALOAD, 0));
        l.add(new InsnNode(value));
        l.add(new FieldInsnNode(PUTFIELD, BRAIN, name, "Z"));
        m.instructions.insert(l);
    }

    /** Returns at once when ours did it. */
    private static void instead(MethodNode m, String ours, int args) {
        InsnList l = new InsnList();
        LabelNode go = new LabelNode();
        on(l, go);
        for (int k = 0; k <= args; k++) l.add(new VarInsnNode(ALOAD, k));
        l.add(new MethodInsnNode(INVOKESTATIC, MIND, ours, "(L" + BRAIN + ";" + (args == 0 ? "" : LEVEL + LIVING) + ")Z", false));
        l.add(new JumpInsnNode(IFEQ, go));
        l.add(new InsnNode(RETURN));
        AroundPatch.first(m, l, go);
    }

    private static String behavior(ClassNode c, String name) throws Exception {
        field(c, "mchyper$mind", OBJ);
        field(c, "mchyper$row", "I");
        int n = 0;
        for (MethodNode m : c.methods) for (AbstractInsnNode i : m.instructions.toArray()) if (i.getOpcode() == PUTFIELD && ((FieldInsnNode) i).name.equals("status") && ((FieldInsnNode) i).owner.equals(name) && !m.name.equals("<init>")) {
            InsnList l = new InsnList();
            l.add(new VarInsnNode(ALOAD, 0));
            l.add(new FieldInsnNode(GETFIELD, name, "mchyper$mind", OBJ));
            l.add(new VarInsnNode(ALOAD, 0));
            l.add(new FieldInsnNode(GETFIELD, name, "mchyper$row", "I"));
            l.add(new VarInsnNode(ALOAD, 0));
            l.add(new FieldInsnNode(GETFIELD, name, "status", "L" + B + "Behavior$Status;"));
            l.add(new MethodInsnNode(INVOKESTATIC, BRIDGE, "status", "(" + OBJ + "I" + OBJ + ")V", false));
            m.instructions.insert(i, l);
            n++;
        }
        if (n != 2) throw new Exception("its status is set in " + n + " places");
        if (!name.endsWith("OneShot")) show(c, "entryCondition");
        if (name.equals(GATE)) gate(c);
        return "its status is reported";
    }

    private static void gate(ClassNode c) throws Exception {
        show(c, "behaviors", "runningPolicy");
        String args = "(L" + GATE + ";" + LEVEL + LIVING + "J)";
        MethodNode m = Hooks.method(c, "tryStart", "(" + LEVEL + LIVING + "J)Z");
        AbstractInsnNode at = null;
        for (AbstractInsnNode i : m.instructions) if (i.getOpcode() == GETFIELD && ((FieldInsnNode) i).name.equals("runningPolicy")) at = i.getPrevious();
        if (at == null || at.getOpcode() != ALOAD) throw new Exception("tryStart runs no policy");
        InsnList l = new InsnList();
        LabelNode go = new LabelNode();
        on(l, go);
        call(l, "pick", args + "Z");
        l.add(new JumpInsnNode(IFEQ, go));
        l.add(new InsnNode(ICONST_1));
        l.add(new InsnNode(IRETURN));
        l.add(go);
        l.add(new FrameNode(F_SAME, 0, null, 0, null));
        m.instructions.insertBefore(at, l);
        m = Hooks.method(c, "tickOrStop", "(" + LEVEL + LIVING + "J)V");
        l = new InsnList();
        go = new LabelNode();
        LabelNode end = new LabelNode();
        on(l, go);
        call(l, "run", args + "I");
        l.add(new VarInsnNode(ISTORE, 5));
        l.add(new VarInsnNode(ILOAD, 5));
        l.add(new JumpInsnNode(IFEQ, go));
        l.add(new VarInsnNode(ILOAD, 5));
        l.add(new InsnNode(ICONST_1));
        l.add(new JumpInsnNode(IF_ICMPEQ, end));
        l.add(new VarInsnNode(ALOAD, 0));
        l.add(new VarInsnNode(ALOAD, 1));
        l.add(new VarInsnNode(ALOAD, 2));
        l.add(new VarInsnNode(LLOAD, 3));
        l.add(new MethodInsnNode(INVOKEVIRTUAL, GATE, "doStop", "(" + LEVEL + LIVING + "J)V", false));
        l.add(end);
        l.add(new FrameNode(F_SAME, 0, null, 0, null));
        l.add(new InsnNode(RETURN));
        AroundPatch.first(m, l, go);
    }

    /** The class beside the game's is there only once every part of this was proved. */
    private static void on(InsnList l, LabelNode go) {
        l.add(new FieldInsnNode(GETSTATIC, BRIDGE, "PART", "Lmchyper/bridge/Around$Part;"));
        l.add(new MethodInsnNode(INVOKEVIRTUAL, "mchyper/bridge/Around$Part", "on", "()Z", false));
        l.add(new JumpInsnNode(IFEQ, go));
    }

    private static void call(InsnList l, String ours, String desc) {
        for (int k = 0; k < 3; k++) l.add(new VarInsnNode(ALOAD, k));
        l.add(new VarInsnNode(LLOAD, 3));
        l.add(new MethodInsnNode(INVOKESTATIC, MIND, ours, desc, false));
    }

    private static void field(ClassNode c, String name, String desc) { c.fields.add(new FieldNode(ACC_PUBLIC | ACC_SYNTHETIC | ACC_TRANSIENT, name, desc, null, null)); }

    private static void show(ClassNode c, String... names) throws Exception {
        for (String n : names) {
            FieldNode f = null;
            for (FieldNode x : c.fields) if (x.name.equals(n)) f = x;
            if (f == null) throw new Exception("no field " + n);
            f.access = f.access & ~(ACC_PRIVATE | ACC_PROTECTED) | ACC_PUBLIC;
        }
    }
}
