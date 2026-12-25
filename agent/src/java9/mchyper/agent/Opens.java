// Java 9+: opens a game module's package to the bridge, so it can read the private fields the game's own code reads.
package mchyper.agent;

import java.util.Collections;

public final class Opens {
    private Opens() {}

    public static void open(Class<?> target, Class<?> to) {
        Module m = target.getModule();
        String pkg = target.getPackageName();
        Module us = to.getModule();
        if (!m.isNamed() || m.isOpen(pkg, us)) return;
        Agent.inst.redefineModule(m, Collections.emptySet(), Collections.emptyMap(),
            Collections.singletonMap(pkg, Collections.singleton(us)), Collections.emptySet(), Collections.emptyMap());
    }
}
