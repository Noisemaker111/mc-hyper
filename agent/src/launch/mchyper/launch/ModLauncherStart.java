// Forge 1.13+ and NeoForge door: ModLauncher finds this service in mods/ and loads it before the game layer exists. It transforms nothing itself.
package mchyper.launch;

import cpw.mods.modlauncher.api.IEnvironment;
import java.util.Collections;
import java.util.List;
import java.util.Set;

public final class ModLauncherStart implements cpw.mods.modlauncher.api.ITransformationService {
    @Override public String name() { return "mchyper"; }
    @Override public void onLoad(IEnvironment env, Set<String> others) { Boot.fromLoader("ModLauncher"); }
    @Override public void initialize(IEnvironment env) {}
    @Override public List transformers() { return Collections.emptyList(); }
}
