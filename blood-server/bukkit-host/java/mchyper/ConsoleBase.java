package mchyper;

import java.util.Set;
import java.util.UUID;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.Server;
import org.bukkit.command.ConsoleCommandSender;
import org.bukkit.permissions.PermissibleBase;
import org.bukkit.permissions.Permission;
import org.bukkit.permissions.PermissionAttachment;
import org.bukkit.permissions.PermissionAttachmentInfo;
import org.bukkit.plugin.Plugin;

/** The server console as a command sender: an operator. */
public abstract class ConsoleBase implements ConsoleCommandSender {
    private PermissibleBase permissions;

    private PermissibleBase perms() {
        if (permissions == null) permissions = new PermissibleBase(this);
        return permissions;
    }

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
    public boolean isPermissionSet(String p) { return perms().isPermissionSet(p); }
    public boolean isPermissionSet(Permission p) { return perms().isPermissionSet(p); }
    public boolean hasPermission(String p) { return perms().hasPermission(p); }
    public boolean hasPermission(Permission p) { return perms().hasPermission(p); }
    public PermissionAttachment addAttachment(Plugin plugin, String n, boolean v) { return perms().addAttachment(plugin, n, v); }
    public PermissionAttachment addAttachment(Plugin plugin) { return perms().addAttachment(plugin); }
    public PermissionAttachment addAttachment(Plugin plugin, String n, boolean v, int ticks) { return perms().addAttachment(plugin, n, v, ticks); }
    public PermissionAttachment addAttachment(Plugin plugin, int ticks) { return perms().addAttachment(plugin, ticks); }
    public void removeAttachment(PermissionAttachment a) { perms().removeAttachment(a); }
    public void recalculatePermissions() { perms().recalculatePermissions(); }
    public Set<PermissionAttachmentInfo> getEffectivePermissions() { return perms().getEffectivePermissions(); }
}
