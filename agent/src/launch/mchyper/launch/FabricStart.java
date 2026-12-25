// Fabric and Quilt door: the earliest entry point a mod gets, before any game class loads.
package mchyper.launch;

public final class FabricStart implements net.fabricmc.loader.api.entrypoint.PreLaunchEntrypoint {
    @Override public void onPreLaunch() { Boot.fromLoader("Fabric"); }
}
