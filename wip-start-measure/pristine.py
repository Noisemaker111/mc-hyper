# a server folder as the scorer makes it: only the libraries paper.jar lists
import zipfile,os,sys,shutil
src,dst=sys.argv[1:3]
for n in ('libraries',):
    real=os.path.realpath(f'{src}/{n}'); os.path.islink(f'{dst}/{n}') and os.unlink(f'{dst}/{n}'); shutil.rmtree(f'{dst}/{n}',ignore_errors=True)
    z=zipfile.ZipFile(f'{src}/paper.jar'); c=0
    for l in z.read('META-INF/libraries.list').decode().splitlines():
        p=l.split('\t')[2]; 
        if os.path.exists(f'{real}/{p}'): os.makedirs(os.path.dirname(f'{dst}/{n}/{p}'),exist_ok=True); os.link(f'{real}/{p}',f'{dst}/{n}/{p}') if os.stat(real).st_dev==os.stat(dst).st_dev else shutil.copy(f'{real}/{p}',f'{dst}/{n}/{p}'); c+=1
    print('libraries',c)
