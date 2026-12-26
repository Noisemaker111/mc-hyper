// Writes ../mc-world/newer_block_entities.blood: which blocks newer than 1.21.1 have a block entity, and what a later
// release tells clients of one nobody has touched yet where 1.21.1 tells something else or has no such type.
//   java -cp <a later server's own inner jar>:<its bundled libraries> NewerBlockEntities.java <the server jar's data version> <out.blood> <newer_content.blood> <../mc-world/block_entity_types.blood> <block_entity_tags_1211.blood>
import java.io.*;
import java.lang.reflect.Field;
import java.nio.file.*;
import java.util.*;
import java.util.regex.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.*;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.nbt.*;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.entity.BlockEntity;

public class NewerBlockEntities {
    static String quoted(String file, String name) throws Exception {
        Matcher m = Pattern.compile("const " + name + ": str = \"([^\"]*)\"").matcher(Files.readString(Path.of(file)));
        if (!m.find()) throw new IllegalStateException(name + " is not in " + file);
        return m.group(1);
    }

    static String hex(CompoundTag tag) throws Exception {
        var bytes = new ByteArrayOutputStream();
        NbtIo.write(tag, new DataOutputStream(bytes));
        return HexFormat.of().formatHex(bytes.toByteArray());
    }

    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        // A level nobody runs: a block entity asks it only for the registries.
        Field theUnsafe = sun.misc.Unsafe.class.getDeclaredField("theUnsafe"), held = Level.class.getDeclaredField("registryAccess"), in = BlockEntity.class.getDeclaredField("level");
        theUnsafe.setAccessible(true);
        var unsafe = (sun.misc.Unsafe) theUnsafe.get(null);
        RegistryAccess registries = RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY);
        Object level = unsafe.allocateInstance(ServerLevel.class);
        unsafe.putObject(level, unsafe.objectFieldOffset(held), registries);

        // Items are bound to what they are made of only once a world's registries are read.
        BuiltInRegistries.DATA_COMPONENT_INITIALIZERS.build(VanillaRegistries.createWorldLookup()).forEach(one -> one.apply());

        List<String> types = new ArrayList<>(List.of(quoted(a[3], "BLOCK_ENTITY_NAMES").split(" ")));
        int own = types.size();
        Map<Integer, CompoundTag> before = new TreeMap<>();
        for (String row : quoted(a[4], "BLOCK_ENTITY_TAGS_1211").split("\\|")) {
            String[] part = row.split(" ");
            before.put(Integer.parseInt(part[0]), NbtIo.read(new DataInputStream(new ByteArrayInputStream(HexFormat.of().parseHex(part[1])))));
        }
        Set<String> newer = new HashSet<>();
        for (String row : quoted(a[2], "NEWER_BLOCKS").split(" ")) newer.add(row.split(":")[0]);

        List<String> blocks = new ArrayList<>(), rows = new ArrayList<>();
        Map<Integer, CompoundTag> tags = new TreeMap<>();
        for (var b : BuiltInRegistries.BLOCK) {
            if (!b.defaultBlockState().hasBlockEntity()) continue;
            var be = ((EntityBlock) b).newBlockEntity(new BlockPos(8, 100, 8), b.defaultBlockState());
            if (be == null) continue;
            String type = BuiltInRegistries.BLOCK_ENTITY_TYPE.getKey(be.getType()).getPath(), block = BuiltInRegistries.BLOCK.getKey(b).getPath();
            if (!types.contains(type)) types.add(type);
            if (newer.contains(block)) blocks.add(block + ":" + types.indexOf(type));
            unsafe.putObject(be, unsafe.objectFieldOffset(in), level);
            if (be.getUpdatePacket() == null) continue;
            CompoundTag tag = be.getUpdateTag(registries), other = tags.put(types.indexOf(type), tag);
            if (other != null && !other.equals(tag)) throw new IllegalStateException(b + " tells " + tag + ", another of its type " + other);
        }
        // A type it no longer has, as beds since 26.2, no client of it is sent either.
        Set<String> has = new HashSet<>();
        for (var id : BuiltInRegistries.BLOCK_ENTITY_TYPE.keySet()) has.add(id.getPath());
        for (var e : before.entrySet()) if (!tags.containsKey(e.getKey()) && has.contains(types.get(e.getKey()))) throw new IllegalStateException(types.get(e.getKey()) + " no longer tells anything");
        for (var e : tags.entrySet()) {
            // A sign's lines are the same empty ones, written since 1.21.5 as text and before it as JSON.
            CompoundTag was = before.get(e.getKey());
            if (was != null && e.getValue().toString().equals(was.toString().replace("'\"\"'", "\"\""))) continue;
            System.out.println(e.getKey() + " " + types.get(e.getKey()) + " " + before.get(e.getKey()) + " -> " + e.getValue());
            rows.add(e.getKey() + " " + hex(e.getValue()));
        }
        Files.writeString(Path.of(a[1]), """
                /// GENERATED by ../oracle/NewerBlockEntities.java from the bytecode of data version %s. Do not edit. @generated
                namespace mc_world

                /// The block entity types later releases added, numbered on from 1.21.1's own.
                ///
                /// @derived net/minecraft/world/level/block/entity/BlockEntityType.<clinit>
                pub const NEWER_BLOCK_ENTITIES: str = "%s"

                /// `block:type`, for each block newer than 1.21.1 that has a block entity.
                ///
                /// @derived net/minecraft/world/level/block/EntityBlock.newBlockEntity
                pub const NEWER_BLOCK_ENTITY_OF: str = "%s"

                /// `type tag`, as `BLOCK_ENTITY_TAGS_1211` has them, for each type a later release tells otherwise.
                ///
                /// @derived net/minecraft/world/level/block/entity/BlockEntity.getUpdateTag
                pub const NEWER_BLOCK_ENTITY_TAGS: str = "%s"
                """.formatted(a[0], String.join(" ", types.subList(own, types.size())), String.join(" ", blocks), String.join("|", rows)));
        System.out.println(types.subList(own, types.size()) + "\n" + blocks);
        System.exit(0);
    }
}
