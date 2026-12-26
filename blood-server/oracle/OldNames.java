// What the game's own upgrader makes of an item (by name and damage) and of a mob's name, as releases before 1.13
// wrote them. Run by old-names.ts against the 1.21.1 jar. Input lines are `item <name>` or `entity <id>`; output is
// `item <name> <damage> <1.21.1 name>` and `entity <id> <1.21.1 name>`.
import com.mojang.datafixers.DSL;
import com.mojang.serialization.Dynamic;
import java.nio.file.*;
import net.minecraft.SharedConstants;
import net.minecraft.nbt.*;
import net.minecraft.server.Bootstrap;
import net.minecraft.util.datafix.DataFixers;
import net.minecraft.util.datafix.fixes.References;

public class OldNames {
    static CompoundTag fixed(DSL.TypeReference kind, CompoundTag was) {
        return (CompoundTag) DataFixers.getDataFixer().update(kind, new Dynamic<Tag>(NbtOps.INSTANCE, was), 99, 3955).getValue();
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        for (String line : Files.readAllLines(Path.of(args[0]))) {
            String[] w = line.split(" ");
            if (w[0].equals("item")) {
                for (int damage = 0; damage < (w[1].equals("spawn_egg") ? 256 : 16); damage++) {
                    var tag = new CompoundTag();
                    tag.putString("id", "minecraft:" + w[1]);
                    tag.putByte("Count", (byte) 1);
                    tag.putShort("Damage", (short) damage);
                    try {
                        System.out.println("item " + w[1] + " " + damage + " " + fixed(References.ITEM_STACK, tag).getString("id").substring(10));
                    } catch (Exception e) {
                        System.out.println("failed " + w[1] + " " + damage + " " + e.getMessage());
                    }
                }
            } else {
                var tag = new CompoundTag();
                tag.putString("id", w[1]);
                System.out.println("entity " + w[1] + " " + fixed(References.ENTITY, tag).getString("id").replace("minecraft:", ""));
            }
        }
    }
}
