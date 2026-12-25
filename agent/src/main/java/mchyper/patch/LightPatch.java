// Family "lighting": LightEngine.propagateIncreases hands its queue to Blood (bridge/Light). The kernel is a port, so every method
// it stands in for, or reads the game through, must have the exact shape it was read from: vanilla 1.21.1 or NeoForge's build of it.
package mchyper.patch;

import java.util.*;
import mchyper.bridge.Light;
import mchyper.map.ShapeHash;
import org.objectweb.asm.*;

public final class LightPatch extends FamilyPatch {
    private static final String ROOT = "net/minecraft/world/level/", ENGINE = ROOT + "lighting/LightEngine";
    /** Class to its methods: "name descriptor hash..." must be present with one of the hashes; a bare name must not be declared. */
    private static final Map<String, String[]> SHAPES = new HashMap<String, String[]>();

    private static void of(String cls, String... methods) { SHAPES.put(ROOT + cls, methods); }

    static {
        of("block/state/BlockBehaviour$BlockStateBase",
            "getLightBlock (Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;)I 7a8001bdfe9eabf8 da26cf7c5dc0e013",
            "getFaceOcclusionShape (Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;Lnet/minecraft/core/Direction;)Lnet/minecraft/world/phys/shapes/VoxelShape; 01b08afe96a75786 b1167dc5809e3be2",
            "canOcclude ()Z 0427bf2c382520b2",
            "useShapeForLightOcclusion ()Z 3a416d7af5aa6a37");
        of("chunk/DataLayer",
            "get (III)I e178977694e861ab",
            "get (I)I ef858fba02d752bd",
            "set (IIII)V bbc3748bea581c27",
            "set (II)V 346b6e43da032b31",
            "getData ()[B ac954ad7461b500f",
            "copy ()Lnet/minecraft/world/level/chunk/DataLayer; 82b9d5ca286517b6");
        of("chunk/ImposterProtoChunk",
            "getBlockState (Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/level/block/state/BlockState; bcd0659b521635ac",
            "getSection (I)Lnet/minecraft/world/level/chunk/LevelChunkSection; 006bffaaab534f7b 4578b3da877307db");
        of("chunk/LevelChunk",
            "getBlockState (Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/level/block/state/BlockState; ef8784e9306dc071");
        of("chunk/LevelChunkSection",
            "getBlockState (III)Lnet/minecraft/world/level/block/state/BlockState; 891e5c530645886f",
            "hasOnlyAir ()Z 7f8376cc755a2a63");
        of("chunk/PalettedContainer",
            "get (III)Ljava/lang/Object; c7628b6440a9ca58",
            "get (I)Ljava/lang/Object; f507fe1f78dc1e96");
        of("chunk/ProtoChunk",
            "getBlockState (Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/level/block/state/BlockState; 8f8cf3daad880341");
        of("lighting/BlockLightEngine",
            "propagateIncrease (JJI)V 15a1ced7e3c25720 c5aac3bfb2989494",
            "getState",
            "getOpacity",
            "shapeOccludes",
            "getOcclusionShape",
            "getChunk",
            "enqueueIncrease");
        of("lighting/BlockLightSectionStorage",
            "getStoredLevel",
            "setStoredLevel",
            "storingLightForSection",
            "getDataLayer");
        of("lighting/DataLayerStorageMap",
            "copyDataLayer (J)Lnet/minecraft/world/level/chunk/DataLayer; 8bb1e69d9843857d");
        of("lighting/LayerLightSectionStorage",
            "storingLightForSection (J)Z c44945e6770361e7",
            "getStoredLevel (J)I bffbc28546a7a1af",
            "setStoredLevel (JI)V 1ba372414c918d74",
            "getDataLayer (JZ)Lnet/minecraft/world/level/chunk/DataLayer; 62d67031a8c2a7aa",
            "getDataLayer (Lnet/minecraft/world/level/lighting/DataLayerStorageMap;J)Lnet/minecraft/world/level/chunk/DataLayer; e9092a5f4cec949f");
        of("lighting/LightEngine",
            "propagateIncreases ()I 87efd066eaaa1d23",
            "getState (Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/level/block/state/BlockState; 76ccdbc626095434 c9b376ee9018123e",
            "getOpacity (Lnet/minecraft/world/level/block/state/BlockState;Lnet/minecraft/core/BlockPos;)I 3a7d5304b4076ea6",
            "shapeOccludes (JLnet/minecraft/world/level/block/state/BlockState;JLnet/minecraft/world/level/block/state/BlockState;Lnet/minecraft/core/Direction;)Z 328785da9a3b0d54",
            "getOcclusionShape (Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/level/block/state/BlockState;Lnet/minecraft/core/Direction;)Lnet/minecraft/world/phys/shapes/VoxelShape; 90905ea95b0b617c",
            "getOcclusionShape (Lnet/minecraft/world/level/block/state/BlockState;JLnet/minecraft/core/Direction;)Lnet/minecraft/world/phys/shapes/VoxelShape; 3a7fea255ff21169",
            "isEmptyShape (Lnet/minecraft/world/level/block/state/BlockState;)Z 89071276ae82990c",
            "getChunk (II)Lnet/minecraft/world/level/chunk/LightChunk; 8ab3bab534d8bdd5",
            "enqueueIncrease (JJ)V 06f17556d5993a9e");
        of("lighting/LightEngine$QueueEntry",
            "increaseSkipOneDirection (IZLnet/minecraft/core/Direction;)J 994e5b0fdb0a5172",
            "shouldPropagateInDirection (JLnet/minecraft/core/Direction;)Z 7fbde3f08dd0e3ee",
            "getFromLevel (J)I 30327edfe5783b53",
            "isFromEmptyShape (J)Z 50e28cc66c4bc803",
            "isIncreaseFromEmission (J)Z 561e03510583e105",
            "withoutDirection (JLnet/minecraft/core/Direction;)J 46defbdaf5f3474c",
            "withLevel (JI)J 84a765c23417c3b1");
        of("lighting/SkyLightEngine",
            "propagateIncrease (JJI)V b078671884924245",
            "countEmptySectionsBelowIfAtBorder (J)I f03462d272b286a1",
            "propagateFromEmptySections (JLnet/minecraft/core/Direction;IZI)V 7047d506722d3d45",
            "crossedSectionEdge (Lnet/minecraft/core/Direction;II)Z 104ff467280adf97",
            "getState",
            "getOpacity",
            "shapeOccludes",
            "getOcclusionShape",
            "getChunk",
            "enqueueIncrease");
        of("lighting/SkyLightSectionStorage",
            "hasLightDataAtOrBelow (I)Z aba4dd5b060064d7",
            "getStoredLevel",
            "setStoredLevel",
            "storingLightForSection",
            "getDataLayer");
    }

    @Override public String id() { return "lighting.increase"; }

    @Override public boolean wants(String internalName, byte[] bytes) { return SHAPES.containsKey(internalName); }

    @Override public ZipSwap.Result apply(ClassLoader loader, String internalName, byte[] bytes) {
        Set<String> declared = new HashSet<String>();
        new ClassReader(bytes).accept(new ClassVisitor(Opcodes.ASM9) {
            @Override public MethodVisitor visitMethod(int a, String n, String d, String s, String[] e) { declared.add(n); return null; }
        }, ClassReader.SKIP_CODE);
        for (String want : SHAPES.get(internalName)) {
            String[] p = want.split(" ");
            boolean same = p.length == 1 ? !declared.contains(p[0]) : Arrays.asList(p).subList(2, p.length).contains(ShapeHash.ofMethod(bytes, p[0], p[1]));
            String mod = "";
            if (!same && p.length > 1) {
                byte[] jar = Hooks.original(loader, internalName);
                if (jar != null && Arrays.asList(p).subList(2, p.length).contains(ShapeHash.ofMethod(jar, p[0], p[1]))) {
                    mod = Hooks.check(bytes, Hooks.node(bytes), Hooks.node(jar), p[0], p[1], false);
                    same = mod.isEmpty();
                }
            }
            if (!same) {
                String why = internalName.substring(internalName.lastIndexOf('/') + 1) + "." + p[0] + " is not the code the kernel was ported from" + (mod.isEmpty() ? "" : ": " + mod);
                Light.refuse(why);
                return new ZipSwap.Result(null, why);
            }
        }
        Light.proved(internalName.replace('/', '.'));
        if (!internalName.equals(ENGINE)) return new ZipSwap.Result(bytes, "shape proved unchanged");
        ClassReader r = new ClassReader(bytes);
        ClassWriter w = new ClassWriter(r, ClassWriter.COMPUTE_MAXS);
        r.accept(new ClassVisitor(Opcodes.ASM9, w) {
            @Override public MethodVisitor visitMethod(int a, String n, String d, String s, String[] e) {
                MethodVisitor m = super.visitMethod(a, n, d, s, e);
                if (!n.equals("propagateIncreases") || !d.equals("()I")) return m;
                return new MethodVisitor(Opcodes.ASM9, m) {
                    private boolean counting;
                    // the proved body is `int count = 0; while (...) ...; return count`
                    @Override public void visitInsn(int op) {
                        if (op == Opcodes.ICONST_0 && !counting) {
                            counting = true;
                            super.visitVarInsn(Opcodes.ALOAD, 0);
                            super.visitMethodInsn(Opcodes.INVOKESTATIC, "mchyper/bridge/Light", "increases", "(Ljava/lang/Object;)I", false);
                            return;
                        }
                        // no argument: the frame after the loop may no longer hold `this`
                        if (op == Opcodes.IRETURN) super.visitMethodInsn(Opcodes.INVOKESTATIC, "mchyper/bridge/Light", "after", "()V", false);
                        super.visitInsn(op);
                    }
                };
            }
        }, 0);
        return new ZipSwap.Result(w.toByteArray(), "queued light increases run in Blood; shadow-verified at run time");
    }
}
