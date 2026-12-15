// Java 9+ transformer (compiled with --release 9, loaded only on 9+): same as Agent.Transformer, plus it lets a named module read mchyper.bridge before patching code in it.
package mchyper.agent;

import java.lang.instrument.ClassFileTransformer;
import java.security.ProtectionDomain;
import java.util.Collections;
import java.util.Set;

public final class ModuleTransformer implements ClassFileTransformer {
    private static final Module BRIDGE = ModuleTransformer.class.getModule();

    @Override
    public byte[] transform(Module module, ClassLoader loader, String name, Class<?> redefined, ProtectionDomain pd, byte[] bytes) {
        return Agent.transform(loader, name, pd, bytes, () -> {
            if (module == null || !module.isNamed() || module.canRead(BRIDGE)) return true;
            try {
                Agent.inst.redefineModule(module, Set.of(BRIDGE), Collections.emptyMap(), Collections.emptyMap(), Collections.emptySet(), Collections.emptyMap());
                return module.canRead(BRIDGE);
            } catch (Throwable t) {
                Log.info("cannot add read edge from " + module + ": " + t);
                return false;
            }
        });
    }

    @Override
    public byte[] transform(ClassLoader loader, String name, Class<?> redefined, ProtectionDomain pd, byte[] bytes) {
        return Agent.transform(loader, name, pd, bytes, Agent.ALWAYS);
    }
}
