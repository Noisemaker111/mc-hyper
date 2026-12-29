// Writes ../../blood-rules/update_facts_1211.blood: how every 1.21.1 block state takes part in neighbour
// updates (which block class answers, what a piston does to it, the sounds it opens and shuts
// with), read off Mojang's own classes, and the sound event names in registry order.
//   java -cp <mojang-named 1.21.1 jar>:<server libraries>:<server-1.21.1.jar> Updates.java <out.blood>
import java.lang.reflect.Field;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.piston.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.*;

public class Updates {
    // The order is the numbering; `ACTS_*` in signals.blood reads it back.
    static final Class<?>[] KINDS = {
        RedStoneWireBlock.class, RedstoneWallTorchBlock.class, RedstoneTorchBlock.class, RepeaterBlock.class, ComparatorBlock.class,
        LeverBlock.class, ButtonBlock.class, ObserverBlock.class, PoweredBlock.class, RedstoneLampBlock.class, DoorBlock.class,
        TrapDoorBlock.class, FenceGateBlock.class, PistonBaseBlock.class, PistonHeadBlock.class, MovingPistonBlock.class,
        DispenserBlock.class, HopperBlock.class, PoweredRailBlock.class, DetectorRailBlock.class, TntBlock.class, NoteBlock.class,
        CopperBulbBlock.class, BellBlock.class, PressurePlateBlock.class, WeightedPressurePlateBlock.class, TrappedChestBlock.class,
        DaylightDetectorBlock.class, TargetBlock.class, TripWireHookBlock.class, LightningRodBlock.class, CalibratedSculkSensorBlock.class,
        SculkSensorBlock.class, LecternBlock.class, LiquidBlock.class, FallingBlock.class, BaseFireBlock.class,
        LeavesBlock.class, MagmaBlock.class, SoulSandBlock.class, BubbleColumnBlock.class,
        BambooStalkBlock.class, BigDripleafStemBlock.class, CactusBlock.class, ChorusFlowerBlock.class, ChorusPlantBlock.class,
        GrowingPlantBodyBlock.class, GrowingPlantHeadBlock.class, PointedDripstoneBlock.class, SugarCaneBlock.class,
        FarmBlock.class, DirtPathBlock.class, ScaffoldingBlock.class,
        RailBlock.class, AbstractSkullBlock.class, CoralBlock.class, CoralPlantBlock.class, CoralFanBlock.class, CoralWallFanBlock.class,
        SnifferEggBlock.class, FrogspawnBlock.class, FrostedIceBlock.class, BigDripleafBlock.class, CommandBlock.class, CrafterBlock.class,
        SpongeBlock.class, SnowyDirtBlock.class, CampfireBlock.class, VineBlock.class, TripWireBlock.class, AttachedStemBlock.class,
        NetherPortalBlock.class, BrushableBlock.class, MultifaceBlock.class, HugeMushroomBlock.class, SculkCatalystBlock.class,
        SculkShriekerBlock.class, MushroomBlock.class, TallSeagrassBlock.class, WetSpongeBlock.class,
        JukeboxBlock.class, CarvedPumpkinBlock.class, TurtleEggBlock.class, AbstractCauldronBlock.class, ComposterBlock.class,
    };

    static Object get(Class<?> owner, Object from, Class<?> type) throws Exception {
        for (Class<?> c = owner; c != null; c = c.getSuperclass())
            for (Field f : c.getDeclaredFields())
                if (f.getType() == type) { f.setAccessible(true); return f.get(from); }
        throw new IllegalStateException(owner + " has no " + type);
    }

    static int id(SoundEvent s) { return BuiltInRegistries.SOUND_EVENT.getId(s); }

    static void array(StringBuilder out, String name, String type, List<String> values) {
        out.append("/// @derived net/minecraft/world/level/block/Block.BLOCK_STATE_REGISTRY\n");
        out.append(name.startsWith("CLICK_") ? "pub const " : "const ").append(name).append(": [").append(type).append("; ").append(values.size()).append("] = [\n");
        for (int i = 0; i < values.size(); i += 24)
            out.append("    ").append(String.join(", ", values.subList(i, Math.min(i + 24, values.size())))).append(",\n");
        out.append("]\n\n");
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        var level = EmptyBlockGetter.INSTANCE;
        List<String> starts = new ArrayList<>(), words = new ArrayList<>(), first = new ArrayList<>(), on = new ArrayList<>(), off = new ArrayList<>();
        List<String> tuneStarts = new ArrayList<>(), tunes = new ArrayList<>();
        int before = -1, tune = -1;
        for (int id = 0; id < Block.BLOCK_STATE_REGISTRY.size(); id++) {
            BlockState s = Block.BLOCK_STATE_REGISTRY.byId(id);
            Block b = s.getBlock();
            int kind = 0;
            for (int k = 0; k < KINDS.length && kind == 0; k++) if (KINDS[k].isInstance(b)) kind = k + 1;
            int f = kind & 63 | kind >> 6 << 13 | s.getPistonPushReaction().ordinal() << 6;
            if (s.getDestroySpeed(level, BlockPos.ZERO) == -1f) f |= 1 << 9;
            if (s.hasBlockEntity()) f |= 1 << 10;
            if (s.hasAnalogOutputSignal()) f |= 1 << 11;
            if (s.canBeReplaced()) f |= 1 << 12;
            if (s.isSolid()) f |= 1 << 14;
            if (f != before) { starts.add(id + "u16"); words.add(f + "u16"); before = f; }
            if (s.instrument().ordinal() != tune) { tune = s.instrument().ordinal(); tuneStarts.add(id + "u16"); tunes.add(tune + "u8"); }
        }
        for (Block b : BuiltInRegistries.BLOCK) {
            SoundEvent up, down;
            if (b instanceof DoorBlock d) { up = d.type().doorOpen(); down = d.type().doorClose(); }
            else if (b instanceof TrapDoorBlock) { var t = (BlockSetType) get(TrapDoorBlock.class, b, BlockSetType.class); up = t.trapdoorOpen(); down = t.trapdoorClose(); }
            else if (b instanceof FenceGateBlock) { var t = (WoodType) get(FenceGateBlock.class, b, WoodType.class); up = t.fenceGateOpen(); down = t.fenceGateClose(); }
            else if (b instanceof ButtonBlock) { var t = (BlockSetType) get(ButtonBlock.class, b, BlockSetType.class); up = t.buttonClickOn(); down = t.buttonClickOff(); }
            else if (b instanceof BasePressurePlateBlock) { var t = (BlockSetType) get(BasePressurePlateBlock.class, b, BlockSetType.class); up = t.pressurePlateClickOn(); down = t.pressurePlateClickOff(); }
            else continue;
            first.add(Block.getId(b.getStateDefinition().getPossibleStates().get(0)) + "u16");
            on.add(id(up) + "i32");
            off.add(id(down) + "i32");
        }
        List<String> sounds = new ArrayList<>();
        for (SoundEvent s : BuiltInRegistries.SOUND_EVENT) sounds.add(s.getLocation().getPath());
        StringBuilder out = new StringBuilder();
        out.append("/// GENERATED by blood-server/oracle/Updates.java from the 1.21.1 bytecode. Do not edit.\n///\n");
        out.append("/// Runs of block state ids that share a fact word: bits 0..5 the class that answers an update,\n");
        out.append("/// 6..8 what a piston does to it, 9 unbreakable, 10 has a block entity, 11 read by comparators,\n");
        out.append("/// 12 replaceable, 13 the class number's seventh bit, 14 solid as the game once counted it. Then the sounds of what opens and clicks, by first state, and every sound's name.\n///\n");
        out.append("/// @derived net/minecraft/world/level/block/state/BlockBehaviour.neighborChanged\nnamespace mc_rules\n\n");
        array(out, "UPDATE_RUN_START", "u16", starts);
        array(out, "UPDATE_RUN_FACTS", "u16", words);
        array(out, "NOTE_RUN_START", "u16", tuneStarts);
        array(out, "NOTE_RUN_TUNE", "u8", tunes);
        List<String> names = new ArrayList<>();
        for (var n : NoteBlockInstrument.values()) names.add(n.getSerializedName() + (n.worksAboveNoteBlock() ? "+" : ""));
        out.append("/// What a note block plays over or under a block, by number; `+` for a head, which plays from on top.\n///\n/// @derived net/minecraft/world/level/block/state/properties/NoteBlockInstrument\nconst NOTE_TUNES_1211: str = \"").append(String.join(" ", names)).append("\"\n\n");
        array(out, "CLICK_FIRST", "u16", first);
        array(out, "CLICK_ON", "i32", on);
        array(out, "CLICK_OFF", "i32", off);
        out.append("/// @derived net/minecraft/sounds/SoundEvents\npub const SOUND_NAMES_1211: str = \"").append(String.join(" ", sounds)).append("\"\n");
        Files.writeString(Path.of(args[0]), out);
        System.out.println(starts.size() + " runs, " + first.size() + " clickers, " + sounds.size() + " sounds");
        System.exit(0);
    }
}
