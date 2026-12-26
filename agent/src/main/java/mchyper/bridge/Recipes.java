// Which recipes src/game/.../HyperRecipes may leave out of a search: those whose class was read (known-recipes.txt) and is loaded as it was read.
package mchyper.bridge;

import java.util.*;
import java.util.concurrent.ConcurrentHashMap;
import mchyper.agent.Log;

public final class Recipes {
    private Recipes() {}

    public static final Around.Part PART = new Around.Part("block-entity.recipe-search");
    /** Goes up when the game binds its tags again: what a tag holds may have changed. */
    public static volatile int tags;

    /** "class method" of each method that is as it was read. */
    private static final Set<String> READ = Collections.newSetFromMap(new ConcurrentHashMap<String, Boolean>());

    public static void read(String cls, String method) { READ.add(cls.replace('/', '.') + ' ' + method); }

    private static final ClassValue<Boolean> KNOWN = new ClassValue<Boolean>() {
        @Override protected Boolean computeValue(Class<?> c) { return own(c, "matches") && own(c, "getIngredients"); }
    };

    /** Whether the nearest class that has this method is one that was read. */
    private static boolean own(Class<?> c, String method) {
        try {
            for (Class<?> k = c; k != null && k != Object.class; k = k.getSuperclass())
                for (java.lang.reflect.Method m : k.getDeclaredMethods()) if (m.getName().equals(method)) return READ.contains(k.getName() + ' ' + method);
        } catch (LinkageError hidden) { /* a class of a mod that is not there */ }
        return false;
    }

    /** Whether a recipe of this class can only match when each item held is one its ingredients take. */
    public static boolean read(Class<?> recipe) { return KNOWN.get(recipe); }

    public static boolean value(Class<?> v) { return READ.contains(v.getName() + " getItems"); }

    private static int logged;

    public static void built(int recipes, int unread, int items, long nanos, boolean useless, String who) {
        if (logged++ < 60) Log.info("recipes: " + recipes + " by " + items + " items in " + nanos / 1000 + " us" + (unread == 0 ? "" : ", " + unread + " always tried " + (who.length() > 400 ? who.substring(0, 400) : who)) + (useless ? "; too many unread, the whole list is tried" : ""));
    }
}
