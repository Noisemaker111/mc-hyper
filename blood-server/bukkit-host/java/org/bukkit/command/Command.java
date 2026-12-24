package org.bukkit.command;

public abstract class Command {
    private final String name;
    private String usage = "";
    private String description = "";
    private String permission = "";

    protected Command(String name) { this.name = name; }

    public String getName() { return name; }
    public String getLabel() { return name; }
    public String getUsage() { return usage; }
    public String getDescription() { return description; }
    public Command setUsage(String value) { usage = value; return this; }
    public Command setDescription(String value) { description = value; return this; }
    public String getPermission() { return permission; }
    public void setPermission(String value) { permission = value; }
}
