package mchyper;

import org.bukkit.Location;
import org.bukkit.World;
import org.bukkit.WorldBorder;

/**
 * A world's border. This server enforces none, which is vanilla's default border; changing it fails, and a
 * border saved in {@code level.dat} is not read.
 */
public abstract class BorderBase implements WorldBorder {
    private static final double VANILLA_SIZE = 5.9999968E7;
    private final World world;

    protected BorderBase(World world) { this.world = world; }

    public World getWorld() { return world; }
    public double getSize() { return VANILLA_SIZE; }
    public Location getCenter() { return new Location(world, 0, 0, 0); }
    public double getDamageBuffer() { return 5; }
    public double getDamageAmount() { return 0.2; }
    public int getWarningTime() { return 15; }
    public int getWarningDistance() { return 5; }
    public double getMaxSize() { return VANILLA_SIZE; }
    public double getMaxCenterCoordinate() { return 2.9999984E7; }

    public boolean isInside(Location at) {
        double half = VANILLA_SIZE / 2;
        return at.getX() >= -half && at.getX() < half && at.getZ() >= -half && at.getZ() < half;
    }
}
