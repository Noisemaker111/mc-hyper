// Forge 1.12.2 (LaunchWrapper / Java 8) door: discovered from mods/ via FMLCorePlugin in MANIFEST.MF.
// Requires no -javaagent and no jdk.attach — registers ForgeLegacyTransformer directly on LaunchClassLoader.
package mchyper.launch;

import java.util.Map;
import net.minecraftforge.fml.relauncher.IFMLLoadingPlugin;

public final class ForgeLegacyStart implements IFMLLoadingPlugin {
    @Override public String[] getASMTransformerClass() { return new String[] { "mchyper.launch.ForgeLegacyTransformer" }; }
    @Override public String getModContainerClass() { return null; }
    @Override public String getSetupClass() { return null; }
    @Override public void injectData(Map<String, Object> data) {}
    @Override public String getAccessTransformerClass() { return null; }
}
