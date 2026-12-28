import gzip,glob,collections,os,sys
b=os.getcwd()+'/truth-pack/server-numbers/recorded/'
al=collections.Counter(); names=collections.defaultdict(set); meth={}
for l in gzip.open(b+'list.tsv.gz','rt'):
    p=l.rstrip('\n').split('\t'); al[p[0]]+=1; names[p[0]].add(p[1]); meth.setdefault(p[0],p[1:])
as_=collections.defaultdict(set)
for f in glob.glob(b+'*.asked.gz'):
    for l in gzip.open(f,'rt'):
        if l[0]=='Q':
            t=l[2:].split(' ')[0].strip().replace('~',' '); [as_[o.partition('/')[0]].add(o.partition('/')[2]) for o in __import__('re').split(r'\+(?=[\w-]+/)',t)]
print(sum(al.values()),'listed',sum(len(v) for v in as_.values()),'asked',len(al),'families')
for k,n in al.most_common():
    a=len(as_[k]&names[k])
    if a==0 or '-a' in sys.argv and a<n: print(f"{k:38}{a:5}/{n:5}  {' | '.join(meth[k])[:80]}")
