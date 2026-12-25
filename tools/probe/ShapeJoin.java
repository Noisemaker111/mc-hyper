// The game's own collision-shape joins, which block state caching runs for every state: the largest part of a
// modded boot. Build against the patched server jar and its libraries, then run the jar on a JDK and with
// `blood-jvm run-pack --pack <dir with server.jar and libraries/>`; it prints hits= and ms=.
import net.minecraft.world.phys.shapes.*;

public class ShapeJoin {
    public static void main(String[] args) {
        long hits = 0;
        Shapes.joinIsNotEmpty(Shapes.block(), Shapes.box(0, 0, 0, 1, 0.5, 1), BooleanOp.ONLY_FIRST);
        long start = System.nanoTime();
        for (int round = 0; round < 30000; round++) {
            double a = (round % 7) / 16.0, b = 0.5 + (round % 5) / 16.0;
            VoxelShape s = Shapes.or(Shapes.box(a, 0, a, b, 0.5, b), Shapes.box(0.25, 0.5, 0.25, 0.75, 1, 0.75));
            if (Shapes.joinIsNotEmpty(s, Shapes.block(), BooleanOp.ONLY_SECOND)) hits++;
            if (Shapes.joinIsNotEmpty(Shapes.block(), s, BooleanOp.ONLY_FIRST)) hits++;
        }
        System.out.println("hits=" + hits);
        System.err.println("ms=" + (System.nanoTime() - start) / 1000000);
    }
}
