#!/usr/bin/env python3
# Copyright (C) 2027 AQUILA contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""How the recordings in plugins/aq-suite/assets/players were made. Kept as it was used; its comments are in Italian.

pack.py <folder of cuts> [voice...] [--scrivi] [--insieme name] [--con folder/voice] [--giri rounds] [--fino seconds] [--modo way] [--note]

A folder of cuts holds `banco.json` (one line for every take: voice, way of playing, key, strength, round, where its attack and its loop
are) and `suoni/*.flac`, cut out of VSCO 2 Community Edition and the Versilian Community Sample Library (CC0). For every voice it writes
one `.takes` file (four Ogg Vorbis streams behind a small header, decoded at once by the player) and a `.txt` that says where each take
begins. On the way, held notes are kept steady in level and pitch (the vibrato stays), both microphones are brought in phase, loops are
made three seconds long where the sound is most like itself, tremolos and rolls get one, every take is measured for its true pitch and
brought to the same loudness, and takes that carry the name of another note are put right or left out."""
import sys, os, json, io, struct, numpy as np, soundfile as sf
from scipy.signal import resample_poly, lfilter, fftconvolve, butter, sosfiltfilt, hilbert
from fractions import Fraction
R=os.environ.get("AQUILA_WORK",os.path.join(os.path.dirname(os.path.abspath(__file__)),"..","..","..")); arg=sys.argv[1:]; W="--scrivi" in arg; INS=None
if "--insieme" in arg: k=arg.index("--insieme"); INS=arg[k+1]; del arg[k:k+2]
CON=[]   # --con cartella/voce: una voce di un'altra cartella nello stesso file
while "--con" in arg: k=arg.index("--con"); CON.append(arg[k+1].split("/")); del arg[k:k+2]
GIRI=FINO=None   # quante volte la stessa nota al massimo, e dopo quanti secondi una corda che suona ancora si spegne piano
if "--giri" in arg: k=arg.index("--giri"); GIRI=int(arg[k+1]); del arg[k:k+2]
MODO=None
if "--modo" in arg: k=arg.index("--modo"); MODO=arg[k+1]; del arg[k:k+2]
if "--fino" in arg: k=arg.index("--fino"); FINO=float(arg[k+1]); del arg[k:k+2]
A=[a for a in arg if not a.startswith("--")]; Q=0.62; PARTI=4; SR=44100; PAD=32
D=f"{R}/risultati/ds-suoni/{A[0]}"; V=A[1:]; O=f"{R}/codice/plugins/aq-suite/assets/players"
# Prese che nella raccolta hanno il nome di un'altra lamella.
TOLTI={"kalimba-kenya-pluck-068-f1-g2.flac"}
righe=[r for r in json.load(open(D+"/banco.json")) if r["file"] not in TOLTI]; voci=[]
for c,v in CON: righe+=[{**r,"file":f"../../{c}/suoni/{r['file']}"} for r in json.load(open(f"{R}/risultati/ds-suoni/{c}/banco.json")) if r["voce"]==v]; V+=[v] if V else []
for r in righe:
    if r["voce"] not in voci: voci.append(r["voce"])
def orecchio(x):
    b1,a1=[1.5308412300503478,-2.6509799951547297,1.169079079921587],[1,-1.6636551132560204,0.7125954280732254]; b2,a2=[1,-2,1],[1,-1.9891696736297957,0.9891990357870394]
    return lfilter(b2,a2,lfilter(b1,a1,x,axis=0),axis=0)
def rms(x): return float(np.sqrt((x**2).mean()+1e-18))
def anello(x,a,b,corto,libero):
    """Un anello nuovo fra a e circa a+corto secondi, dove il suono somiglia di piu' a quello prima di a. Restituisce (x, a, b, quanto somiglia)."""
    n=int((.150 if libero else .070)*SR); a=max(a,n+8); lo=a+int((corto-.5)*SR); hi=min(b,a+int((corto+.5)*SR))
    if hi-lo<int(.05*SR): lo=max(a+int(.35*SR),hi-int(.5*SR))
    if hi<=lo: return None
    m=x.mean(1); t=m[a-n:a]; z=m[lo-n:hi]; c=fftconvolve(z,t[::-1],mode="valid"); e=np.sqrt(np.maximum(np.convolve(z**2,np.ones(n),mode="valid"),1e-12)*(t**2).sum()); c=c/e
    k=int(np.argmax(c)) if not libero else int(np.argmax(c-np.abs(20*np.log10(np.sqrt(np.convolve(z**2,np.ones(n),mode="valid")/n+1e-12)/(rms(t)+1e-9)))*.02))
    q=float(c[k]); b=lo+k; y=x[:b].copy(); w=np.linspace(0,1,n)[:,None]
    if libero: y*= 10**(np.interp(np.arange(b),[0,a,b],[0,0,-20*np.log10(rms(y[b-n:b])/(rms(y[a-n:a])+1e-9)+1e-9)])/20)[:,None]
    u,v=(1-w,w) if q>.75 else (np.cos(w*np.pi/2),np.sin(w*np.pi/2)); y[b-n:b]=u*y[b-n:b]+v*y[a-n:a]
    return np.concatenate([y,y[a:a+PAD+8]]),a,b,q
def altezza(x,nota,da,a):
    """Di quanti centesimi un suono e' sopra (o sotto) la sua nota: l'autocorrelazione vicino a un periodo, poi vicino a molti."""
    m=x[da:a].mean(1); f=440*2**((nota-69)/12); T=SR/f; n=int(max(.060*SR,10*T)); v=[]
    m=sosfiltfilt(butter(2,[max(25,f*.6),min(f*9,.45*SR)],"bp",fs=SR,output="sos"),m) if len(m)>200 else m
    for k in range(0,max(1,len(m)-2*n),max(n//2,int(.04*SR))):
        w=m[k:k+2*n]
        if len(w)<2*n: break
        def picco(c,giro):
            lo=int(c*(1-giro))-1; hi=int(c*(1+giro))+2; L=np.arange(lo,hi); u=w[:n]; r=np.array([(u*w[l:l+n]).sum()/np.sqrt((u**2).sum()*(w[l:l+n]**2).sum()+1e-20) for l in L]); i=int(np.argmax(r))
            if i in (0,len(r)-1): return None
            d=(r[i-1]-r[i+1])/(2*(r[i-1]-2*r[i]+r[i+1])+1e-20); return L[i]+d,r[i]
        p=picco(T,.065)
        if not p or p[1]<.55: continue
        M=max(1,int(min(n*.9/p[0],8))); q=picco(p[0]*M,.45/M*.5) if M>1 else p
        if q and q[1]>.5: p=(q[0]/M,q[1])
        v.append(1200*np.log2(T/p[0]))
    return (float(np.median(v)),len(v)) if len(v)>=3 else (None,len(v))
def liscia(v,sec):
    w=np.hanning(max(3,int(sec*SR/HOP)|1)); return np.convolve(np.pad(v,len(w)//2,mode="edge"),w/w.sum(),mode="valid")
HOP=64
def deriva(x,nota,att):
    """Quanto l'intonazione si sposta piano piano dentro una nota lunga, in centesimi, ogni HOP campioni: il vibrato resta fuori."""
    f=440*2**((nota-69)/12); m=x.mean(1); meglio=None
    for k in (1,2,3):
        if f*k*1.1>.45*SR: break
        y=sosfiltfilt(butter(2,[f*k*2**(-1.3/12),f*k*2**(1.3/12)],"bp",fs=SR,output="sos"),m); e=(y**2).mean()
        if meglio is None or e>2*meglio[0]: meglio=(e,k,y)
    e,k,y=meglio; n=int(2**np.ceil(np.log2(len(y)))); h=hilbert(y,n)[:len(y)]; w=np.angle(h[1:]*np.conj(h[:-1]))*SR/(2*np.pi); a=np.abs(h[1:])**2
    t=len(w)//HOP; wa=(w*a)[:t*HOP].reshape(t,HOP).sum(1); aa=a[:t*HOP].reshape(t,HOP).sum(1)+1e-20
    c=1200*np.log2(np.maximum(liscia(wa,.5)/liscia(aa,.5),1)/(f*k)); c=np.clip(c,-70,70); g=min(att//HOP+int(.12*SR/HOP),t-1); c[:g]=c[g]; return c
def volume(x,att,b):
    """Di quanti dB alzare o abbassare, ogni HOP campioni, perche' una nota lunga non salga e non scenda da sola."""
    # Ogni canale per conto suo, cosi' il suono non passa da una parte all'altra mentre dura.
    y=orecchio(x); t=len(y)//HOP; i,j=att//HOP,max(att//HOP+4,b//HOP); e=(y[:t*HOP]**2).reshape(t,HOP,-1).mean(1); m=np.median(10*np.log10(liscia(e.mean(1),.35)+1e-14)[i:j]); o=[]
    for c in range(e.shape[1]): g=np.clip(.85*(m-10*np.log10(liscia(e[:,c],.35)+1e-14)),-12,12); k=min(i+int(.10*SR/HOP),t-1); g[:k]=g[k]; o.append(liscia(g,.10))
    return np.stack(o,1)
def raddrizza(x,nota,att,a,b,intonata):
    """Una nota lunga che sta ferma: di volume sempre, d'intonazione se ne ha una."""
    v=volume(x,att,b); x=x*10**(np.stack([np.interp(np.arange(len(x)),np.arange(len(v))*HOP+HOP/2,v[:,c]) for c in range(v.shape[1])],1)/20)
    if not intonata: return x,att,a,b,0.0
    c=deriva(x,nota,att); passo=2**(-.9*np.interp(np.arange(int(len(x)*1.06)),np.arange(len(c))*HOP+HOP/2,c)/1200); p=np.concatenate([[0],np.cumsum(passo)[:-1]]); p=p[p<len(x)-1]
    q=resample_poly(x,4,1,axis=0); q=np.pad(q,((4,8),(0,0))); i=np.floor(p*4).astype(int); f=(p*4-i)[:,None]; i+=4; A,B,C,E=q[i-1],q[i],q[i+1],q[i+2]; y=((((.5*(E-A)+1.5*(B-C))*f+(A-2.5*B+2*C-.5*E))*f+.5*(C-A))*f+B)
    qui=lambda n:int(np.searchsorted(p,n)); return y,qui(att),qui(a),min(qui(b),len(y)-1),float(np.abs(c[att//HOP:b//HOP]).max() if b>att else 0)
BASSI=("upright","flat","growl"); CORDE=BASSI+("concert-harp","folk-harp","dan-tranh","strumstick","psaltery"); FERME=("tubular-bells","timpani")
def altezza_colpo(x,nota,voce):
    """(nota, centesimi) di un suono pizzicato o battuto: il picco vicino alla sua nota. Se li' non c'e' niente, e' un'altra nota."""
    m=x.mean(1); y=m[int(.05*SR):int(.6*SR)]
    if len(y)<int(.10*SR): y=m[int(.02*SR):]
    S=np.abs(np.fft.rfft(y*np.hanning(len(y)),1<<18)); fr=np.fft.rfftfreq(1<<18,1/SR); f0=440*2**((nota-69)/12)
    def picco(lo,hi):
        i=(fr>=lo)&(fr<=hi); k=np.where(i)[0]; return (fr[k[np.argmax(S[k])]],S[k].max()) if len(k) else (lo,0.0)
    v=[(k,)+picco(k*f0*2**(-.9/12),k*f0*2**(.9/12)) for k in ((1,2,3) if voce in CORDE else (1,))]; top=picco(.62*f0,1.62*f0)
    # Un'altra lamella (o corda) suona piu' forte della sua: e' quella che si sente.
    if v[0][2]<top[1]*.5 and max(w[2] for w in v)<top[1]*.6:
        n=69+12*np.log2(top[0]/440); return int(round(n)),100*(n-round(n))
    g=max(w[2] for w in v); v=[w for w in v if w[2]>.15*g]; return nota,float(sum(w[2]*1200*np.log2(w[1]/(w[0]*f0)) for w in v)/sum(w[2] for w in v))
def altezza_basso(x,nota):
    """(centesimi, quanto poco vanno d'accordo) di una corda grave, dai suoi primi cinque armonici quando si e' calmata: la fondamentale da sola inganna."""
    m=x.mean(1); y=m[int(.25*SR):int(.9*SR)]; f0=440*2**((nota-69)/12); S=np.abs(np.fft.rfft(y*np.hanning(len(y)),1<<18)); fr=np.fft.rfftfreq(1<<18,1/SR); v=[]
    for k in range(1,6):
        i=np.where((fr>=k*f0*2**(-.6/12))&(fr<=k*f0*2**(.6/12)))[0]; q=i[np.argmax(S[i])]; v.append((1200*np.log2(fr[q]/(k*f0)),S[q]))
    top=max(w for _,w in v); v=sorted((c,w**.5) for c,w in v if w>top*10**(-30/20)); t=sum(w for _,w in v); a=0
    for c,w in v:
        a+=w
        if a>=t/2: break
    return float(c),float(sum(w*abs(d-c) for d,w in v)/t)
def in_fase(x,nota,da,a,intonata):
    """I due microfoni insieme: se uno arriva mezzo giro dopo l'altro, in mono la nota sparisce. Sposta il secondo di meno di un millesimo."""
    u,v=x[da:a,0],x[da:a,1]; n=len(u); L=int(min(44,(SR/(440*2**((nota-69)/12)))/2+2)) if intonata else 40
    if n<4*L or np.abs(u-v).max()<1e-5: return x,1.0,1.0
    c=lambda k:float((u[L:n-L]*v[L+k:n-L+k]).sum()/np.sqrt((u[L:n-L]**2).sum()*(v[L+k:n-L+k]**2).sum()+1e-20)); p=c(0)
    if p>.6: return x,p,p
    k=max(range(-L,L+1),key=c); q=c(k); y=x.copy(); y[:,1]=np.roll(x[:,1],-k)
    if k>0: y[-k:,1]=0
    elif k<0: y[:-k,1]=0
    # Quello che ancora si oppone si avvicina al primo.
    if q<.35: w=min(.6,(.35-q)*1.2); y[:,1]=(1-w)*y[:,1]+w*y[:,0]; q=.35
    return y,p,q
LUNGHE=("sus","nv","vib","susvib","mute","straight")
def prepara(r):
    x,sr=sf.read(f"{D}/suoni/{r['file']}",dtype="float64",always_2d=True); x=x[:,:2]; k=sr/SR; a,b=(r["anello"] or [0,0]); att=r["attacco"]
    if r["anello"]: x=x[:b+int(PAD*k)+8]
    if sr!=SR: q=Fraction(SR,sr).limit_denominator(1000); x=resample_poly(x,q.numerator,q.denominator,axis=0); a,b,att=[int(round(n/k)) for n in (a,b,att)]
    nota=""
    if r["anello"] and r["articolazione"] in LUNGHE:
        x,att,a,b,storta=raddrizza(x,r["nota"],att,a,b,r["intonato"]); y=anello(x,a,b,min(3.0,(b-a)/SR),False)
        if y: x,a,b,q=y; nota=f"{q:.2f}" if q<.72 or storta>15 else ""
    elif not r["anello"] and r["articolazione"] in ("trem","roll") and len(x)>int(1.2*SR):
        y=anello(x,min(att+int(.25*SR),len(x)//3),len(x)-int(.12*SR),3.0,True)
        if y: x,a,b,_=y; nota=f"libero {y[3]:.2f}"
    if FINO and not r["anello"] and len(x)>int(FINO*SR): n=int(FINO*SR); f=int(.5*SR); x=x[:n].copy(); x[-f:]*=(np.cos(np.linspace(0,np.pi,f))*.5+.5)[:,None]
    return x,a,b,att,nota
def scrivi(pezzi,mono):
    ch=1 if mono else 2; tot=sum(len(p)+2*PAD for p in pezzi)+PAD; gruppi=[[np.zeros((PAD,ch))]]; fatti=0
    for x in pezzi:
        if len(gruppi)<PARTI and fatti>=tot*len(gruppi)/PARTI: gruppi.append([])
        gruppi[-1]+=[(x[:,:1] if mono else (x if x.shape[1]==2 else np.repeat(x,2,1))),np.zeros((2*PAD,ch))]; fatti+=len(x)+2*PAD
    blocchi=[]
    for g in gruppi:
        t=np.concatenate(g); m=io.BytesIO()
        with sf.SoundFile(m,"w",SR,ch,format="OGG",subtype="VORBIS",compression_level=Q) as f:
            for i in range(0,len(t),16384): f.write(t[i:i+16384].astype("float32"))   # a pezzi: libsndfile cade se arriva tutto insieme
        blocchi.append((len(t),m.getvalue()))
    return b"AQTK"+struct.pack("<II",ch,len(blocchi))+b"".join(struct.pack("<II",n,len(d)) for n,d in blocchi)+b"".join(d for _,d in blocchi)
tot=0; tutti=[]; ind=[]; at=PAD; mono=True; sec=0
def chiudi(nome):
    global tot,tutti,ind,at,mono,sec
    d=scrivi(tutti,mono); tot+=len(d); print(f"{nome:18} {len(tutti):4} suoni {sec:6.0f} s {1 if mono else 2} can. {len(d)//1024:6} kB",flush=True)
    if W:
        os.makedirs(O,exist_ok=True); open(f"{O}/{nome}.takes","wb").write(d); open(f"{O}/{nome}.txt","w").write("".join(" ".join(i)+"\n" for i in ind))
    tutti=[]; ind=[]; at=PAD; mono=True; sec=0
for v in voci:
    if V and v not in V: continue
    rr=sorted([r for r in righe if r["voce"]==v and (GIRI is None or r["giro"]<=GIRI) and (MODO is None or r["articolazione"]==MODO)],key=lambda r:(r["articolazione"],r["nota"],r["forza"],r["giro"])); note=[]; storti=0; opposti=0
    for r in rr:
        x,a,b,att,nota=prepara(r)
        if nota: note.append(f"{r['articolazione']}{r['nota']}:{nota}")
        if x.shape[1]==2 and np.abs(x[:,0]-x[:,1]).max()>1e-4: mono=False
        # Al centro: chi suonava stava ora piu' da una parte ora piu' dall'altra
        if x.shape[1]==2:
            w=orecchio(x)[min(att,b-1000):b] if b else orecchio(x)[:int(.5*SR)]; l,d=np.sqrt((w**2).mean(0)+1e-15); m=np.sqrt(l*d); x=x*np.array([m/l,m/d]); sbil=abs(20*np.log10(l/d)); storti+=sbil>3
            x,prima,dopo=in_fase(x,r["nota"],*( (min(att,b-3000),b) if b else (0,min(len(x),int(.6*SR))) ),r["intonato"]); opposti+=prima<.2
        cent=r["cent"]; nota_vera=r["nota"]
        if r["intonato"]:
            if r["articolazione"] in LUNGHE and b: c=float(np.mean(deriva(x,r["nota"],att)[att//HOP:b//HOP]))
            elif v in BASSI:
                c,male=altezza_basso(x,r["nota"])
                if male>14: note.append(f"{r['articolazione']}{r['nota']}.{r['forza']}.{r['giro']} non e' una nota pulita (tolto)"); continue
            elif r["articolazione"] in ("pluck","mallet"): nota_vera,c=(r["nota"],cent) if v in FERME else altezza_colpo(x,r["nota"],v)
            else: c=altezza(x,r["nota"],min(att,b-2000) if b else int(.03*SR),b if b else min(len(x),int(.6*SR)))[0]
            if nota_vera!=r["nota"]:
                note.append(f"{r['articolazione']}{r['nota']}.{r['forza']}.{r['giro']} E' UN {nota_vera}"); cent=c
                if sum(q["nota"]==r["nota"] and q["articolazione"]==r["articolazione"] for q in rr)>1: note[-1]+=" (tolto)"; continue
            elif c is not None and abs(c-cent)>6: note.append(f"{r['articolazione']}{r['nota']}.{r['forza']}: {cent:+.0f} -> {c:+.0f}"); cent=c
        y=orecchio(x); w=y[min(att,b-1000):b] if b else None
        # Un colpo e' forte quanto il suo decimo di secondo piu' forte.
        D1=int(.1*SR); loud=10*np.log10((w**2).mean(0).sum()/x.shape[1]+1e-12) if b else max(10*np.log10((y[k:k+D1]**2).sum()/D1/x.shape[1]+1e-12) for k in range(0,max(1,min(len(y),int(.6*SR))-D1//2),D1//4))-3; pk=20*np.log10(np.abs(x).max()+1e-9); s=-1-pk; x=x*10**(s/20); n=len(x)
        # Di un basso conta il corpo, non lo schiocco del dito: quanto e' forte dai venti ai quattrocento millesimi.
        if v in BASSI: z=y[int(.02*SR):int(.40*SR)]; loud=10*np.log10((z**2).mean()+1e-12)
        # Nel file ogni suono sta a -1 dB di picco; il penultimo numero e' quanto aggiungere per averlo a -24 all'orecchio, l'ultimo quanto era forte
        modo=f"{v}/{r['articolazione']}" if INS else r["articolazione"]
        ind.append([modo,str(nota_vera),f"{cent:.1f}",str(r["forza"]),str(r["giro"])]+[str(k) for k in (at,n,att,a,b)]+[f"{-24-loud-s:.2f}",f"{loud:.1f}"]); tutti.append(x); at+=n+2*PAD; sec+=n/SR
    if "--note" in sys.argv: print("  ",storti,"da centrare,",opposti,"in opposizione;","; ".join(note))
    if not INS: chiudi(v)
if INS: chiudi(INS)
print("totale",f"{tot/1048576:.1f} MB")
