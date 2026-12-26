import java.lang.module.*;
import java.net.URI;
import java.util.*;

/** Which module reads which: automatic modules, `requires transitive` in a chain, and a second layer on the first. */
public class Modules {
    static final class Ref extends ModuleReference {
        Ref(ModuleDescriptor d) { super(d, URI.create("mem:/" + d.name())); }
        @Override public ModuleReader open() { throw new UnsupportedOperationException(); }
    }

    static ModuleFinder finder(List<ModuleDescriptor> all) {
        Map<String, ModuleReference> by = new LinkedHashMap<>();
        for (ModuleDescriptor d : all) by.put(d.name(), new Ref(d));
        return new ModuleFinder() {
            @Override public Optional<ModuleReference> find(String name) { return Optional.ofNullable(by.get(name)); }
            @Override public Set<ModuleReference> findAll() { return new LinkedHashSet<>(by.values()); }
        };
    }

    static ModuleDescriptor named(String name, String passes, String reads) {
        ModuleDescriptor.Builder b = ModuleDescriptor.newModule(name).requires("java.base");
        for (String p : passes.split(" ")) if (!p.isEmpty()) b.requires(Set.of(ModuleDescriptor.Requires.Modifier.TRANSITIVE), p);
        for (String r : reads.split(" ")) if (!r.isEmpty()) b.requires(r);
        return b.build();
    }

    static String reads(Configuration c) {
        StringBuilder out = new StringBuilder();
        for (ResolvedModule m : new TreeMap<String, ResolvedModule>() {{ for (ResolvedModule r : c.modules()) put(r.name(), r); }}.values()) {
            TreeSet<String> names = new TreeSet<>();
            boolean base = false;
            for (ResolvedModule r : m.reads()) if (r.name().startsWith("t.")) names.add(r.name().substring(2)); else base |= r.name().equals("java.base");
            out.append(m.name().substring(2)).append(base ? "+" : "-").append(names.size()).append(names.size() < 9 ? names.toString() : "#" + names.hashCode()).append(' ');
        }
        return out.toString();
    }

    public static void main(String[] args) {
        // A chain that passes on all it reads, someone at its end, and one who reads the middle without passing it on.
        List<ModuleDescriptor> chain = new ArrayList<>();
        chain.add(named("t.c0", "", ""));
        for (int i = 1; i < 8; i++) chain.add(named("t.c" + i, "t.c" + (i - 1), ""));
        chain.add(named("t.end", "", "t.c7"));
        chain.add(named("t.mid", "", "t.c4"));
        chain.add(named("t.far", "", "t.mid"));
        Configuration first = ModuleLayer.boot().configuration().resolve(finder(chain), ModuleFinder.of(), List.of("t.end", "t.far"));
        // Automatic modules pass on each other, to a named one that asks for only one of them; what the first layer passes on counts here too.
        List<ModuleDescriptor> mods = new ArrayList<>();
        for (int i = 0; i < 70; i++) mods.add(ModuleDescriptor.newAutomaticModule("t.a" + i).packages(Set.of("p" + i)).build());
        mods.add(named("t.one", "", "t.a3"));
        mods.add(named("t.two", "t.c5", ""));
        mods.add(named("t.three", "", "t.two"));
        Configuration second = first.resolve(finder(mods), ModuleFinder.of(), List.of("t.a0", "t.one", "t.three"));
        throw new RuntimeException("R:" + reads(first) + "| " + reads(second));
    }
}
