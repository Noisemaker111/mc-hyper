package mchyper;

import java.util.UUID;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.Server;
import org.bukkit.command.ConsoleCommandSender;
import org.bukkit.craftbukkit.command.ServerCommandSender;

/**
 * The server console as a command sender: an operator. Its permissions are CraftBukkit's own
 * {@code ServerCommandSender}, whose {@code perm} permission plugins replace with theirs.
 */
public abstract class ConsoleBase extends ServerCommandSender implements ConsoleCommandSender {
    public String getName() { return "CONSOLE"; }
    public Component name() { return Component.text("CONSOLE"); }
    public Server getServer() { return Bukkit.getServer(); }
    public void sendMessage(String message) { Log.send("", message); }
    public void sendMessage(String... messages) { for (String m : messages) Log.send("", m); }
    public void sendMessage(UUID sender, String message) { Log.send("", message); }
    public void sendMessage(UUID sender, String... messages) { sendMessage(messages); }
    public void sendRawMessage(String message) { Log.send("", message); }
    public void sendRawMessage(UUID sender, String message) { Log.send("", message); }

    public boolean isOp() { return true; }
    public void setOp(boolean value) { throw Log.missing("ConsoleCommandSender.setOp"); }
}
