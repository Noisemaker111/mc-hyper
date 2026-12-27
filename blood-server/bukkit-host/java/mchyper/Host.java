package mchyper;

import io.papermc.paper.plugin.configuration.PluginMeta;
import io.papermc.paper.plugin.provider.entrypoint.DependencyContext;
import io.papermc.paper.plugin.bootstrap.PluginBootstrapContextImpl;
import io.papermc.paper.plugin.entrypoint.classloader.PaperPluginClassLoader;
import io.papermc.paper.plugin.provider.configuration.PaperPluginMeta;
import io.papermc.paper.plugin.provider.type.paper.PaperPluginParent;
import java.io.File;
import java.lang.reflect.Constructor;
import java.util.List;
import java.util.jar.JarEntry;
import org.bukkit.permissions.Permission;
import java.net.InetAddress;
import java.lang.reflect.Field;
import java.util.HashMap;
import java.util.Locale;
import java.util.UUID;
import java.util.jar.JarFile;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.format.NamedTextColor;
import org.bukkit.Bukkit;
import org.bukkit.craftbukkit.CraftServer;
import org.bukkit.craftbukkit.CraftWorld;
import org.bukkit.craftbukkit.CraftWorldBorder;
import org.bukkit.craftbukkit.block.CraftBlock;
import org.bukkit.craftbukkit.block.CraftBlockState;
import org.bukkit.craftbukkit.block.data.CraftBlockData;
import org.bukkit.command.CommandException;
import org.bukkit.command.CommandSender;
import org.bukkit.command.PluginCommandYamlParser;
import org.bukkit.command.SimpleCommandMap;
import org.bukkit.entity.Player;
import org.bukkit.event.Event;
import org.bukkit.event.HandlerList;
import org.bukkit.event.player.AsyncPlayerPreLoginEvent;
import org.bukkit.event.player.PlayerJoinEvent;
import org.bukkit.event.player.PlayerLoginEvent;
import org.bukkit.event.player.PlayerQuitEvent;
import org.bukkit.event.server.PluginDisableEvent;
import org.bukkit.event.server.PluginEnableEvent;
import org.bukkit.plugin.Plugin;
import org.bukkit.plugin.PluginDescriptionFile;
import org.bukkit.plugin.SimplePluginManager;
import org.bukkit.plugin.java.JavaPlugin;
import org.bukkit.plugin.java.PluginClassLoader;

/**
 * The calls MC Hyper makes into the plugin VM. The API, the plugin class loader, the command map,
 * events and permissions are the server folder's own Paper classes; this is only the server side.
 */
public final class Host {
    static ServerBase server;
    static HostPluginManager manager;
    private static File pluginsDir;
    private static boolean loadRaised;

    /** The three dimensions, named as CraftBukkit names them after `level-name`. */
    public static void start(String pluginsFolder, String level, long seed) throws ReflectiveOperationException {
        Log.install();
        pluginsDir = new File(pluginsFolder);
        initializer(pluginsDir);
        server = new CraftServer(pluginsDir);
        // Bukkit.setServer also asks the server jar to describe its build; MC Hyper is not that build.
        Field field = Bukkit.class.getDeclaredField("server");
        field.setAccessible(true);
        field.set(null, server);
        server.unsafe = new HostUnsafe();
        server.scheduler = new HostScheduler();
        server.commandMap = new SimpleCommandMap(server, new HashMap<>());
        ((CraftServer) server).commandMap = server.commandMap;
        server.commandMap.register("bukkit", new PluginsCommand());
        paperDefaults();
        // As CraftServer wires it: plugins cast to SimplePluginManager, which hands every call on.
        SimplePluginManager bukkit = new SimplePluginManager(server, server.commandMap);
        manager = new HostPluginManager(server, server.commandMap, bukkit);
        bukkit.paperPluginManager = manager;
        server.pluginManager = bukkit;
        server.asyncScheduler = new Regions.Async((SchedulerBase) server.scheduler);
        server.globalScheduler = new Regions.Global((SchedulerBase) server.scheduler);
        server.console = new HostConsole();
        Blocks.blocks = (dim, at) -> new CraftBlock((WorldBase) server.worlds.get(dim), at[0], at[1], at[2]);
        Blocks.data = CraftBlockData::new;
        Blocks.chunks = (world, at) -> new org.bukkit.craftbukkit.CraftChunk(world, at[0], at[1]);
        Blocks.snapshots = CraftBlockState::new;
        OfflineBase.make = HostOfflinePlayer::new;
        File folder = pluginsDir.getAbsoluteFile().getParentFile();
        String[] names = {level, level + "_nether", level + "_the_end"};
        for (int dim = 0; dim < names.length; dim++) {
            CraftWorld world = new CraftWorld(dim, names[dim], seed, new File(folder, names[dim]));
            ((WorldBase) world).border = new CraftWorldBorder(world);
            server.worlds.add(world);
        }
    }

    /**
     * Spigot-named plugins are not remapped yet, so Paper's remapper stays off. Paper reads this once, so it is set
     * before anything of its runs: at Minecraft's own start, or here without one.
     */
    static void noRemapper() { System.setProperty("paper.disablePluginRemapping", "true"); }

    /** What Paper's plugin loading asks for the plugin folder, set up as `PluginInitializerManager.load` does. */
    private static void initializer(File plugins) throws ReflectiveOperationException {
        noRemapper();
        Class<?> type = Class.forName("io.papermc.paper.plugin.PluginInitializerManager");
        Constructor<?> make = type.getDeclaredConstructor(java.nio.file.Path.class, java.nio.file.Path.class);
        make.setAccessible(true);
        Field impl = type.getDeclaredField("impl");
        impl.setAccessible(true);
        impl.set(null, make.newInstance(plugins.toPath(), plugins.toPath().resolve("update")));
    }

    /** Plugins read Paper's global settings; `config/paper-global.yml` is not loaded, so they are Paper's defaults. */
    private static void paperDefaults() throws ReflectiveOperationException {
        Class<?> type = Class.forName("io.papermc.paper.configuration.GlobalConfiguration");
        java.lang.reflect.Method set = type.getDeclaredMethod("set", type);
        set.setAccessible(true);
        Object config = type.getConstructor().newInstance();
        sections(config);
        set.invoke(null, config);
    }

    /** The loader makes each section as it reads the file; here each is made with its defaults. */
    private static void sections(Object part) throws ReflectiveOperationException {
        for (Field field : part.getClass().getFields()) {
            Class<?> type = field.getType();
            if (type.getEnclosingClass() != part.getClass() || field.get(part) != null || type.isEnum() || type.isRecord()) continue;
            Constructor<?> make = type.getDeclaredConstructors()[0];
            make.setAccessible(true);
            Object section = make.getParameterCount() == 0 ? make.newInstance() : make.newInstance(part);
            sections(section);
            field.set(part, section);
        }
    }

    public static void op(String name) { operator(name, true); }
    public static void deop(String name) { operator(name, false); }

    /** CraftHumanEntity.setOp: an online player's permissions are worked out again. */
    private static void operator(String name, boolean is) {
        if (is) Log.ops.add(name);
        else Log.ops.remove(name);
        Player online = server == null ? null : server.getPlayerExact(name);
        if (online != null) online.recalculatePermissions();
    }

    /** `/plugins`, in the words and components of Paper's own command, whose formatting is used as it is. */
    private static final class PluginsCommand extends org.bukkit.command.Command {
        PluginsCommand() {
            super("plugins", "Gets a list of plugins running on the server", "/plugins", List.of("pl"));
            setPermission("bukkit.command.plugins");
        }

        @Override public boolean execute(CommandSender sender, String label, String[] args) {
            if (!testPermission(sender)) return true;
            java.util.TreeMap<String, Object> paper = new java.util.TreeMap<>(String.CASE_INSENSITIVE_ORDER);
            java.util.TreeMap<String, Object> bukkit = new java.util.TreeMap<>(String.CASE_INSENSITIVE_ORDER);
            for (org.bukkit.plugin.Plugin plugin : manager.getPlugins()) {
                PluginMeta meta = plugin.getPluginMeta();
                (meta instanceof PaperPluginMeta ? paper : bukkit).put(meta.getDisplayName(), provider(plugin));
            }
            try {
                Class<?> command = Class.forName("io.papermc.paper.command.PaperPluginsCommand");
                java.lang.reflect.Method format = command.getDeclaredMethod("formatProviders", java.util.TreeMap.class);
                format.setAccessible(true);
                sender.sendMessage(Component.text("Server Plugins (%s):".formatted(paper.size() + bukkit.size()), NamedTextColor.WHITE));
                for (var section : java.util.Map.of("PAPER_HEADER", paper, "BUKKIT_HEADER", bukkit).entrySet().stream()
                        .sorted(java.util.Comparator.comparing((java.util.Map.Entry<String, java.util.TreeMap<String, Object>> e) -> e.getKey()).reversed()).toList()) {
                    if (section.getValue().isEmpty()) continue;
                    Field header = command.getDeclaredField(section.getKey());
                    header.setAccessible(true);
                    sender.sendMessage((Component) header.get(null));
                    for (Object line : (List<?>) format.invoke(null, section.getValue())) sender.sendMessage((Component) line);
                }
            } catch (ReflectiveOperationException e) {
                throw new IllegalStateException(e);
            }
            return true;
        }

        /** What Paper's formatting asks of a provider: the plugin's description and whether it started. */
        private static Object provider(org.bukkit.plugin.Plugin plugin) {
            return java.lang.reflect.Proxy.newProxyInstance(Host.class.getClassLoader(),
                    new Class<?>[] {io.papermc.paper.plugin.provider.PluginProvider.class, io.papermc.paper.plugin.provider.ProviderStatusHolder.class},
                    (self, method, args) -> switch (method.getName()) {
                        case "getMeta" -> plugin.getPluginMeta();
                        case "getLastProvidedStatus" -> plugin.isEnabled()
                                ? io.papermc.paper.plugin.provider.ProviderStatus.INITIALIZED : io.papermc.paper.plugin.provider.ProviderStatus.ERRORED;
                        default -> null;
                    });
        }
    }

    /** Constructs the plugin with Paper's class loader and runs onLoad. "" or why not. */
    public static String load(String jarPath) {
        try {
            File file = new File(jarPath);
            JarFile jar = new JarFile(file);
            // As Paper: a jar with both files is a Paper plugin.
            JarEntry own = jar.getJarEntry("paper-plugin.yml");
            if (own != null) {
                JavaPlugin plugin = paper(file, jar, own);
                loaded(plugin, plugin.getPluginMeta().getName(), plugin.getPluginMeta().getPermissions());
                return "";
            }
            PluginDescriptionFile description = new PluginDescriptionFile(jar.getInputStream(jar.getJarEntry("plugin.yml")));
            PluginClassLoader loader = new PluginClassLoader(Host.class.getClassLoader(), description,
                    new File(pluginsDir, description.getName()), file, libraries(description), jar, new Dependencies());
            Field made = PluginClassLoader.class.getDeclaredField("plugin");
            made.setAccessible(true);
            JavaPlugin plugin = (JavaPlugin) made.get(loader);
            loaded(plugin, description.getName(), description.getPermissions());
            return "";
        } catch (Throwable t) {
            return report(t);
        }
    }

    private static org.bukkit.plugin.java.LibraryLoader libraries;

    /**
     * The loader for what {@code plugin.yml} lists under {@code libraries}, resolved as Paper resolves it:
     * from the server's {@code libraries} folder, and Maven Central for what is not there yet.
     */
    private static ClassLoader libraries(PluginDescriptionFile description) {
        if (description.getLibraries().isEmpty()) return null;
        if (libraries == null) libraries = new org.bukkit.plugin.java.LibraryLoader(org.bukkit.Bukkit.getLogger());
        return libraries.createLoader(description);
    }

    private static void loaded(JavaPlugin plugin, String name, List<Permission> permissions) {
        manager.loaded.put(name.toLowerCase(Locale.ENGLISH), plugin);
        manager.addPermissions(permissions);
        plugin.getLogger().info("Loading server plugin " + plugin.getPluginMeta().getDisplayName());
        plugin.onLoad();
    }

    /** A Paper plugin (`paper-plugin.yml`): Paper's own provider makes its class loader, bootstrapper and instance. */
    private static JavaPlugin paper(File file, JarFile jar, JarEntry entry) throws Exception {
        Class<?> type = Class.forName("io.papermc.paper.plugin.provider.type.paper.PaperPluginProviderFactory");
        Constructor<?> make = type.getDeclaredConstructor();
        make.setAccessible(true);
        Object factory = make.newInstance();
        java.lang.reflect.Method create = type.getMethod("create", JarFile.class, JarEntry.class);
        create.setAccessible(true);
        PaperPluginMeta meta = (PaperPluginMeta) create.invoke(factory, jar, entry);
        java.lang.reflect.Method build = type.getMethod("build", JarFile.class, PaperPluginMeta.class, java.nio.file.Path.class);
        build.setAccessible(true);
        PaperPluginParent parent = (PaperPluginParent) build.invoke(factory, jar, meta, file.toPath());
        // As Paper's loading strategy: a closed class loader learns whom it may see before it loads anything.
        Field made = PaperPluginParent.class.getDeclaredField("classLoader");
        made.setAccessible(true);
        ((PaperPluginClassLoader) made.get(parent)).refreshClassloaderDependencyTree(new Dependencies());
        PaperPluginParent.PaperBootstrapProvider boot = null;
        if (parent.shouldCreateBootstrap()) {
            boot = parent.createBootstrapProvider();
            boot.createInstance().bootstrap(PluginBootstrapContextImpl.create(boot, pluginsDir.toPath()));
        }
        return parent.createPluginProvider(boot).createInstance();
    }

    /**
     * The steps of PaperPluginInstanceManager.enablePlugin: plugin.yml commands, onEnable, the event.
     * Paper's own method first asks CraftMagicNumbers, whose initialiser boots Minecraft. "" or why not.
     */
    public static String enable(String name) {
        JavaPlugin plugin = (JavaPlugin) manager.getPlugin(name);
        try {
            server.commandMap.registerAll(plugin.getPluginMeta().getName(), PluginCommandYamlParser.parse(plugin));
            plugin.getLogger().info("Enabling " + plugin.getPluginMeta().getDisplayName());
            plugin.setEnabled(true);
            manager.callEvent(new PluginEnableEvent(plugin));
            return "";
        } catch (Throwable t) {
            String why = report(t);
            if (plugin.isEnabled()) {
                try {
                    plugin.setEnabled(false);
                } catch (Throwable disabling) {
                    report(disabling);
                }
            }
            return why;
        }
    }

    public static int listeners(String name) {
        return HandlerList.getRegisteredListeners(manager.getPlugin(name)).size();
    }

    /**
     * The login events in CraftBukkit's order, then the join. Permission plugins load the user in the first
     * and replace the player's permissions in the second. "" or why a plugin refused the login.
     */
    public static String join(String name, long high, long low, int entity, String locale) throws Exception {
        UUID id = new UUID(high, low);
        // The server does not hand plugins the peer's address: 0.0.0.0 stands for "not known".
        InetAddress unknown = InetAddress.getByAddress(new byte[4]);
        AsyncPlayerPreLoginEvent early = Events.async.submit(() -> {
            AsyncPlayerPreLoginEvent e = new AsyncPlayerPreLoginEvent(name, unknown, id);
            event(e);
            return e;
        }).get();
        if (early.getLoginResult() != AsyncPlayerPreLoginEvent.Result.ALLOWED) return early.getKickMessage();
        PlayerBase player = new org.bukkit.craftbukkit.entity.CraftPlayer(name, id, entity);
        ((PlayerBase) player).locale = locale;
        ((PlayerBase) player).stored = Menus.fetch(entity, -1);
        PlayerLoginEvent login = new PlayerLoginEvent(player, "", unknown);
        event(login);
        if (login.getResult() != PlayerLoginEvent.Result.ALLOWED) return login.getKickMessage();
        server.online.add(player);
        if (Game.booted) Boards.join((PlayerBase) player);
        event(new PlayerJoinEvent(player, Component.translatable("multiplayer.player.joined", NamedTextColor.YELLOW, player.name())));
        return "";
    }

    /** Whether this player may run one of the server's own commands. */
    public static boolean may(String name, String label) { return ((PlayerBase) server.getPlayerExact(name)).may(label); }

    public static void quit(String name) {
        Player player = server.getPlayerExact(name);
        event(new PlayerQuitEvent(player, Component.translatable("multiplayer.player.left", NamedTextColor.YELLOW, player.name()),
                PlayerQuitEvent.QuitReason.DISCONNECTED));
        if (Game.booted) {
            Menus.forget((PlayerBase) player);
            Bars.forget((PlayerBase) player);
            Boards.forget((PlayerBase) player);
        }
        Data.forget((PlayerBase) player);
        server.online.remove(player);
    }

    /** A plugin's listener that fails is logged by Paper's event manager and the others still run. */
    private static void event(Event event) {
        try {
            manager.callEvent(event);
        } catch (Throwable t) {
            report(t);
        }
    }

    /** Whether the command map answers to this label; plugins also register commands there at run time. */
    public static boolean knows(String label) {
        return server.commandMap.getCommand(label.toLowerCase(Locale.ENGLISH)) != null;
    }

    /** "" sender means the console. */
    public static void dispatch(String sender, String commandLine) {
        CommandSender from = sender.isEmpty() ? server.getConsoleSender() : server.getPlayerExact(sender);
        try {
            server.dispatchCommand(from, commandLine);
        } catch (CommandException e) {
            from.sendMessage("§cAn internal error occurred while attempting to perform this command");
            server.getLogger().log(java.util.logging.Level.SEVERE, e.getMessage(), e.getCause());
        }
    }

    /** As `CraftServer.disablePlugins`, last loaded first; each one's tasks, services and listeners go with it. */
    public static void stop() {
        server.stopping = true;
        Plugin[] plugins = manager.getPlugins();
        for (int i = plugins.length - 1; i >= 0; i--) {
            JavaPlugin plugin = (JavaPlugin) plugins[i];
            if (!plugin.isEnabled()) continue;
            try {
                manager.callEvent(new PluginDisableEvent(plugin));
                plugin.getLogger().info("Disabling " + plugin.getPluginMeta().getDisplayName());
                plugin.setEnabled(false);
            } catch (Throwable t) {
                report(t);
            }
            server.getScheduler().cancelTasks(plugin);
            server.getServicesManager().unregisterAll(plugin);
            HandlerList.unregisterAll(plugin);
        }
    }

    /** Runs what is due and answers {@link Events#listening()}, which the server asks events by. */
    public static void flush() {
        Data.flush();
        if (Game.booted) Menus.flush();
    }

    /** A click in the player's plugin window; see {@link Menus#click}. */
    public static int click(String name, int slot, int button, int mode, int creative) {
        return Menus.click((PlayerBase) server.getPlayerExact(name), slot, button, mode, creative != 0);
    }

    /** A drag in the plugin window; whether it may happen. See {@link Menus#drag}. */
    public static boolean drag(String name, String changes, String cursor, int button) {
        return Menus.drag((PlayerBase) server.getPlayerExact(name), changes, cursor, button);
    }

    /** The player moved items in the plugin window. */
    public static void moved(String name, String items) { Menus.moved((PlayerBase) server.getPlayerExact(name), items); }

    /** The client closed the plugin window it had open. */
    public static void closedWindow(String name) {
        Menus.closed((PlayerBase) server.getPlayerExact(name), org.bukkit.event.inventory.InventoryCloseEvent.Reason.PLAYER);
    }

    public static int listening() { return Events.listening(); }

    public static int tick() {
        // As the server raises it: once, when every plugin is enabled and before the first tick's tasks.
        if (!loadRaised) {
            loadRaised = true;
            event(new org.bukkit.event.server.ServerLoadEvent(org.bukkit.event.server.ServerLoadEvent.LoadType.STARTUP));
        }
        ((SchedulerBase) server.getScheduler()).tick();
        return Events.listening();
    }

    static String report(Throwable t) { return Log.report(t); }

    private static final class Dependencies implements DependencyContext {
        public boolean isTransitiveDependency(PluginMeta plugin, PluginMeta dependency) { return false; }
        public boolean hasDependency(String name) { return manager.getPlugin(name) != null; }
    }
}
