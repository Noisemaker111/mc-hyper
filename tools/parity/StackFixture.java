import java.lang.reflect.Modifier;
import java.nio.file.Files;
import java.util.IdentityHashMap;
import java.util.TreeSet;
import java.nio.file.Path;
import net.minecraft.SharedConstants;
import net.minecraft.Util;
import net.minecraft.core.MappedRegistry;
import net.minecraft.core.Registry;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.ResourceKey;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.material.PushReaction;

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

    @SuppressWarnings("unchecked")
    public static int builtins(int n) {
        var root = (Registry<Registry<?>>)BuiltInRegistries.REGISTRY;
        Registry<?> field = n == 0 ? BuiltInRegistries.FEATURE :
            n == 1 ? BuiltInRegistries.TRIGGER_TYPES : BuiltInRegistries.ARMOR_MATERIAL;
        var location = field.key().location();
        trace = location.getPath().length();
        return (BuiltInRegistries.REGISTRY.get(location) == field ? 1 : 0)
            | (root.getKey(field).equals(location) ? 2 : 0)
            | (BuiltInRegistries.REGISTRY.get(ResourceLocation.parse("example:missing")) == null ? 4 : 0)
            | (field.key() == (Object)Registries.FEATURE ? 8 : 0);
    }

    static final class Wire { int value; }
    static final class Part {
        final int value;
        Part(int n) { value = n; }
        void write(Wire wire) {
            trace = trace * 10 + 2;
            wire.value = value + 41;
            if (value == 2) throw new IllegalArgumentException();
        }
        static Part read(Wire wire) {
            trace = trace * 10 + 3;
            return new Part(wire.value - 41);
        }
    }

    public static int memberCodec(int n) {
        trace = 1;
        var wire = new Wire();
        StreamCodec<Wire, Part> codec = n == 0
            ? StreamCodec.of((buffer, part) -> part.write(buffer), Part::read)
            : StreamCodec.ofMember(Part::write, Part::read);
        if (codec.cast() != codec) return -1;
        try {
            codec.encode(wire, new Part(n));
            return 100 * wire.value + codec.decode(wire).value;
        } catch (IllegalArgumentException expected) {
            return -wire.value;
        }
    }

    public static int payload(int n) {
        var id = n == 2 ? null : ResourceLocation.parse("example:update");
        var type = new CustomPacketPayload.Type<>(id);
        var other = new CustomPacketPayload.Type<>(n == 2 ? null :
            ResourceLocation.parse(n == 0 ? "example:update" : "example:other"));
        trace = type.hashCode();
        return (type.id() == id ? 1 : 0) | (type.equals(other) ? 2 : 0)
            | (type.equals(id) ? 4 : 0) | (type.toString().equals("Type[id=example:update]") ? 8 : 0);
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

    static void verifyProperties() throws Exception {
        var p = BlockBehaviour.Properties.of();
        var configured = p.noOcclusion().noCollission().forceSolidOn().forceSolidOff()
            .requiresCorrectToolForDrops().randomTicks().dynamicShape().air().noTerrainParticles()
            .ignitedByLava().replaceable().pushReaction(PushReaction.DESTROY)
            .friction(-2.5f).speedFactor(-2.5f).jumpFactor(-2.5f).destroyTime(-2.5f).explosionResistance(-2.5f);
        if (configured != p) throw new AssertionError("Properties receiver changed");
        for (String field : new String[]{"canOcclude", "hasCollision", "isRandomlyTicking", "forceSolidOn",
                "requiresCorrectToolForDrops", "dynamicShape", "ignitedByLava", "forceSolidOff",
                "spawnTerrainParticles", "isAir", "replaceable", "friction", "speedFactor", "jumpFactor",
                "destroyTime", "explosionResistance", "pushReaction"}) {
            var member = BlockBehaviour.Properties.class.getDeclaredField(field);
            member.setAccessible(true);
            Object expected = switch (field) {
                case "hasCollision", "canOcclude", "spawnTerrainParticles" -> false;
                case "friction", "speedFactor", "jumpFactor", "destroyTime" -> -2.5f;
                case "explosionResistance" -> 0.0f;
                case "pushReaction" -> PushReaction.DESTROY;
                default -> true;
            };
            if (!expected.equals(member.get(p))) throw new AssertionError(field);
        }
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        StockRegistries.write();
        verifyProperties();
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
            result = builtins(n);
            rows.append("StackFixture\tbuiltins\t(I)I\t").append(n)
                .append("\t").append(result).append("\ttrace:").append(trace).append('\n');
            result = payload(n);
            rows.append("StackFixture\tpayload\t(I)I\t").append(n)
                .append("\t").append(result).append("\ttrace:").append(trace).append('\n');
            result = memberCodec(n);
            rows.append("StackFixture\tmemberCodec\t(I)I\t").append(n)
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
