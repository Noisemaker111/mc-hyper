// Registry data for the shared Blood block rules. Run with the named 1.21.1 server and its libraries:
// java -cp <server-named.jar>:<libs/*> BlockMaterials.java ../../blood-rules/materials_1211.blood
import java.nio.file.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.Holder;
import net.minecraft.core.Registry;
import net.minecraft.core.registries.*;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.packs.*;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.tags.*;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.item.Item;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.pathfinder.PathComputationType;

public class BlockMaterials {
    static <T> void tags(Registry<T> registry, MultiPackResourceManager files) {
        var tags = new TagLoader<>(registry::getHolder, Registries.tagsDirPath(registry.key())).loadAndBuild(files);
        Map<TagKey<T>, List<Holder<T>>> bound = new HashMap<>();
        tags.forEach((id, all) -> bound.put(TagKey.create(registry.key(), id), List.copyOf(all)));
        registry.bindTags(bound);
    }
    static void array(StringBuilder out, String name, String type, List<?> data, String source) {
        out.append("\n/// @derived net/minecraft/world/level/").append(source).append("\npub const ").append(name)
           .append(": [").append(type).append("; ").append(data.size()).append("] = [\n");
        for (int i = 0; i < data.size(); i++) {
            if (i % 16 == 0) out.append("   ");
            out.append(" ").append(data.get(i)).append(",");
            if (i % 16 == 15 || i == data.size() - 1) out.append("\n");
        }
        out.append("]\n");
    }
    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        try (var files = new MultiPackResourceManager(PackType.SERVER_DATA, List.of(ServerPacksSource.createVanillaPackSource()))) {
            tags(BuiltInRegistries.BLOCK, files);
            tags(BuiltInRegistries.FLUID, files);
        }
        List<Integer> items = new ArrayList<>(), sounds = new ArrayList<>(), events = new ArrayList<>();
        List<Float> speed = new ArrayList<>(), jump = new ArrayList<>(), volume = new ArrayList<>(), pitch = new ArrayList<>();
        Map<SoundType,Integer> types = new LinkedHashMap<>();
        // Relationships held by the blocks, independent of the click that uses them.
        var head = GrowingPlantBlock.class.getDeclaredMethod("getHeadBlock");
        head.setAccessible(true);
        var seed = AttachedStemBlock.class.getDeclaredField("seed");
        seed.setAccessible(true);
        List<Integer> redirects = new ArrayList<>(), sources = new ArrayList<>();
        for (Block b : BuiltInRegistries.BLOCK) {
            Item source = b.asItem();
            if (b instanceof FlowerPotBlock pot && pot.getPotted() != Blocks.AIR) source = pot.getPotted().asItem();
            if (b instanceof GrowingPlantBodyBlock) source = ((Block) head.invoke(b)).asItem();
            if (b instanceof AttachedStemBlock) source = BuiltInRegistries.ITEM.get(((ResourceKey<?>) seed.get(b)).location());
            if (b instanceof BambooSaplingBlock) source = Blocks.BAMBOO.asItem();
            if (b instanceof TallSeagrassBlock) source = Blocks.SEAGRASS.asItem();
            if (b instanceof CandleCakeBlock) source = Blocks.CAKE.asItem();
            if (source != b.asItem()) {
                redirects.add(BuiltInRegistries.BLOCK.getId(b));
                sources.add(BuiltInRegistries.ITEM.getId(source));
            }
            items.add(BuiltInRegistries.ITEM.getId(b.asItem()));
            speed.add(b.getSpeedFactor());
            jump.add(b.getJumpFactor());
            var t = b.defaultBlockState().getSoundType();
            sounds.add(types.computeIfAbsent(t, unused -> types.size()));
        }
        for (var t : types.keySet()) {
            volume.add(t.getVolume());
            pitch.add(t.getPitch());
            for (SoundEvent s : List.of(t.getBreakSound(), t.getStepSound(), t.getPlaceSound(), t.getHitSound(), t.getFallSound())) {
                int id = BuiltInRegistries.SOUND_EVENT.getId(s);
                if (id < 0) throw new IllegalStateException(s.getLocation().toString());
                events.add(id);
            }
        }
        List<Integer> starts = new ArrayList<>(), modes = new ArrayList<>();
        for (int i = 0; i < Block.BLOCK_STATE_REGISTRY.size(); i++) {
            var state = Block.stateById(i);
            int mask = 0;
            for (var mode : PathComputationType.values()) if (state.isPathfindable(mode)) mask |= 1 << mode.ordinal();
            if (i == 0 || modes.getLast() != mask) { starts.add(i); modes.add(mask); }
        }
        var out = new StringBuilder("""
            /// Generated by blood-server/oracle/BlockMaterials.java from the 1.21.1 registries.
            /// Indexed by block, sound type or state run as indicated.
            namespace mc_rules
            """);
        array(out, "BLOCK_ITEM", "u16", items, "block/Block.asItem");
        array(out, "SOURCE_BLOCK", "u16", redirects, "block/Block");
        array(out, "SOURCE_ITEM", "u16", sources, "block/Block.asItem");
        array(out, "BLOCK_SPEED", "f32", speed, "block/Block.getSpeedFactor");
        array(out, "BLOCK_JUMP", "f32", jump, "block/Block.getJumpFactor");
        array(out, "BLOCK_SOUND", "u8", sounds, "block/state/BlockBehaviour.getSoundType");
        array(out, "MATERIAL_VOLUME", "f32", volume, "block/SoundType.getVolume");
        array(out, "MATERIAL_PITCH", "f32", pitch, "block/SoundType.getPitch");
        array(out, "MATERIAL_EVENTS", "u16", events, "block/SoundType");
        array(out, "PATH_START", "u16", starts, "block/Block.BLOCK_STATE_REGISTRY");
        array(out, "PATH_MODES", "u8", modes, "block/state/BlockBehaviour.isPathfindable");
        Files.writeString(Path.of(args[0]), out);
        System.exit(0);
    }
}
