# Makes words.bin (the game's English texts, from the player's own installed game): count, then key+place pairs in order, then texts.
import sys,os,struct,zlib,glob
G=globals().get('GAME') or sys.argv[1]; out=os.environ['USERPROFILE']+'/SimsCouch/words.bin'; T={}
def unref(d):
    # the older packing: copy runs from what was already unpacked
    big=d[0]&0x80; n=int.from_bytes(d[2:6 if big else 5],'big'); i=6 if big else 5; o=bytearray()
    while i<len(d):
        a=d[i]
        if a<0x80: b=d[i+1]; i+=2; lit=a&3; c=((a&0x1c)>>2)+3; off=((a&0x60)<<3)+b+1
        elif a<0xc0: b,e=d[i+1],d[i+2]; i+=3; lit=b>>6; c=(a&0x3f)+4; off=((b&0x3f)<<8)+e+1
        elif a<0xe0: b,e,g=d[i+1],d[i+2],d[i+3]; i+=4; lit=a&3; c=((a&0xc)<<6)+g+5; off=((a&0x10)<<12)+(b<<8)+e+1
        elif a<0xfc: i+=1; lit=((a&0x1f)<<2)+4; c=0; off=0
        else: i+=1; lit=a&3; c=0; off=0
        o+=d[i:i+lit]; i+=lit
        if c:
            p=len(o)-off
            if off>=c: o+=o[p:p+c]
            else:
                for k in range(c): o.append(o[p+k])
        if a>=0xfc: break
    assert len(o)==n,(len(o),n); return bytes(o)
def rows(p):
    f=open(p,'rb').read(); n,=struct.unpack_from('<I',f,36); at,=struct.unpack_from('<Q',f,64)
    if not n: return
    fl,=struct.unpack_from('<I',f,at); at+=4; same=[None]*4
    for i in range(3):
        if fl>>i&1: same[i],=struct.unpack_from('<I',f,at); at+=4
    for _ in range(n):
        v=[]
        for i in range(3):
            if same[i] is None: x,=struct.unpack_from('<I',f,at); at+=4
            else: x=same[i]
            v.append(x)
        lo,pos,size,mem=struct.unpack_from('<IIII',f,at); at+=16; c=0
        if size>>31: c,_=struct.unpack_from('<HH',f,at); at+=4
        size&=0x7fffffff
        if v[0]!=0x220557DA: continue
        d=f[pos:pos+size]; yield zlib.decompress(d) if c==0x5a42 else unref(d) if c==0xffff else d
for p in [G+'/Data/Client/Strings_ENG_US.package']+sorted(glob.glob(G+'/Delta/*/Strings_ENG_US.package')):
    try:
        for d in rows(p):
            if d[:4]!=b'STBL': continue
            n,=struct.unpack_from('<Q',d,7); o=21
            for _ in range(n):
                k,_f,l=struct.unpack_from('<IBH',d,o); o+=7; T[k]=d[o:o+l]; o+=l
    except Exception as e: print(p,e)
txt=bytearray()
ks=sorted(T); a=bytearray()
for k in ks: a+=struct.pack('<II',k,len(txt)); txt+=T[k]+b'\0'
assert ks
open(out+'.t','wb').write(struct.pack('<I',len(ks))+a+txt); os.replace(out+'.t',out); print(len(ks),'texts',os.path.getsize(out)>>20,'MB')
