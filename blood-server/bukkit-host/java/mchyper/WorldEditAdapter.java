package mchyper;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInput;
import java.io.DataInputStream;
import java.io.DataOutput;
import java.io.DataOutputStream;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.OptionalInt;
import java.util.Set;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.util.StringRepresentable;
import net.minecraft.world.level.block.state.properties.BooleanProperty;
import net.minecraft.world.level.block.state.properties.DirectionProperty;
import net.minecraft.world.level.block.state.properties.IntegerProperty;
import net.minecraft.world.level.block.state.properties.Property;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.World;
import org.bukkit.block.Block;
import org.bukkit.block.data.BlockData;
import org.bukkit.inventory.ItemStack;
import org.objectweb.asm.ClassReader;
import org.objectweb.asm.ClassVisitor;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.MethodVisitor;
import org.objectweb.asm.Opcodes;

/**
 * WorldEdit's adapter for this server. WorldEdit's own adapters reach into Minecraft's server classes, which
 * are not what runs here; this one reads and writes blocks through Bukkit and block entities (chest contents,
 * sign text) through the server, so copies, pastes and sets keep them. Everything of WorldEdit's is reached
 * through its own class loader.
 */
public final class WorldEditAdapter implements InvocationHandler {
    private final ClassLoader loader;

    private WorldEditAdapter(ClassLoader loader) { this.loader = loader; }

    private static final String LOADER = "com/sk89q/worldedit/bukkit/adapter/BukkitImplLoader";
    private static final String API = "com/sk89q/worldedit/bukkit/adapter/BukkitImplAdapter";

    /**
     * Points {@code WorldEditPlugin}'s one search for an adapter at {@link #load}. It has to be in place then:
     * WorldEdit builds its block states from the adapter right after.
     */
    static byte[] hook(byte[] plugin) {
        ClassReader in = new ClassReader(plugin);
        // One reference in and one out either way, so the frames stand.
        ClassWriter out = new ClassWriter(in, 0);
        in.accept(new ClassVisitor(Opcodes.ASM9, out) {
            @Override public MethodVisitor visitMethod(int access, String name, String descriptor, String signature, String[] thrown) {
                return new MethodVisitor(Opcodes.ASM9, super.visitMethod(access, name, descriptor, signature, thrown)) {
                    @Override public void visitMethodInsn(int opcode, String owner, String called, String type, boolean itf) {
                        if (owner.equals(LOADER) && called.equals("loadAdapter")) {
                            super.visitMethodInsn(Opcodes.INVOKESTATIC, "mchyper/WorldEditAdapter", "load",
                                    "(Ljava/lang/Object;)Ljava/lang/Object;", false);
                            super.visitTypeInsn(Opcodes.CHECKCAST, API);
                        } else {
                            super.visitMethodInsn(opcode, owner, called, type, itf);
                        }
                    }
                };
            }
        }, 0);
        return out.toByteArray();
    }

    /** What WorldEdit gets instead of one of its own adapters; {@code search} is its adapter loader. */
    public static Object load(Object search) throws ReflectiveOperationException {
        ClassLoader loader = search.getClass().getClassLoader();
        return Proxy.newProxyInstance(loader, new Class<?>[] {loader.loadClass(API.replace('/', '.'))}, new WorldEditAdapter(loader));
    }

    public Object invoke(Object self, Method method, Object[] args) throws Throwable {
        if (method.getDeclaringClass() == Object.class) {
            return switch (method.getName()) {
                case "equals" -> self == args[0];
                case "hashCode" -> System.identityHashCode(self);
                default -> "MC Hyper's WorldEdit adapter";
            };
        }
        try {
            return switch (method.getName()) {
                case "getBlock" -> state(block((Location) args[0]));
                case "getFullBlock" -> full((Location) args[0]);
                case "createWorldNativeAccess" -> access((World) args[0]);
                case "getSupportedSideEffects" -> Set.of();
                case "getInternalBlockStateId" -> OptionalInt.empty();
                case "getProperties" -> properties(args[0]);
                case "getRichBlockName" -> bundled("BundledBlockRegistry", "getRichName", method, args);
                case "getRichItemName" -> bundled("BundledItemRegistry", "getRichName", method, args);
                case "adapt" -> args[0] instanceof ItemStack stack ? fromBukkit(stack) : toBukkit(args[0]);
                case "clearContainerBlockContents" -> clear((World) args[0], args[1]);
                case "canPlaceAt" -> true;
                // Entities are not copied, and there is no client-side preview to fake.
                case "getDataFixer", "getEntity", "createEntity", "sendFakeNBT", "sendFakeOP" -> null;
                default -> {
                    if (method.isDefault()) yield InvocationHandler.invokeDefault(self, method, args);
                    throw Log.missing("WorldEdit's adapter " + method.getName());
                }
            };
        } catch (InvocationTargetException failed) {
            throw failed.getCause();
        }
    }

    private static Block block(Location at) { return at.getWorld().getBlockAt(at.getBlockX(), at.getBlockY(), at.getBlockZ()); }

    private Object state(Block block) throws ReflectiveOperationException {
        return loader.loadClass("com.sk89q.worldedit.bukkit.BukkitAdapter").getMethod("adapt", BlockData.class)
                .invoke(null, block.getBlockData());
    }

    private Object full(Location at) throws Exception {
        Object state = state(block(at));
        byte[] saved = read(at.getWorld(), at.getBlockX(), at.getBlockY(), at.getBlockZ());
        Class<?> reference = loader.loadClass("com.sk89q.worldedit.util.concurrency.LazyReference");
        if (saved.length == 0) return state.getClass().getMethod("toBaseBlock").invoke(state);
        Class<?> io = loader.loadClass("org.enginehub.linbus.stream.LinBinaryIO");
        Class<?> function = loader.loadClass("org.enginehub.linbus.common.IOFunction");
        Class<?> root = loader.loadClass("org.enginehub.linbus.tree.LinRootEntry");
        Object readFrom = Proxy.newProxyInstance(loader, new Class<?>[] {function}, (self, method, args) ->
                method.getName().equals("apply")
                        ? root.getMethod("readFrom", loader.loadClass("org.enginehub.linbus.stream.LinStream")).invoke(null, args[0])
                        : InvocationHandler.invokeDefault(self, method, args));
        Object entry = io.getMethod("readUsing", DataInput.class, function)
                .invoke(null, new DataInputStream(new ByteArrayInputStream(saved)), readFrom);
        Object compound = root.getMethod("value").invoke(entry);
        return state.getClass().getMethod("toBaseBlock", reference)
                .invoke(state, reference.getMethod("computed", Object.class).invoke(null, compound));
    }

    private Object access(World world) throws ReflectiveOperationException {
        Class<?> api = loader.loadClass("com.sk89q.worldedit.internal.wna.WorldNativeAccess");
        return Proxy.newProxyInstance(loader, new Class<?>[] {api}, (self, method, args) -> {
            if (method.getDeclaringClass() == Object.class) return method.getName().equals("equals") ? self == args[0] : 0;
            // Only `setBlock` matters: the server does its own lighting, updates and neighbours.
            return switch (method.getName()) {
                case "setBlock" -> set(world, args[0], args[1]);
                case "applySideEffects", "setCurrentSideEffectSet", "updateBlock", "markAndNotifyBlock" -> null;
                default -> throw Log.missing("WorldEdit's world access " + method.getName());
            };
        });
    }

    private boolean set(World world, Object position, Object holder) throws Exception {
        int x = coordinate(position, "x"), y = coordinate(position, "y"), z = coordinate(position, "z");
        Class<?> held = loader.loadClass("com.sk89q.worldedit.world.block.BlockStateHolder");
        BlockData data = (BlockData) loader.loadClass("com.sk89q.worldedit.bukkit.BukkitAdapter")
                .getMethod("adapt", held).invoke(null, holder);
        world.getBlockAt(x, y, z).setBlockData(data, false);
        Object full = held.getMethod("toBaseBlock").invoke(holder);
        Object compound = full.getClass().getMethod("getNbt").invoke(full);
        if (compound != null) {
            Class<?> tag = loader.loadClass("org.enginehub.linbus.tree.LinCompoundTag");
            Object entry = loader.loadClass("org.enginehub.linbus.tree.LinRootEntry").getConstructor(String.class, tag)
                    .newInstance("", compound);
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            loader.loadClass("org.enginehub.linbus.stream.LinBinaryIO")
                    .getMethod("write", DataOutput.class, loader.loadClass("org.enginehub.linbus.stream.LinStreamable"))
                    .invoke(null, new DataOutputStream(out), entry);
            write(world, x, y, z, java.util.HexFormat.of().formatHex(out.toByteArray()));
        }
        return true;
    }

    private static int coordinate(Object position, String axis) throws ReflectiveOperationException {
        return (int) position.getClass().getMethod(axis).invoke(position);
    }

    private boolean clear(World world, Object position) throws ReflectiveOperationException {
        write(world, coordinate(position, "x"), coordinate(position, "y"), coordinate(position, "z"), "-");
        return true;
    }

    /** A block's state properties as the game's registry has them, in WorldEdit's types. */
    private Map<String, Object> properties(Object blockType) throws ReflectiveOperationException {
        String id = (String) blockType.getClass().getMethod("id").invoke(blockType);
        Map<String, Object> found = new LinkedHashMap<>();
        for (Property<?> property : BuiltInRegistries.BLOCK.get(ResourceLocation.parse(id)).getStateDefinition().getProperties()) {
            String kind = property instanceof BooleanProperty ? "BooleanProperty" : property instanceof IntegerProperty ? "IntegerProperty"
                    : property instanceof DirectionProperty ? "DirectionalProperty" : "EnumProperty";
            List<Object> values = new ArrayList<>();
            for (Object value : property.getPossibleValues()) {
                if (value instanceof Boolean || value instanceof Integer) {
                    values.add(value);
                } else {
                    String name = ((StringRepresentable) value).getSerializedName();
                    values.add(value instanceof net.minecraft.core.Direction
                            ? loader.loadClass("com.sk89q.worldedit.util.Direction").getMethod("valueOf", String.class)
                                    .invoke(null, name.toUpperCase(Locale.ROOT))
                            : name);
                }
            }
            found.put(property.getName(), loader.loadClass("com.sk89q.worldedit.registry.state." + kind)
                    .getConstructor(String.class, List.class).newInstance(property.getName(), values));
        }
        return found;
    }

    /** WorldEdit's bundled data answers what its adapters would read from the server's registries. */
    private Object bundled(String registry, String name, Method asked, Object[] args) throws ReflectiveOperationException {
        Class<?> type = loader.loadClass("com.sk89q.worldedit.world.registry." + registry);
        Object bundled = type.getConstructor().newInstance();
        return type.getMethod(name, asked.getParameterTypes()).invoke(bundled, args);
    }

    private Object fromBukkit(ItemStack stack) throws ReflectiveOperationException {
        Object type = loader.loadClass("com.sk89q.worldedit.bukkit.BukkitAdapter").getMethod("asItemType", Material.class)
                .invoke(null, stack.getType());
        return loader.loadClass("com.sk89q.worldedit.blocks.BaseItemStack")
                .getConstructor(loader.loadClass("com.sk89q.worldedit.world.item.ItemType"), int.class)
                .newInstance(type, stack.getAmount());
    }

    private ItemStack toBukkit(Object item) throws ReflectiveOperationException {
        Object type = item.getClass().getMethod("getType").invoke(item);
        String id = (String) type.getClass().getMethod("id").invoke(type);
        return new ItemStack(Material.matchMaterial(id), (int) item.getClass().getMethod("getAmount").invoke(item));
    }

    /** The block entity at a block, as binary NBT; empty when there is none. */
    private static byte[] read(World world, int x, int y, int z) {
        int dim = ((WorldBase) world).dim;
        byte[] bytes = new byte[(int) Bridge.ask(Bridge.BLOCK_ENTITY, dim * 2, x, y, z, 0)];
        for (int at = 0; at < bytes.length; at += 7) {
            long chunk = Bridge.ask(Bridge.BLOCK_ENTITY, dim * 2 + 1, x, y, z, at);
            for (int i = 0; i < 7 && at + i < bytes.length; i++) bytes[at + i] = (byte) (chunk >>> (8 * (6 - i)));
        }
        return bytes;
    }

    /** Puts a saved block entity at a block, or with {@code -} empties the one there. */
    private static void write(World world, int x, int y, int z, String nbt) {
        Menus.world("be " + ((WorldBase) world).dim + " " + x + " " + y + " " + z + " " + nbt);
        Bridge.ask(Bridge.ACT, 0, 0, 0, 0, 0);
    }
}
