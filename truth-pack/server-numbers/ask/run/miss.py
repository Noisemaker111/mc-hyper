import gzip,sys,re,os
a=set(l.split(' ')[1] for l in gzip.open('/var/tmp/rec/out/%s.asked.gz'%sys.argv[1],'rt') if l[0]=='Q')
a={x.strip().replace('~',' ') for x in a}
n={}
for l in gzip.open('truth-pack/server-numbers/recorded/list.tsv.gz','rt'):
    p=l.rstrip('\n').split('\t')
    if re.match(sys.argv[2]+'$',p[0]): n[p[0]+'/'+p[1]]=p[2:]
m={}
for k in n:
    if k not in a: m.setdefault(k.split('/')[0],[]).append(k.split('/',1)[1])
for f,v in m.items(): print(f,len(v),' '.join(v)[:700])
print('asked but not listed:',sorted(a-set(n))[:40])
