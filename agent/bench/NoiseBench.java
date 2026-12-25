// Blood octave noise against the real game's PerlinNoise: raw-bit mismatches and time, interleaved in one JVM.
import mchyper.bridge.Native;
import net.minecraft.world.level.levelgen.synth.*;
import net.minecraft.world.level.levelgen.*;
import java.lang.reflect.*;
public class NoiseBench {
  static final sun.misc.Unsafe U; static { try { Field f=sun.misc.Unsafe.class.getDeclaredField("theUnsafe"); f.setAccessible(true); U=(sun.misc.Unsafe)f.get(null);} catch(Exception e){throw new Error(e);} }
  static Object get(Object o,String n) throws Exception { Field f=o.getClass().getDeclaredField(n); f.setAccessible(true); return f.get(o); }
  public static void main(String[] a) throws Exception {
    System.load(a[0]);
    PerlinNoise pn=PerlinNoise.create(new XoroshiroRandomSource(12345L), -9, 1.0,1.0,0.0,1.0,1.0,1.0,0.5,1.0);
    ImprovedNoise[] lv=(ImprovedNoise[])get(pn,"noiseLevels"); java.util.List<Double> amps=(java.util.List<Double>)get(pn,"amplitudes");
    double in=(Double)get(pn,"lowestFreqInputFactor"), vf=(Double)get(pn,"lowestFreqValueFactor");
    long T=U.allocateMemory(8*6*16), P=U.allocateMemory(256*16); int c=0;
    for(int i=0;i<lv.length;i++){ if(lv[i]!=null){ double[] h={in,amps.get(i),vf,lv[i].xo,lv[i].yo,lv[i].zo}; for(int k=0;k<6;k++)U.putDouble(T+8*(c*6+k),h[k]); byte[] p=(byte[])get(lv[i],"p"); for(int k=0;k<256;k++)U.putByte(P+c*256+k,p[k]); c++; } in*=2; vf/=2; }
    for (int n : new int[]{5, 49, 1225}) {
      double[][] q=new double[3][n]; java.util.Random r=new java.util.Random(7);
      for(int i=0;i<n;i++){ q[0][i]=(r.nextInt(60000)-30000)*0.25*(i%9==0?1e5:1); q[1][i]=r.nextInt(384)-64; q[2][i]=(r.nextInt(60000)-30000)*0.25; }
      long X=U.allocateMemory(8L*n),Y=U.allocateMemory(8L*n),Z=U.allocateMemory(8L*n),O=U.allocateMemory(8L*n);
      double[] j=new double[n], b=new double[n]; long bestJ=Long.MAX_VALUE,bestB=Long.MAX_VALUE; int reps=6000000/n/ c;
      for(int round=0;round<12;round++){
        long t=System.nanoTime(); for(int k=0;k<reps/12;k++) for(int i=0;i<n;i++) j[i]=pn.getValue(q[0][i],q[1][i],q[2][i]); long t1=System.nanoTime();
        for(int k=0;k<reps/12;k++){ for(int i=0;i<n;i++){U.putDouble(X+8L*i,q[0][i]);U.putDouble(Y+8L*i,q[1][i]);U.putDouble(Z+8L*i,q[2][i]);} Native.octaves(T,c*6,P,c*256,1.0,X,n,Y,n,Z,n,O,n); for(int i=0;i<n;i++) b[i]=U.getDouble(O+8L*i);} long t2=System.nanoTime();
        bestJ=Math.min(bestJ,t1-t); bestB=Math.min(bestB,t2-t1); }
      int bad=0; for(int i=0;i<n;i++) if(Double.doubleToRawLongBits(j[i])!=Double.doubleToRawLongBits(b[i])) bad++;
      double d=(double)(reps/12)*n*c;
      System.out.printf("noise n=%d octaves=%d mismatches=%d java=%.1f ns/octave blood=%.1f ns/octave %.2fx%n",n,c,bad,bestJ/d,bestB/d,(double)bestJ/bestB);
    }
  }
}
