// Reads every packet a headless run sent and received with the stock server jar's own codecs, so a
// layout taken from anywhere else is judged by the game. Lines of the dump are
// `<state> <c|s> <hex of id and body>`; `c` went to the client. A packet fails when its codec
// throws or leaves bytes over. Java 25, stock 26.x jars (unobfuscated). Run by oracle/check.ts.
import io.netty.buffer.ByteBufUtil;
import io.netty.buffer.Unpooled;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeSet;
import net.minecraft.SharedConstants;
import net.minecraft.core.Registry;
import net.minecraft.core.component.DataComponentInitializers;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.ProtocolInfo;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.configuration.ConfigurationProtocols;
import net.minecraft.network.protocol.game.GameProtocols;
import net.minecraft.network.protocol.login.LoginProtocols;
import net.minecraft.resources.RegistryDataLoader;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.packs.PackResources;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.tags.TagLoader;

public class Decode {
    @SuppressWarnings({"unchecked", "rawtypes"})
    public static void main(String[] args) throws Exception {
        // Bootstrap routes System.out through the game's logger; keep the real one.
        var out = System.out;
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        RegistryAccess.Frozen builtIn = RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY);
        // As the server loads them: the vanilla pack's tags first, then its registries, then each
        // item's default components.
        Object pack = ServerPacksSource.createVanillaPackSource();
        // Since 26.3 the vanilla pack is not itself a PackResources.
        PackResources full = pack instanceof PackResources one ? one
            : (PackResources) pack.getClass().getMethod("fullResources").invoke(pack);
        var resources = new MultiPackResourceManager(PackType.SERVER_DATA, List.of(full));
        var tags = TagLoader.loadTagsForExistingRegistries(resources, builtIn);
        var lookups = TagLoader.buildUpdatedLookups(builtIn, tags);
        // The list of data-pack registries was renamed in 26.3.
        List<RegistryDataLoader.RegistryData<?>> worldRegistries = null;
        for (var field : RegistryDataLoader.class.getFields()) {
            if (field.getName().equals("WORLD_REGISTRIES") || field.getName().equals("WORLDGEN_REGISTRIES"))
                worldRegistries = (List<RegistryDataLoader.RegistryData<?>>) field.get(null);
        }
        var world = RegistryDataLoader.load(resources, lookups, worldRegistries, Runnable::run).join();
        List<Registry<?>> all = new ArrayList<>();
        builtIn.registries().forEach(e -> all.add(e.value()));
        world.registries().forEach(e -> all.add(e.value()));
        var access = new RegistryAccess.ImmutableRegistryAccess(all).freeze();
        tags.forEach(Registry.PendingTags::apply);
        BuiltInRegistries.DATA_COMPONENT_INITIALIZERS.build(access).forEach(DataComponentInitializers.PendingComponents::apply);
        var decorator = RegistryFriendlyByteBuf.decorator(access);

        Map<String, StreamCodec> codecs = new LinkedHashMap<>();
        codecs.put("login c", LoginProtocols.CLIENTBOUND.codec());
        codecs.put("login s", LoginProtocols.SERVERBOUND.codec());
        codecs.put("configuration c", ConfigurationProtocols.CLIENTBOUND.codec());
        codecs.put("configuration s", ConfigurationProtocols.SERVERBOUND.codec());
        codecs.put("play c", GameProtocols.CLIENTBOUND_TEMPLATE.bind(decorator).codec());
        // A creative client may send any item; that is what the headless ones are.
        var context = (GameProtocols.Context) Proxy.newProxyInstance(Decode.class.getClassLoader(),
            new Class<?>[] { GameProtocols.Context.class }, (proxy, method, arguments) -> true);
        codecs.put("play s", GameProtocols.SERVERBOUND_TEMPLATE.bind(decorator, context).codec());

        Map<String, String> failures = new LinkedHashMap<>();
        TreeSet<String> read = new TreeSet<>();
        int packets = 0;
        for (String line : Files.readAllLines(Path.of(args[0]))) {
            String[] f = line.split(" ");
            StreamCodec codec = codecs.get(f[0] + " " + f[1]);
            if (codec == null) continue; // handshaking
            byte[] body = ByteBufUtil.decodeHexDump(f[2]);
            var buffer = decorator.apply(Unpooled.wrappedBuffer(body));
            packets++;
            String id = f[0] + "/" + f[1] + " id " + (body[0] & 0xff);
            try {
                Object in = f[0].equals("play") ? buffer : new net.minecraft.network.FriendlyByteBuf(Unpooled.wrappedBuffer(body));
                Object packet = codec.decode(in);
                int left = ((io.netty.buffer.ByteBuf) in).readableBytes();
                String name = packet.getClass().getSimpleName();
                read.add(f[0] + "/" + f[1] + " " + name);
                if (left != 0) failures.putIfAbsent(id, name + ": " + left + " bytes left of " + body.length + " " + f[2]);
            } catch (Throwable e) {
                Throwable root = e;
                while (root.getCause() != null) root = root.getCause();
                failures.putIfAbsent(id, e.getMessage() + " <- " + root + " " + f[2].substring(0, Math.min(200, f[2].length())));
            }
        }
        out.println(packets + " packets, " + read.size() + " kinds, " + failures.size() + " kinds failing");
        failures.forEach((id, why) -> out.println("FAIL " + id + ": " + why));
        if (args.length > 1) Files.write(Path.of(args[1]), read);
        System.exit(failures.isEmpty() ? 0 : 1);
    }
}
