// Blood deflate and inflate against the JDK's on the chunks of a real region file: content mismatches and throughput, interleaved.
import mchyper.bridge.Native; import java.io.*; import java.util.*; import java.util.zip.*;
public class ZipBench { static final sun.misc.Unsafe U=NoiseBench.U; static final long BA=U.ARRAY_BYTE_BASE_OFFSET;
 public static void main(String[] a) throws Exception { System.load(a[0]); List<byte[]> z=new ArrayList<>(), raw=new ArrayList<>();
  try(RandomAccessFile f=new RandomAccessFile(a[1],"r")){ for(int i=0;i<1024&&z.size()<200;i++){ f.seek(i*4); int l=f.readInt(); if(l==0)continue; f.seek((l>>>8)*4096L); int n=f.readInt()-1; if(f.read()!=2)continue; byte[] b=new byte[n]; f.readFully(b); z.add(b); Inflater q=new Inflater(); q.setInput(b); byte[] o=new byte[4<<20]; int m=q.inflate(o); raw.add(Arrays.copyOf(o,m)); } }
  long A=U.allocateMemory(8<<20), O=U.allocateMemory(8<<20); byte[] tmp=new byte[8<<20]; long total=0; for(byte[] r:raw) total+=r.length;
  for(int round=0;round<6;round++){ long ji=0,bi=0,jd=0,bd=0,jb=0,bb=0; int bad=0;
   for(int i=0;i<z.size();i++){ byte[] c=z.get(i), r=raw.get(i);
    long t=System.nanoTime(); Inflater q=new Inflater(); q.setInput(c); q.inflate(tmp); q.end(); ji+=System.nanoTime()-t;
    t=System.nanoTime(); U.copyMemory(c,BA,null,A,c.length); long n=Native.decompress(1,A,c.length,O,r.length); U.copyMemory(null,O,tmp,BA,r.length); bi+=System.nanoTime()-t; if(n!=r.length||!Arrays.equals(tmp,0,r.length,r,0,r.length)) bad++;
    t=System.nanoTime(); Deflater d=new Deflater(); d.setInput(r); d.finish(); jb+=d.deflate(tmp); d.end(); jd+=System.nanoTime()-t;
    t=System.nanoTime(); U.copyMemory(r,BA,null,A,r.length); n=Native.compress(1,6,A,r.length,O,8<<20); U.copyMemory(null,O,tmp,BA,n); bd+=System.nanoTime()-t; bb+=n;
    Inflater v=new Inflater(); v.setInput(tmp,0,(int)n); byte[] back=new byte[r.length+1]; int m=v.inflate(back); if(m!=r.length||!Arrays.equals(back,0,m,r,0,m)) bad++; v.end(); }
   if(round==5) System.out.printf("chunks=%d raw=%dKB mismatches=%d inflate MB/s java=%.0f blood=%.0f | deflate MB/s java=%.0f blood=%.0f | size java=%d blood=%d%n",z.size(),total>>10,bad,total*1e3/ji,total*1e3/bi,total*1e3/jd,total*1e3/bd,jb,bb); }
 } }
