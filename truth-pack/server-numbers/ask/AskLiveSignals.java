import java.nio.file.*;
import java.util.*;
import net.minecraft.core.*;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.nbt.TagParser;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.entity.*;
import net.minecraft.world.level.block.state.BlockState;

/** Read live block entity signals in every orientation. Give the tile its state before asking. */
class AskLiveSignals {
    static void ask(BlockState s, String tag, int viewers) throws Exception {
        var b = s.getBlock();
        var scene = new Scene().put(0, -1, 0, Blocks.STONE.defaultBlockState()).put(0, 0, 0, s);
        scene.lay();
        var p = Scene.MID;
        var level = Scene.level;
        var tile = Objects.requireNonNull(level.getBlockEntity(p));
        tile.loadWithComponents(TagParser.parseTag(tag), Vanilla.registries);
        if (tile instanceof TrappedChestBlockEntity chest) {
            Player who = (Player) AskMobs.make(EntityType.PLAYER, 1, 1, 1);
            for (int n = 0; n < viewers; n++) chest.startOpen(who);
        }
        String rest = "live " + viewers + " " + tag;
        if (AskBlockWords.has(b, "getSignal"))
            Scene.question("block-getSignal/" + Scene.name(b), rest, AskBlockWords.sides(way -> s.getSignal(level, p, way)));
        if (AskBlockWords.has(b, "getDirectSignal"))
            Scene.question("block-getDirectSignal/" + Scene.name(b), rest, AskBlockWords.sides(way -> s.getDirectSignal(level, p, way)));
        if (s.hasAnalogOutputSignal())
            Scene.question("block-getAnalogOutputSignal/" + Scene.name(b), rest, AskBlockWords.unless("0", "" + s.getAnalogOutputSignal(level, p)));
        level.removeBlockEntity(p);
        AskMobs.clean();
    }
    static void each(Block b, List<String> tags) throws Exception {
        for (var s : AskBlockWords.states(b)) for (String tag : tags) ask(s, tag, 0);
    }
    public static void main(String[] args) throws Exception {
        Vanilla.boot(Files.createTempDirectory(Path.of(System.getProperty("java.io.tmpdir")), "world"));
        Scene.open("live-signals", args[0]);
        Scene.flat(3, 4);
        Scene.lights = false;
        AskMobs.level = AskItems.level = Scene.level;
        Watch.listen();
        for (Block b : BuiltInRegistries.BLOCK) {
            if (b instanceof ComparatorBlock || b instanceof CommandBlock || b instanceof SculkSensorBlock) {
                String key = b instanceof ComparatorBlock ? "OutputSignal" : b instanceof CommandBlock ? "SuccessCount" : "last_vibration_frequency";
                each(b, List.of(0, 1, 6, 15).stream().map(v -> "{" + key + ":" + v + "}").toList());
            }
            if (b instanceof TrappedChestBlock) for (int n : new int[] { 0, 1, 4, 16 }) ask(b.defaultBlockState(), "{}", n);
            if (b instanceof BrewingStandBlock) each(b, List.of("{Items:[{Slot:0b,id:\"potion\",count:1}]}", "{Items:[{Slot:3b,id:\"nether_wart\",count:64},{Slot:4b,id:\"blaze_powder\",count:26}]}"));
            if (b instanceof ChiseledBookShelfBlock) for (int i = -1; i < 6; i++) ask(b.defaultBlockState(), "{last_interacted_slot:" + i + "}", 0);
            if (b instanceof JukeboxBlock) for (var id : BuiltInRegistries.ITEM.keySet()) if (id.getPath().startsWith("music_disc_"))
                for (String end : List.of("", ",ticks_since_song_started:1L", ",ticks_since_song_started:99999L"))
                    ask(b.defaultBlockState().setValue(JukeboxBlock.HAS_RECORD, true), "{RecordItem:{id:\"" + id + "\",count:1}" + end + "}", 0);
        }
        Scene.close("live-signals");
        Runtime.getRuntime().halt(0);
    }
}
