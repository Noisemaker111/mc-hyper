import java.nio.file.Files;
import java.nio.file.Path;
import net.minecraft.SharedConstants;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;

// Use original 1.21.1 methods for construction, mutation, copies and identity.
// Both Rust executors replay the very same method bodies below.
public final class StackFixture {
    static int trace;

    public static int snapshot() { return trace; }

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

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        var rows = new StringBuilder();
        for (String method : new String[]{"spend", "counted"}) {
            for (int n : new int[]{3, 1, 0, 65, -2, Integer.MAX_VALUE}) {
                int result = method.equals("spend") ? spend(n) : counted(n);
                rows.append("StackFixture\t").append(method).append("\t(I)I\t").append(n)
                    .append("\t").append(result).append("\ttrace:").append(trace).append('\n');
            }
        }
        Files.writeString(Path.of("stack.tsv"), rows);
    }
}
