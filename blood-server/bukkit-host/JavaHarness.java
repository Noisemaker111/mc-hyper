package mchyper;

import java.util.ArrayList;
import java.util.jar.JarFile;
import org.bukkit.plugin.PluginDescriptionFile;

/**
 * The plugin host on the JDK instead of blood-jvm, for the quick loop in {@code tools/plugin-replay.ts --java}:
 * the calls {@code plugin_bridge.blood} makes at start and stop, with a server that answers as an empty world.
 * It shows what the host code lacks; it says nothing about blood-jvm or the server behind it.
 */
public final class JavaHarness {
    public static void log(String line) {
        if (!line.startsWith("\u0001")) System.out.println("mchyper-blood: " + line);
    }

    public static long ask(int op, int a, int b, int c, int d, int e) {
        if (op == Bridge.HIGHEST) return 64;
        // No items lie in the harness world: every item question, the listing too, answers "none".
        if (op == Bridge.ITEM) return -1;
        if (op == Bridge.SPAWN) return Double.doubleToRawLongBits(a == 1 ? 65 : 0);
        return op == Bridge.CHUNK ? 1 : 0;
    }

    /** {@code <plugins folder> <fill registries> <jar>...}, jars in the order to enable them. */
    public static void main(String[] args) throws Exception {
        Host.start(args[0], "world", 1L);
        if (args[1].equals("true")) {
            String why = Game.boot();
            if (!why.isEmpty()) System.out.println("mchyper-blood: Minecraft's registries could not be filled: " + why);
        }
        var names = new ArrayList<String>();
        var versions = new ArrayList<String>();
        for (int i = 2; i < args.length; i++) {
            try (var jar = new JarFile(args[i])) {
                var paper = jar.getJarEntry("paper-plugin.yml");
                var entry = paper != null ? paper : jar.getJarEntry("plugin.yml");
                var yml = new org.bukkit.configuration.file.YamlConfiguration();
                yml.loadFromString(new String(jar.getInputStream(entry).readAllBytes(), java.nio.charset.StandardCharsets.UTF_8));
                String why = Host.load(args[i]);
                if (why.isEmpty()) {
                    names.add(yml.getString("name"));
                    versions.add(yml.getString("version"));
                } else {
                    System.out.println("mchyper-blood: plugin " + yml.getString("name") + " v" + yml.getString("version") + " did not load: " + why);
                }
            }
        }
        for (int i = 0; i < names.size(); i++) {
            String why = Host.enable(names.get(i));
            System.out.println("mchyper-blood: plugin " + names.get(i) + " v" + versions.get(i) + (why.isEmpty() ? ": enabled" : " did not enable: " + why));
        }
        for (int tick = 0; tick < 20; tick++) Host.tick();
        Host.stop();
        // Plugins leave threads behind that would hold the process open.
        System.exit(0);
    }
}
