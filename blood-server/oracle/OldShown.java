// What a release before 1.13 calls each of its items, asked of its own item list. Run by old-names.ts with that
// release's server jar. Arguments are that jar's names for: its start-up class, its item class, the item list's field,
// its item stack class, and the stack's methods for the name shown and the name before translation.
// Output is `<name>\t<damage>\t<shown>\t<unlocalized>`. With a seventh argument, that jar's name for its list of
// mobs, then `<id>\t<the name its language file has it under>` for each of those.
import java.lang.reflect.*;
import java.util.*;

public class OldShown {
    public static void main(String[] a) throws Exception {
        var out = System.out;
        Class.forName(a[0]).getMethod("c").invoke(null);
        Class<?> item = Class.forName(a[1]), stack = Class.forName(a[3]);
        Object list = item.getField(a[2]).get(null);
        Method keys = Arrays.stream(list.getClass().getMethods()).filter(m -> m.getReturnType() == Set.class && m.getParameterCount() == 0).findFirst().get();
        // The list looks up both ways under names that differ by release; the way wanted is the one that gives an item.
        var names = (Set<?>) keys.invoke(list);
        Method get = null;
        for (Method m : list.getClass().getMethods())
            if (m.getParameterCount() == 1 && m.getParameterTypes()[0] == Object.class && m.getReturnType() == Object.class && item.isInstance(m.invoke(list, names.iterator().next()))) get = m;
        Constructor<?> make = stack.getConstructor(item, int.class, int.class);
        Method shown = stack.getMethod(a[4]), key = stack.getMethod(a[5]);
        for (Object name : names) for (int damage = 0; damage < 256; damage++) {
            Object s = make.newInstance(get.invoke(list, name), 1, damage);
            try {
                out.println(name.toString().substring(10) + "\t" + damage + "\t" + shown.invoke(s) + "\t" + key.invoke(s));
            } catch (InvocationTargetException e) {
                // A damage this item never has: the game itself has no name for it.
                if (!(e.getCause() instanceof IndexOutOfBoundsException)) throw e;
            }
        }
        if (a.length < 7) return;
        Class<?> mobs = Class.forName(a[6]);
        for (Object id : (Set<?>) mobs.getMethod("a").invoke(null)) out.println(id + "\t" + mobs.getMethod("a", id.getClass()).invoke(null, id));
    }
}
