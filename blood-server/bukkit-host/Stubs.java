import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.stream.Collectors;

/**
 * Writes the concrete {@code Host*} classes: every abstract API method the hand-written
 * {@code *Base} class leaves open either throws by name or forwards to a field.
 * Run by {@code generate.ts}.
 */
public final class Stubs {
    public static void main(String[] args) throws Exception {
        Path out = Path.of(args[0]);
        write(out, "HostServer", "ServerBase", "java.io.File pluginsDir", "pluginsDir", "Server", null);
        write(out, "HostPlayer", "PlayerBase", "String name, java.util.UUID id", "name, id", "Player", null);
        write(out, "HostConsole", "ConsoleBase", "", "", "ConsoleCommandSender", null);
        write(out, "HostScheduler", "SchedulerBase", "", "", "BukkitScheduler", null);
        write(out, "HostUnsafe", "UnsafeBase", "", "", "UnsafeValues", null);
        write(out, "HostPluginManager", "PluginManagerBase",
                "org.bukkit.Server server, org.bukkit.command.CommandMap commands", "server, commands", "PluginManager", "real");
    }

    static void write(Path out, String name, String base, String params, String pass, String api, String forward) throws Exception {
        Class<?> parent = Class.forName("mchyper." + base);
        Map<String, Method> open = new LinkedHashMap<>();
        List<Method> methods = new ArrayList<>(List.of(parent.getMethods()));
        methods.sort(Comparator.comparing(Method::toString));
        for (Method m : methods) {
            if (!Modifier.isAbstract(m.getModifiers())) continue;
            String key = m.getName() + "(" + params(m) + ")";
            Method seen = open.get(key);
            // Covariant redeclarations: override with the narrowest return type.
            if (seen == null || seen.getReturnType().isAssignableFrom(m.getReturnType())) open.put(key, m);
        }
        StringBuilder src = new StringBuilder("package mchyper;\n\n@SuppressWarnings(\"all\")\nfinal class " + name + " extends " + base + " {\n");
        src.append("    ").append(name).append('(').append(params).append(") { super(").append(pass).append("); }\n");
        for (Method m : open.values()) {
            Class<?>[] types = m.getParameterTypes();
            StringBuilder decl = new StringBuilder();
            StringBuilder use = new StringBuilder();
            for (int i = 0; i < types.length; i++) {
                if (i > 0) { decl.append(", "); use.append(", "); }
                decl.append(types[i].getCanonicalName()).append(" p").append(i);
                use.append('(').append(types[i].getCanonicalName()).append(") p").append(i);
            }
            src.append("    public ").append(m.getReturnType().getCanonicalName()).append(' ').append(m.getName()).append('(').append(decl).append(')');
            Class<?>[] thrown = m.getExceptionTypes();
            for (int i = 0; i < thrown.length; i++) src.append(i == 0 ? " throws " : ", ").append(thrown[i].getCanonicalName());
            src.append(" { ");
            if (forward == null) {
                src.append("throw Log.missing(\"").append(api).append('.').append(m.getName()).append("\");");
            } else {
                if (m.getReturnType() != void.class) src.append("return ");
                src.append(forward).append('.').append(m.getName()).append('(').append(use).append(");");
            }
            src.append(" }\n");
        }
        src.append("}\n");
        Files.writeString(out.resolve(name + ".java"), src.toString());
    }

    static String params(Method m) {
        return java.util.Arrays.stream(m.getParameterTypes()).map(Class::getName).collect(Collectors.joining(","));
    }
}
