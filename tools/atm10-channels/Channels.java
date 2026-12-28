package atm10channels;

import java.util.Map;
import net.neoforged.fml.common.Mod;
import net.neoforged.neoforge.common.NeoForge;
import net.neoforged.neoforge.event.server.ServerAboutToStartEvent;

/**
 * Says every packet channel the pack's mods registered, for tools/atm10.ts: a real client has the same mods and so
 * declares them, the protocol bot has none and is told. NeoForge tells a client only the channels it must have.
 */
@Mod("atm10channels")
public class Channels {
    public Channels() {
        NeoForge.EVENT_BUS.addListener(ServerAboutToStartEvent.class, event -> {
            try {
                var registered = Class.forName("net.neoforged.neoforge.network.registration.NetworkRegistry").getDeclaredField("PAYLOAD_REGISTRATIONS");
                registered.setAccessible(true);
                var said = new StringBuilder("MHCHANNELS");
                for (Object byId : ((Map<?, ?>) registered.get(null)).values()) for (Object id : ((Map<?, ?>) byId).keySet()) said.append(' ').append(id);
                System.out.println(said);
            } catch (ReflectiveOperationException e) {
                throw new AssertionError(e);
            }
        });
    }
}
