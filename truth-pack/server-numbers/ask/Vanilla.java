import java.lang.reflect.Field;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.RegistryAccess;
import net.minecraft.gametest.framework.GameTestServer;
import net.minecraft.gametest.framework.TestFunction;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.packs.repository.PackRepository;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.world.level.storage.LevelStorageSource;

/** Vanilla 1.21.1's own server objects in a plain Java process: its registries, its data and a level to put blocks in.
 *  Nothing is played: no socket opens, nobody joins, and no tick runs but the ones a question asks for. */
final class Vanilla {
    /** The test server insists on a test; this one is never run. */
    static final TestFunction NOTHING = new TestFunction("none", "none", "none", 1, 0L, false, t -> {});
    static net.minecraft.server.MinecraftServer server;
    static ServerLevel level;
    static RegistryAccess.Frozen registries;

    static void boot(Path scratch) throws Exception {
        published();
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        Files.createDirectories(scratch);
        var access = LevelStorageSource.createDefault(scratch).validateAndCreateAccess("asked");
        server = Maker.make(access);
        level = server.overworld();
        registries = server.registryAccess();
    }

    /** In a class of its own, so that the test server is not loaded before it is changed. */
    private static final class Maker {
        static net.minecraft.server.MinecraftServer make(LevelStorageSource.LevelStorageAccess access) throws Exception {
            var made = GameTestServer.create(Thread.currentThread(), access, vanillaOnly(ServerPacksSource.createPackRepository(access)), List.of(NOTHING), new BlockPos(0, 100, 0));
            if (!made.initServer()) throw new IllegalStateException("vanilla's level was not made");
            return made;
        }
    }

    /** A server people play on is open to others and dedicated, and commands ask (a reload builds those of a dedicated one only then): the test server says no twice, and is made to say yes before it is loaded. */
    private static void published() throws Exception {
        byte[] now; try (var in = Vanilla.class.getResourceAsStream("/net/minecraft/gametest/framework/GameTestServer.class")) { now = in.readAllBytes(); }
        for (String says : List.of("isPublished", "isDedicatedServer")) yes(now, says);
        java.lang.invoke.MethodHandles.privateLookupIn(TestFunction.class, java.lang.invoke.MethodHandles.lookup()).defineClass(now);
    }

    /** Makes a method that is no more than `return false` say true. Read by hand, for the Java that `setup.sh` brings has no class file reader of its own yet. */
    private static void yes(byte[] file, String method) {
        var b = java.nio.ByteBuffer.wrap(file);
        b.position(8);
        var words = new HashMap<Integer, String>();
        for (int n = b.getShort() & 0xffff, i = 1; i < n; i++) switch (b.get()) {
            case 1 -> { var text = new byte[b.getShort() & 0xffff]; b.get(text); words.put(i, new String(text, java.nio.charset.StandardCharsets.UTF_8)); }
            case 3, 4, 9, 10, 11, 12, 17, 18 -> b.getInt();
            case 5, 6 -> { b.getLong(); i++; }
            case 7, 8, 16, 19, 20 -> b.getShort();
            case 15 -> { b.get(); b.getShort(); }
            default -> throw new IllegalStateException("no class file");
        }
        b.position(b.position() + 6);
        b.position(b.position() + 2 + 2 * (b.getShort(b.position()) & 0xffff));
        for (int part = 0; part < 2; part++) for (int n = b.getShort() & 0xffff; n > 0; n--) {
            b.getShort(); String name = words.get(b.getShort() & 0xffff); b.getShort();
            for (int m = b.getShort() & 0xffff; m > 0; m--) {
                boolean code = words.get(b.getShort() & 0xffff).equals("Code"); int length = b.getInt(), at = b.position();
                if (part == 1 && code && name.equals(method)) {
                    if (b.getInt(at + 4) != 2 || b.get(at + 8) != 3) throw new IllegalStateException(method + " says something else");
                    b.put(at + 8, (byte) 4);
                    return;
                }
                b.position(at + length);
            }
        }
        throw new IllegalStateException("no " + method);
    }

    /** The test server switches on every pack it is offered, those of the experiments too, which a world has off. */
    private static PackRepository vanillaOnly(PackRepository all) {
        all.reload();
        return new PackRepository(offer -> all.getAvailablePacks().stream().filter(p -> p.getId().equals("vanilla")).forEach(offer));
    }

    /** The nearest class from `c` up that has a method of this name of its own, or null at `stop`. */
    static Class<?> owner(Class<?> c, Class<?> stop, String method) {
        for (; c != null && c != stop; c = c.getSuperclass())
            for (var m : c.getDeclaredMethods()) if (m.getName().equals(method) && !m.isBridge() && !m.isSynthetic()) return c;
        return null;
    }

    static Object get(Class<?> owner, Object from, String name) {
        try { Field f = owner.getDeclaredField(name); f.setAccessible(true); return f.get(from); }
        catch (ReflectiveOperationException e) { throw new IllegalStateException(e); }
    }

    static void set(Class<?> owner, Object in, String name, Object value) {
        try { Field f = owner.getDeclaredField(name); f.setAccessible(true); f.set(in, value); }
        catch (ReflectiveOperationException e) { throw new IllegalStateException(e); }
    }
}
