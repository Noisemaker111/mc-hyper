package mchyper;

import org.bukkit.Location;
import org.bukkit.World;
import org.bukkit.entity.Arrow;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.Player;
import org.bukkit.projectiles.ProjectileSource;

/**
 * The arrow in a damage event: who shot it and where it struck. The server flies its arrows itself, so
 * there is nothing else here to ask of one.
 */
public abstract class ArrowBase implements Arrow {
    private final Player shooter;
    private final Location at;

    protected ArrowBase(Player shooter, Location at) {
        this.shooter = shooter;
        this.at = at;
    }

    public ProjectileSource getShooter() { return shooter; }
    public EntityType getType() { return EntityType.ARROW; }
    public Location getLocation() { return at.clone(); }
    public World getWorld() { return at.getWorld(); }
    public boolean isDead() { return false; }
}
