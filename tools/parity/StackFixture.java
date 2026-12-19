import java.lang.reflect.Modifier;
import java.nio.file.Files;
import java.util.IdentityHashMap;
import java.util.TreeSet;
import java.nio.file.Path;
import net.minecraft.SharedConstants;
import net.minecraft.Util;
import net.minecraft.core.MappedRegistry;
import net.minecraft.core.Registry;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.ResourceKey;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;

// Use original 1.21.1 methods for construction, mutation, copies and identity.
// Both Rust executors replay the very same method bodies below.
public final class StackFixture {
    static int trace;

    public static int snapshot() { return trace; }

    public static ItemStack consume(Item item, int count) {
        var stack = new ItemStack(item, count);
        stack.shrink(1);
        trace = stack.getCount();
        return stack;
    }

    public static int spend(int n) {
        var stack = new ItemStack(Items.PAPER);
        stack.setCount(n);
        var copy = stack.copy();
        stack.shrink(1);
        trace = 100 * copy.getCount() + stack.getCount();
        return (stack.is(Items.PAPER) ? 1 : 0)
             | (stack.is(Items.AIR) ? 2 : 0)
             | (stack.getItem() == Items.AIR ? 4 : 0)
             | (stack.isEmpty() ? 8 : 0)
             | (copy.is(Items.PAPER) ? 16 : 0)
             | (copy.is(Items.DIAMOND) ? 32 : 0);
    }

    public static int counted(int n) {
        var stack = new ItemStack(Items.DIAMOND, n);
        var other = stack.copyWithCount(3);
        var air = new ItemStack(Items.AIR, n);
        trace = 100 * stack.getCount() + other.getCount() + air.getCount();
        return (stack.is(Items.DIAMOND) ? 1 : 0)
             | (other.is(Items.DIAMOND) ? 2 : 0)
             | (other.isEmpty() ? 4 : 0)
             | (stack.is(Items.PAPER) ? 8 : 0)
             | (other == ItemStack.EMPTY ? 16 : 0)
             | (air.copy() == ItemStack.EMPTY ? 32 : 0);
    }

    public static int registryKey(int n) {
        ResourceKey<? extends net.minecraft.core.Registry<?>> registry = n == 0 ? Registries.ARMOR_MATERIAL :
            n == 1 ? Registries.DIMENSION_TYPE : Registries.ENCHANTMENT;
        var location = ResourceLocation.fromNamespaceAndPath("example", "ring");
        var key = ResourceKey.create(Registries.ARMOR_MATERIAL, location);
        trace = registry.location().getPath().length() * 100 + key.registry().getPath().length();
        return (key.isFor(registry) ? 1 : 0)
             | (key.registryKey() == registry ? 2 : 0)
             | (ResourceKey.createRegistryKey(registry.location()) == registry ? 4 : 0)
             | (key == ResourceKey.create(Registries.ARMOR_MATERIAL, ResourceLocation.parse("example:ring")) ? 8 : 0)
             | ((Object)key == ResourceKey.create(Registries.ENCHANTMENT, location) ? 16 : 0)
             | (key.location().equals(location) ? 32 : 0)
             | (registry.registry().equals(ResourceLocation.parse("minecraft:root")) ? 64 : 0);
    }

    // Isolate key and receiver identity from lifecycle merging and holder binding.
    public static int mapped(int n) {
        ResourceKey<Registry<Object>> a = ResourceKey.createRegistryKey(ResourceLocation.parse("example:widgets"));
        ResourceKey<Registry<Object>> b = ResourceKey.createRegistryKey(ResourceLocation.parse("other:widgets"));
        var first = new MappedRegistry<>(a, null);
        var second = new MappedRegistry<>(n == 0 ? a : b, null, n == 2);
        Registry<Object> selected = n == 0 ? first : second;
        trace = first.key().location().getNamespace().length() * 100
              + selected.key().location().getNamespace().length();
        return (first.key() == a ? 1 : 0) | (second.key() == b ? 2 : 0)
             | (first.key() == second.key() ? 4 : 0) | (first != second ? 8 : 0)
             | (selected.key() == a ? 16 : 0);
    }

    public static int location(int n) {
        var original = ResourceLocation.tryParse(n == 0 ? ":rock" : "ore:rock");
        trace = original.getNamespace().length();
        try {
            if (n == 1) return ResourceLocation.tryBuild("Bad", null) == null ? 1 : 0;
            if (n == 2) return ResourceLocation.tryBuild("ore", null) == null ? 2 : 0;
            if (n == 3) return ResourceLocation.tryParse("ore:bad:path") == null ? 3 : 0;
            var changed = original.withPrefix("textures/").withSuffix(n == 4 ? ":bad" : ".png");
            trace = 100 * trace + changed.getPath().length();
            return (ResourceLocation.isValidNamespace(changed.getNamespace()) ? 1 : 0)
                 | (changed.getPath().equals("textures/rock.png") ? 2 : 0)
                 | (original.getPath().equals("rock") ? 4 : 0)
                 | (changed != original ? 8 : 0);
        } catch (NullPointerException expected) {
            return 20 + original.getPath().length();
        } catch (net.minecraft.ResourceLocationException expected) {
            return 30 + original.getPath().length();
        }
    }

    // Observe callback order and writes even when the initializer throws.
    public static int configure(int n) {
        trace = 1;
        var stack = new ItemStack(Items.PAPER, 3);
        try {
            if (n == 4) return Util.make((java.util.function.Supplier<ItemStack>)null).getCount();
            if (n == 5) return Util.make(stack, null).getCount();
            ItemStack result = Util.make(() -> {
                trace = 10 * trace + 2;
                stack.shrink(1);
                if (n == 1) throw new IllegalStateException();
                return n == 3 ? null : stack;
            });
            ItemStack same = Util.make(result, value -> {
                trace = 10 * trace + 3;
                if (value != null) value.shrink(1);
                if (n == 2) throw new IllegalStateException();
            });
            return same == null ? 10 + stack.getCount() : same == stack ? stack.getCount() : -1;
        } catch (IllegalStateException expected) {
            return 20 + stack.getCount();
        } catch (NullPointerException expected) {
            return 30 + stack.getCount();
        }
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        // A field can have a distinct lazy handle only if stock actually
        // publishes a unique, non-null item for it.
        var byIdentity = new IdentityHashMap<Item, String>();
        var fields = new TreeSet<String>();
        for (var field : Items.class.getDeclaredFields()) {
            int flags = field.getModifiers();
            if (!Modifier.isPublic(flags) || !Modifier.isStatic(flags)
                    || !Modifier.isFinal(flags) || field.getType() != Item.class) continue;
            Item value = (Item)field.get(null);
            if (value == null || byIdentity.put(value, field.getName()) != null)
                throw new AssertionError("Missing or aliased item " + field);
            fields.add(field.getName());
        }
        Files.writeString(Path.of("items.txt"), String.join("\n", fields) + "\n");
        var registries = new TreeSet<String>();
        for (var field : Registries.class.getDeclaredFields()) {
            int flags = field.getModifiers();
            if (!Modifier.isPublic(flags) || !Modifier.isStatic(flags)
                    || !Modifier.isFinal(flags) || field.getType() != ResourceKey.class) continue;
            var key = (ResourceKey<?>)field.get(null);
            if (ResourceKey.createRegistryKey(key.location()) != key)
                throw new AssertionError("Registry key not interned: " + field);
            registries.add(field.getName() + "\t" + key.registry() + "\t" + key.location());
        }
        Files.writeString(Path.of("registry-keys.tsv"), String.join("\n", registries) + "\n");
        var rows = new StringBuilder();
        for (String method : new String[]{"spend", "counted"}) {
            for (int n : new int[]{3, 1, 0, 65, -2, Integer.MAX_VALUE}) {
                int result = method.equals("spend") ? spend(n) : counted(n);
                rows.append("StackFixture\t").append(method).append("\t(I)I\t").append(n)
                    .append("\t").append(result).append("\ttrace:").append(trace).append('\n');
            }
        }
        for (int n = 0; n < 3; n++) {
            int result = registryKey(n);
            rows.append("StackFixture\tregistryKey\t(I)I\t").append(n)
                .append("\t").append(result).append("\ttrace:").append(trace).append('\n');
            result = mapped(n);
            rows.append("StackFixture\tmapped\t(I)I\t").append(n)
                .append("\t").append(result).append("\ttrace:").append(trace).append('\n');
        }
        for (int n = 0; n < 6; n++) {
            int result = configure(n);
            rows.append("StackFixture\tconfigure\t(I)I\t").append(n)
                .append("\t").append(result).append("\ttrace:").append(trace).append('\n');
            result = location(n);
            rows.append("StackFixture\tlocation\t(I)I\t").append(n)
                .append("\t").append(result).append("\ttrace:").append(trace).append('\n');
        }
        if (args.length > 0) {
            var predicates = Class.forName("StackFixture$Predicates");
            for (String origin : Files.readAllLines(Path.of(args[0]))) {
                String id = origin.split("\t")[0];
                for (String kind : new String[]{"match", "other"}) {
                    var method = predicates.getMethod(id + kind, int.class);
                    for (int count : new int[]{3, 1}) {
                        int result = (int)method.invoke(null, count);
                        if (result != (kind.equals("match") && count > 1 ? 1 : 0) || trace != count - 1)
                            throw new AssertionError(origin + " " + kind + " " + count);
                        rows.append(predicates.getName()).append('\t').append(method.getName())
                            .append("\t(I)I\t").append(count).append('\t').append(result)
                            .append("\ttrace:").append(trace).append('\n');
                    }
                }
            }
        }
        Files.writeString(Path.of("stack.tsv"), rows);
    }
}
