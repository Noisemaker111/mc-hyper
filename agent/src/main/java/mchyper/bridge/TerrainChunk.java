// Added by patch/TerrainPatch to the game's NoiseChunk: the block position the loop is at, without the game's interpolation, and the chunk's answers from Blood.
package mchyper.bridge;

public interface TerrainChunk {
    void mchyper$terrain(Terrain t);
    void mchyper$cellX(int cell);
    void mchyper$cellYZ(int y, int z);
    void mchyper$x(int x);
    void mchyper$y(int y);
    void mchyper$z(int z);
}
