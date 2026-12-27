import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.stream.Collectors;

/**
 * Writes the concrete {@code Host*} classes: every abstract API method the hand-written
 * {@code *Base} class leaves open either throws by name or forwards to a field.
 * Run by {@code generate.ts}.
 */
public final class Stubs {
    public static void main(String[] args) throws Exception {
        Path out = Path.of(args[0]);
        // Libraries read the CraftBukkit package and version out of the server class's name, so it
        // carries CraftServer's.
        write(out, "org.bukkit.craftbukkit.CraftServer", "ServerBase", "java.io.File pluginsDir", "pluginsDir", "Server", null);
        write(out, "org.bukkit.craftbukkit.CraftWorld", "WorldBase", "int dim, String name, long seed, java.io.File folder",
                "dim, name, seed, folder", "World", null);
        write(out, "org.bukkit.craftbukkit.block.CraftBlock", "BlockBase", "mchyper.WorldBase world, int x, int y, int z",
                "world, x, y, z", "Block", null);
        write(out, "org.bukkit.craftbukkit.block.CraftBlockState", "StateBase", "mchyper.BlockBase block, Integer state",
                "block, state", "BlockState", null);
        write(out, "org.bukkit.craftbukkit.block.data.CraftBlockData", "DataBase", "Integer state", "state", "BlockData", null);
        write(out, "org.bukkit.craftbukkit.CraftChunk", "ChunkBase", "mchyper.WorldBase world, int x, int z", "world, x, z", "Chunk", null);
        write(out, "org.bukkit.craftbukkit.CraftWorldBorder", "BorderBase", "org.bukkit.World world", "world", "WorldBorder", null);
        write(out, "org.bukkit.craftbukkit.entity.CraftPlayer", "org.bukkit.craftbukkit.entity.CraftHumanEntity", "String name, java.util.UUID id, Integer entity",
                "name, id, entity", "Player", null);
        write(out, "HostArrow", "ArrowBase", "org.bukkit.entity.Player shooter, org.bukkit.Location at", "shooter, at", "Arrow", null);
        write(out, "HostConsole", "ConsoleBase", "", "", "ConsoleCommandSender", null);
        write(out, "HostOfflinePlayer", "OfflineBase", "java.util.UUID id, String name", "id, name", "OfflinePlayer", null);
        write(out, "HostScheduler", "SchedulerBase", "", "", "BukkitScheduler", null);
        write(out, "HostUnsafe", "UnsafeBase", "", "", "UnsafeValues", "org.bukkit.craftbukkit.util.CraftMagicNumbers.INSTANCE");
        write(out, "HostPluginManager", "PluginManagerBase",
                "org.bukkit.Server server, org.bukkit.command.CommandMap commands, org.bukkit.plugin.SimplePluginManager bukkit", "server, commands, bukkit", "PluginManager", "real");
    }

    static void write(Path out, String name, String base, String params, String pass, String api, String forward) throws Exception {
        Class<?> parent = Class.forName(base.contains(".") ? base : "mchyper." + base);
        Map<String, Method> open = new LinkedHashMap<>();
        List<Method> methods = new ArrayList<>(List.of(parent.getMethods()));
        methods.sort(Comparator.comparing(Method::toString));
        for (Method m : methods) {
            if (!Modifier.isAbstract(m.getModifiers())) continue;
            String key = m.getName() + "(" + params(m) + ")";
            Method seen = open.get(key);
            // Covariant redeclarations: override with the narrowest return type.
            if (seen == null || seen.getReturnType().isAssignableFrom(m.getReturnType())) open.put(key, m);
        }
        String pkg = name.contains(".") ? name.substring(0, name.lastIndexOf('.')) : "mchyper";
        String simple = name.substring(name.lastIndexOf('.') + 1);
        StringBuilder src = new StringBuilder("package " + pkg + ";\n\n@SuppressWarnings(\"all\")\npublic class " + simple + " extends " + parent.getCanonicalName()
                // Paper asks a block data for its first own interface, to know its Bukkit type.
                + (name.equals("org.bukkit.craftbukkit.block.data.CraftBlockData") ? " implements org.bukkit.block.data.BlockData" : "") + " {\n");
        src.append("    public ").append(simple).append('(').append(params).append(") { super(").append(pass).append("); }\n");
        // Plugins look methods up with `getDeclaredMethod` on the implementation, which CraftBukkit's classes
        // declare themselves, so the ones written in the base are redeclared here.
        Map<String, Method> own = new LinkedHashMap<>();
        for (Method m : methods) {
            if (m.getDeclaringClass() != parent || m.isBridge() || Modifier.isAbstract(m.getModifiers())
                    || Modifier.isStatic(m.getModifiers()) || Modifier.isFinal(m.getModifiers())) continue;
            own.put(m.getName() + "(" + params(m) + ")", m);
        }
        for (Method m : own.values()) open.putIfAbsent(m.getName() + "(" + params(m) + ")", m);
        for (Method m : open.values()) {
            Class<?>[] types = m.getParameterTypes();
            StringBuilder decl = new StringBuilder();
            StringBuilder use = new StringBuilder();
            for (int i = 0; i < types.length; i++) {
                if (i > 0) { decl.append(", "); use.append(", "); }
                decl.append(types[i].getCanonicalName()).append(" p").append(i);
                use.append('(').append(types[i].getCanonicalName()).append(") p").append(i);
            }
            src.append("    public ").append(m.getReturnType().getCanonicalName()).append(' ').append(m.getName()).append('(').append(decl).append(')');
            Class<?>[] thrown = m.getExceptionTypes();
            for (int i = 0; i < thrown.length; i++) src.append(i == 0 ? " throws " : ", ").append(thrown[i].getCanonicalName());
            src.append(" { ");
            if (!Modifier.isAbstract(m.getModifiers())) {
                if (m.getReturnType() != void.class) src.append("return ");
                src.append("super.").append(m.getName()).append('(').append(use).append(");");
            } else if (forward == null) {
                src.append("throw mchyper.Log.missing(\"").append(api).append('.').append(m.getName()).append("\");");
            } else {
                if (m.getReturnType() != void.class) src.append("return ");
                src.append(forward).append('.').append(m.getName()).append('(').append(use).append(");");
            }
            src.append(" }\n");
        }
        src.append(extras(name));
        src.append("}\n");
        Files.writeString(out.resolve(simple + ".java"), src.toString());
    }

    /**
     * The members Minecraft's and CraftBukkit's own classes link against by signature, which name the generated
     * class itself and so cannot be written in a base.
     */
    static String extras(String name) {
        String state = "net.minecraft.world.level.block.state.BlockState";
        String id = "net.minecraft.world.level.block.Block.getId(";
        return switch (name) {
            case "org.bukkit.craftbukkit.block.data.CraftBlockData" -> """
                    public static CraftBlockData fromData(STATE data) { return (CraftBlockData) mchyper.Blocks.data(IDdata)); }
                    public static CraftBlockData createData(STATE data) { return fromData(data); }
                    public static CraftBlockData newData(org.bukkit.block.BlockType type, String data) {
                        return (CraftBlockData) org.bukkit.Bukkit.createBlockData(data == null ? type.getKey().toString()
                                : data.startsWith("[") ? type.getKey() + data : data);
                    }
                    public STATE getState() { return net.minecraft.world.level.block.Block.stateById(getStateId()); }
                    """.replace("STATE", state).replace("ID", id);
            case "org.bukkit.craftbukkit.block.CraftBlockState" -> """
                    public CraftBlockState(org.bukkit.World world, net.minecraft.core.BlockPos at, STATE data) {
                        // Item metadata makes states that stand nowhere.
                        super(world == null ? null : (mchyper.BlockBase) world.getBlockAt(at.getX(), at.getY(), at.getZ()), IDdata));
                        if (world == null) unplaced(at.getX(), at.getY(), at.getZ());
                    }
                    public net.minecraft.core.BlockPos getPosition() { return new net.minecraft.core.BlockPos(getX(), getY(), getZ()); }
                    public STATE getHandle() { return net.minecraft.world.level.block.Block.stateById(getStateId()); }
                    // The fields CraftBukkit's block entity states read.
                    protected STATE data;
                    protected org.bukkit.craftbukkit.CraftWorld world;
                    { changed(); }
                    @Override protected void changed() {
                        if (!mchyper.Game.booted) return;
                        data = net.minecraft.world.level.block.Block.stateById(getStateId());
                        world = getBlock() == null ? null : (org.bukkit.craftbukkit.CraftWorld) getBlock().getWorld();
                    }
                    // No Minecraft level stands behind a world here; block entity states then use the server's registries.
                    public net.minecraft.world.level.LevelAccessor getWorldHandle() { return null; }
                    """.replace("STATE", state).replace("ID", id);
            // Plugins read the command map out of the server class itself.
            case "org.bukkit.craftbukkit.CraftWorld" -> "    public net.minecraft.server.level.ServerLevel getHandle() { return mchyper.HostLevel.of(this); }\n";
            case "org.bukkit.craftbukkit.block.CraftBlock" -> """
                    public org.bukkit.craftbukkit.CraftWorld getCraftWorld() { return (org.bukkit.craftbukkit.CraftWorld) getWorld(); }
                    public net.minecraft.core.BlockPos getPosition() { return new net.minecraft.core.BlockPos(getX(), getY(), getZ()); }
                    """;
            // Plugins send packets through the handle's connection.
            case "org.bukkit.craftbukkit.entity.CraftPlayer" -> "    public net.minecraft.server.level.ServerPlayer getHandle() { return mchyper.HostPlayer.of(this); }\n";
            case "org.bukkit.craftbukkit.CraftServer" -> "    public org.bukkit.command.SimpleCommandMap commandMap;\n";
            default -> "";
        };
    }

    static String params(Method m) {
        return java.util.Arrays.stream(m.getParameterTypes()).map(Class::getName).collect(Collectors.joining(","));
    }
}
