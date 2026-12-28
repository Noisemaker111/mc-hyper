// Joins our server with Mojang's own network classes (connection, ciphers, packet codecs, Crypt) and a
// made-up session service in this process. No account, no Mojang service and no live server is touched.
// Usage: java -cp <server jar and libraries> VanillaJoin.java <mchyper-blood binary> <empty work dir>

import com.sun.net.httpserver.HttpServer;
import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.math.BigInteger;
import java.net.InetSocketAddress;
import java.net.URLDecoder;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.PublicKey;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;
import javax.crypto.SecretKey;
import net.minecraft.SharedConstants;
import net.minecraft.core.UUIDUtil;
import net.minecraft.network.Connection;
import net.minecraft.network.DisconnectionDetails;
import net.minecraft.network.PacketSendListener;
import net.minecraft.network.chat.contents.TranslatableContents;
import net.minecraft.network.protocol.configuration.ClientConfigurationPacketListener;
import net.minecraft.network.protocol.configuration.ConfigurationProtocols;
import net.minecraft.network.protocol.configuration.ServerboundFinishConfigurationPacket;
import net.minecraft.network.protocol.configuration.ServerboundSelectKnownPacks;
import net.minecraft.network.protocol.cookie.ServerboundCookieResponsePacket;
import net.minecraft.network.protocol.login.ClientLoginPacketListener;
import net.minecraft.network.protocol.login.ClientboundGameProfilePacket;
import net.minecraft.network.protocol.login.ClientboundHelloPacket;
import net.minecraft.network.protocol.login.ClientboundLoginCompressionPacket;
import net.minecraft.network.protocol.login.ClientboundLoginDisconnectPacket;
import net.minecraft.network.protocol.login.LoginProtocols;
import net.minecraft.network.protocol.login.ServerboundHelloPacket;
import net.minecraft.network.protocol.login.ServerboundKeyPacket;
import net.minecraft.network.protocol.login.ServerboundLoginAcknowledgedPacket;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.Bootstrap;
import net.minecraft.util.Crypt;

public class VanillaJoin {
    static final UUID ALEX = UUID.fromString("11111111-2222-3333-4444-555555555555");
    static final String SKIN = "bWFkZS11cCBza2lu";
    static final Map<String, Map<String, String>> asked = new ConcurrentHashMap<>();
    static int failed = 0;

    static void check(String what, boolean ok, Object got) {
        System.out.println((ok ? "ok    " : "FAIL  ") + what + (ok ? "" : ": " + got));
        if (!ok) failed++;
    }

    static HttpServer sessionService() throws Exception {
        HttpServer http = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        http.createContext("/session/minecraft/hasJoined", exchange -> {
            Map<String, String> query = new HashMap<>();
            for (String pair : exchange.getRequestURI().getRawQuery().split("&")) {
                String[] kv = pair.split("=", 2);
                query.put(kv[0], URLDecoder.decode(kv[1], StandardCharsets.UTF_8));
            }
            String name = query.get("username");
            asked.put(name, query);
            int status = 200;
            String body = "";
            UUID id = name.equals("Alex") ? ALEX : UUID.nameUUIDFromBytes(name.getBytes(StandardCharsets.UTF_8));
            if (name.equals("Unknown")) status = 204;
            else if (name.equals("Outage")) status = 500;
            else if (name.equals("Forbidden")) { status = 403; body = "{\"error\":\"ForbiddenOperationException\"}"; }
            else body = "{\"id\":\"" + id.toString().replace("-", "") + "\",\"name\":\"" + name
                + "\",\"properties\":[{\"name\":\"textures\",\"value\":\"" + SKIN + "\",\"signature\":\"c2lnbmVk\"}]}";
            byte[] bytes = body.getBytes(StandardCharsets.UTF_8);
            exchange.sendResponseHeaders(status, bytes.length == 0 ? -1 : bytes.length);
            try (OutputStream out = exchange.getResponseBody()) { out.write(bytes); }
        });
        http.start();
        return http;
    }

    /** What one client saw, in order, and what it did about it. */
    static final class Client {
        final LinkedBlockingQueue<String> seen = new LinkedBlockingQueue<>();
        final Connection connection;
        final String name;
        String hash, profile;
        boolean wrongChallenge, cookie;

        Client(int port, String name, boolean transfer) {
            this.name = name;
            connection = Connection.connectToServer(new InetSocketAddress("127.0.0.1", port), false, null);
            ClientLoginPacketListener login = listener(ClientLoginPacketListener.class, this::login);
            if (transfer) connection.initiateServerboundPlayConnection("127.0.0.1", port, LoginProtocols.SERVERBOUND, LoginProtocols.CLIENTBOUND, login, true);
            else connection.initiateServerboundPlayConnection("127.0.0.1", port, login);
            connection.send(new ServerboundHelloPacket(name, UUIDUtil.createOfflinePlayerUUID(name)));
        }

        <T> T listener(Class<T> type, java.util.function.BiConsumer<String, Object> packet) {
            InvocationHandler handler = (self, method, args) -> {
                String m = method.getName();
                if (m.equals("isAcceptingMessages")) return connection.isConnected();
                if (m.equals("onDisconnect")) { gone(((DisconnectionDetails) args[0]).reason()); return null; }
                if (method.isDefault()) return InvocationHandler.invokeDefault(self, method, args);
                if (m.equals("hashCode")) return System.identityHashCode(self);
                if (m.equals("equals")) return self == args[0];
                if (m.equals("toString")) return type.getSimpleName();
                if (m.startsWith("handle")) packet.accept(m.substring(6), args[0]);
                return null;
            };
            return type.cast(Proxy.newProxyInstance(type.getClassLoader(), new Class<?>[] {type}, handler));
        }

        void gone(net.minecraft.network.chat.Component reason) {
            if (reason.getContents() instanceof TranslatableContents t) {
                StringBuilder out = new StringBuilder("gone " + t.getKey());
                for (Object arg : t.getArgs()) out.append(" [").append(arg instanceof net.minecraft.network.chat.Component c ? c.getString() : arg).append(']');
                seen.add(out.toString());
            } else seen.add("gone " + reason.getString());
        }

        void login(String kind, Object packet) {
            try {
                if (packet instanceof ClientboundHelloPacket hello) {
                    PublicKey key = hello.getPublicKey();
                    SecretKey secret = Crypt.generateSecretKey();
                    hash = new BigInteger(Crypt.digestData(hello.getServerId(), key, secret)).toString(16);
                    seen.add("Hello " + hello.getServerId().length() + " " + key.getEncoded().length + " " + hello.getChallenge().length + " " + hello.shouldAuthenticate());
                    if (cookie) { connection.send(new ServerboundCookieResponsePacket(ResourceLocation.parse("made:up"), null)); return; }
                    byte[] challenge = hello.getChallenge();
                    if (wrongChallenge) challenge[0] ^= 1;
                    ServerboundKeyPacket answer = new ServerboundKeyPacket(secret, key, challenge);
                    var open = Crypt.getCipher(2, secret);
                    var seal = Crypt.getCipher(1, secret);
                    connection.send(answer, PacketSendListener.thenRun(() -> connection.setEncryptionKey(open, seal)));
                } else if (packet instanceof ClientboundLoginCompressionPacket compression) {
                    seen.add("Compression " + compression.getCompressionThreshold());
                    connection.setupCompression(compression.getCompressionThreshold(), true);
                } else if (packet instanceof ClientboundGameProfilePacket done) {
                    var p = done.gameProfile();
                    var textures = p.getProperties().get("textures").iterator();
                    var skin = textures.hasNext() ? textures.next() : null;
                    profile = p.getId() + " " + p.getName() + " " + (skin == null ? "no skin" : skin.value() + " " + skin.signature());
                    seen.add("GameProfile " + done.strictErrorHandling());
                    ClientConfigurationPacketListener config = listener(ClientConfigurationPacketListener.class, this::configuration);
                    connection.setupInboundProtocol(ConfigurationProtocols.CLIENTBOUND, config);
                    connection.send(ServerboundLoginAcknowledgedPacket.INSTANCE);
                    connection.setupOutboundProtocol(ConfigurationProtocols.SERVERBOUND);
                } else if (packet instanceof ClientboundLoginDisconnectPacket bye) {
                    gone(bye.getReason());
                    connection.disconnect(bye.getReason());
                } else seen.add(kind);
            } catch (Exception e) {
                seen.add("client error " + e);
            }
        }

        void configuration(String kind, Object packet) {
            if (kind.equals("SelectKnownPacks")) connection.send(new ServerboundSelectKnownPacks(List.of()));
            if (kind.equals("ConfigurationFinished")) {
                connection.send(ServerboundFinishConfigurationPacket.INSTANCE);
                seen.add("Finished");
            } else if (!kind.equals("RegistryData")) seen.add(kind);
        }

        /** Everything seen up to the first event that starts with `last`, or up to the disconnect. */
        List<String> until(String last) throws Exception {
            List<String> out = new ArrayList<>();
            while (true) {
                String next = seen.poll(20, TimeUnit.SECONDS);
                if (next == null) {
                    connection.tick();
                    connection.handleDisconnection();
                    next = seen.poll(1, TimeUnit.SECONDS);
                    if (next == null) { out.add("timed out"); return out; }
                }
                out.add(next);
                if (next.startsWith(last) || next.startsWith("gone")) return out;
            }
        }
    }

    static void refused(int port, String name, String reason) throws Exception {
        Client client = new Client(port, name, false);
        List<String> seen = client.until("gone");
        check(name + " is turned away with " + reason, seen.get(seen.size() - 1).startsWith("gone " + reason), seen);
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        HttpServer service = sessionService();
        Path dir = Path.of(args[1]).toAbsolutePath();
        UUID banned = UUID.nameUUIDFromBytes("Banned".getBytes(StandardCharsets.UTF_8));
        Files.writeString(dir.resolve("server.properties"), "online-mode=true\nserver-port=0\nwhite-list=true\nnetwork-compression-threshold=64\nview-distance=2\nlevel-type=minecraft:flat\n");
        Files.writeString(dir.resolve("eula.txt"), "eula=true\n");
        StringBuilder listed = new StringBuilder("[{\"uuid\":\"" + ALEX + "\",\"name\":\"Alex\"}");
        for (String name : new String[] {"Banned", "Unknown"})
            listed.append(",{\"uuid\":\"").append(UUID.nameUUIDFromBytes(name.getBytes(StandardCharsets.UTF_8))).append("\",\"name\":\"").append(name).append("\"}");
        Files.writeString(dir.resolve("whitelist.json"), listed + "]");
        Files.writeString(dir.resolve("banned-players.json"), "[{\"uuid\":\"" + banned + "\",\"name\":\"Banned\",\"reason\":\"griefing\",\"expires\":\"2099-03-04 05:06:07 +0100\"}]");

        Process server = new ProcessBuilder(args[0], "--pack", dir.toString(), "--port", "0",
            "--session-host", "http://127.0.0.1:" + service.getAddress().getPort()).redirectErrorStream(true).start();
        try {
            BufferedReader log = new BufferedReader(new InputStreamReader(server.getInputStream()));
            int port = -1;
            for (String line; port < 0 && (line = log.readLine()) != null;) {
                if (line.startsWith("READY ")) port = Integer.parseInt(line.replaceAll(".* port=(\\d+) .*", "$1"));
                else System.out.println("      server: " + line);
            }
            if (port < 0) throw new IllegalStateException("the server did not start");
            Thread drain = new Thread(() -> log.lines().forEach(line -> System.out.println("      server: " + line)));
            drain.setDaemon(true);
            drain.start();

            Client alex = new Client(port, "Alex", false);
            List<String> order = alex.until("Finished");
            List<String> wanted = List.of("Hello 0 162 4 true", "Compression 64", "GameProfile true");
            check("packet order: key request, compression, profile", order.size() > 3 && order.subList(0, 3).equals(wanted), order);
            check("configuration runs enciphered and compressed to its end", order.get(order.size() - 1).equals("Finished"), order);
            check("the server's hash is the one Crypt.digestData makes", asked.containsKey("Alex") && asked.get("Alex").get("serverId").equals(alex.hash), asked.get("Alex") + " / " + alex.hash);
            check("the player's address is not sent", asked.containsKey("Alex") && !asked.get("Alex").containsKey("ip"), asked.get("Alex"));
            check("the profile and signed skin are the session service's", (ALEX + " Alex " + SKIN + " c2lnbmVk").equals(alex.profile), alex.profile);
            alex.connection.disconnect(net.minecraft.network.chat.Component.literal("done"));

            refused(port, "Unknown", "multiplayer.disconnect.unverified_username");
            refused(port, "Forbidden", "multiplayer.disconnect.unverified_username");
            refused(port, "Outage", "multiplayer.disconnect.authservers_down");
            refused(port, "Stranger", "multiplayer.disconnect.not_whitelisted");
            refused(port, "Banned", "multiplayer.disconnect.banned.reason [griefing]");

            Client bent = new Client(port, "Bent", false);
            bent.wrongChallenge = true;
            List<String> fault = bent.until("gone");
            // The server has not turned its ciphers on, so this reason arrives as the client's cipher garbles it.
            check("a wrong challenge ends the connection", fault.get(fault.size() - 1).startsWith("gone") && !asked.containsKey("Bent"), fault);

            Client crumb = new Client(port, "Crumb", false);
            crumb.cookie = true;
            List<String> unasked = crumb.until("gone");
            check("an unasked cookie is refused", unasked.get(unasked.size() - 1).equals("gone multiplayer.disconnect.unexpected_query_response"), unasked);

            Client moved = new Client(port, "Alex", true);
            List<String> transfer = moved.until("gone");
            check("a transfer is refused without accepts-transfers", transfer.get(transfer.size() - 1).equals("gone multiplayer.disconnect.transfers_disabled"), transfer);
        } finally {
            server.destroy();
            server.waitFor(10, TimeUnit.SECONDS);
            service.stop(0);
        }
        System.out.println(failed == 0 ? "vanilla's client signed in" : failed + " checks failed");
        System.exit(failed == 0 ? 0 : 1);
    }
}
