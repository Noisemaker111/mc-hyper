// Bridge interface added to Climate$Sampler by patch/SamplerPatch.
package mchyper.bridge;

public interface ClimateSampler {
    Object mchyper$stock(int qx, int qy, int qz);
    Object mchyper$compiled();
    void mchyper$compiled(Object c);
}
