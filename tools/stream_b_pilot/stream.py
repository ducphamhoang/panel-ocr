import sys,subprocess,zstandard,tarfile
URL='https://huggingface.co/datasets/Vasyanator2/cleaned_webtoon_dataset/resolve/23eead4282ed481dd1220dea2db7ccba94d5b36d/dataset.tar.zst.00.part'
LIMIT=int(float(sys.argv[1])*1e9); OUT=sys.argv[2]
p=subprocess.Popen(['curl','-sL','--fail',URL],stdout=subprocess.PIPE)
class Lim:
    def __init__(s,f,n):s.f,s.n=f,n
    def read(s,k=-1):
        if s.n<=0:return b''
        b=s.f.read(min(k,s.n) if k>0 else s.n);s.n-=len(b);return b
d=zstandard.ZstdDecompressor().stream_reader(Lim(p.stdout,LIMIT),read_across_frames=True)
t=tarfile.open(fileobj=d,mode='r|')
n=0
try:
    for m in t:
        t.extract(m,OUT);n+=1
        if m.isfile():print(m.name,m.size,flush=True)
except Exception as e: print('stopped:',type(e).__name__,e)
p.kill()
