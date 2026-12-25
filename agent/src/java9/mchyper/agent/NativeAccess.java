// Java 22+: enables native access for the agent's own (bootstrap unnamed) module only, so System.load of libmchyper.so prints no JEP 472 warning to the server log.
package mchyper.agent;

import java.lang.instrument.Instrumentation;
import java.lang.reflect.Method;
import java.util.Collections;
import java.util.Map;
import java.util.Set;

public final class NativeAccess {
    private NativeAccess() {}

    /** Returns what happened, for the log; never throws. */
    public static String enable(Instrumentation inst) {
        try {
            Module self = NativeAccess.class.getModule();
            // bridge/Native reads direct buffer addresses through sun.nio.ch.DirectBuffer.
            inst.redefineModule(Object.class.getModule(), Collections.emptySet(),
                Collections.singletonMap("sun.nio.ch", Collections.singleton(self)), Collections.emptyMap(), Collections.emptySet(), Collections.emptyMap());
            // bridge/NbtStreams looks behind a DataInputStream to the chunk it reads (FilterInputStream.in).
            inst.redefineModule(Object.class.getModule(), Collections.emptySet(), Collections.emptyMap(),
                Collections.singletonMap("java.io", Collections.singleton(self)), Collections.emptySet(), Collections.emptyMap());
            Method impl;
            try {
                impl = Module.class.getDeclaredMethod("implAddEnableNativeAccess");
            } catch (NoSuchMethodException e) {
                return "buffer addresses readable; native access needs nothing on this Java";
            }
            Module base = Object.class.getModule();
            Map<String, Set<Module>> opens = Collections.singletonMap("java.lang", Collections.singleton(self));
            inst.redefineModule(base, Collections.emptySet(), Collections.emptyMap(), opens, Collections.emptySet(), Collections.emptyMap());
            impl.setAccessible(true);
            impl.invoke(self);
            return "enabled for the agent's module only";
        } catch (Throwable t) {
            return "could not enable (" + t + "); Java may print a native-access warning";
        }
    }
}
