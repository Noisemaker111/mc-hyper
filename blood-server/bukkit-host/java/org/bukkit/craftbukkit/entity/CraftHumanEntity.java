package org.bukkit.craftbukkit.entity;

import java.util.Set;
import java.util.UUID;
import org.bukkit.permissions.PermissibleBase;
import org.bukkit.permissions.Permission;
import org.bukkit.permissions.PermissionAttachment;
import org.bukkit.permissions.PermissionAttachmentInfo;
import org.bukkit.plugin.Plugin;

/**
 * A player's permissions, where CraftBukkit keeps them: permission plugins replace {@code perm} by name
 * ({@code CraftHumanEntity.perm}) with their own, and every check goes through it.
 */
public abstract class CraftHumanEntity extends mchyper.PlayerBase {
    protected final PermissibleBase perm;

    protected CraftHumanEntity(String name, UUID id, int entity) {
        super(name, id, entity);
        perm = new PermissibleBase(this);
    }

    public boolean isPermissionSet(String p) { return perm.isPermissionSet(p); }
    public boolean isPermissionSet(Permission p) { return perm.isPermissionSet(p); }
    public boolean hasPermission(String p) { return perm.hasPermission(p); }
    public boolean hasPermission(Permission p) { return perm.hasPermission(p); }
    public PermissionAttachment addAttachment(Plugin plugin, String n, boolean v) { return perm.addAttachment(plugin, n, v); }
    public PermissionAttachment addAttachment(Plugin plugin) { return perm.addAttachment(plugin); }
    public PermissionAttachment addAttachment(Plugin plugin, String n, boolean v, int ticks) { return perm.addAttachment(plugin, n, v, ticks); }
    public PermissionAttachment addAttachment(Plugin plugin, int ticks) { return perm.addAttachment(plugin, ticks); }
    public void removeAttachment(PermissionAttachment a) { perm.removeAttachment(a); }
    public void recalculatePermissions() { perm.recalculatePermissions(); }
    public Set<PermissionAttachmentInfo> getEffectivePermissions() { return perm.getEffectivePermissions(); }
}
