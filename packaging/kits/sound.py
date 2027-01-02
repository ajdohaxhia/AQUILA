# Copyright (C) 2027 AQUILA contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Gli attrezzi: strati, altezza, durata, equalizzazione, saturazione, grana. Tutto a 44,1 kHz, in virgola mobile."""
import numpy as np, soundfile as sf, os, glob, subprocess
from scipy.signal import resample_poly, lfilter, butter, sosfiltfilt, sosfilt, minimum_phase
from fractions import Fraction
SR=44100; USATI=set(); C=os.environ.get("CC0","cc0")+"/"
def carica(f,stereo=False,canale=None):
    """Un file libero, dal suo attacco. Mono, se non serve altro."""
    g=glob.glob(C+f) or glob.glob(C+"**/"+f,recursive=True); assert g,f; f=sorted(g)[0]; USATI.add(os.path.relpath(f,C))
    try: x,sr=sf.read(f,always_2d=True,dtype="float64")
    except Exception:
        r=subprocess.run(["ffmpeg","-v","error","-i",f,"-f","f32le","-ar","44100","-ac","2","-"],capture_output=True).stdout; x,sr=np.frombuffer(r,np.float32).reshape(-1,2).astype(float),44100
    if sr!=SR: k=Fraction(SR,sr).limit_denominator(2000); x=resample_poly(x,k.numerator,k.denominator,axis=0)
    if canale is not None: x=x[:,[canale%x.shape[1]]]
    x=x if stereo and x.shape[1]>1 else x.mean(1,keepdims=True); x=x-x[-200:].mean(0)*0; a=np.abs(x).max(1); i=int(np.argmax(a>.03*a.max())); i=max(0,i-int(.0006*SR)); return x[i:]/a.max()
def alza(x,st):
    """Più alto o più basso, e quindi più corto o più lungo, come su un campionatore."""
    if st==0: return x
    k=Fraction(2**(-st/12)).limit_denominator(600); return resample_poly(x,k.numerator,k.denominator,axis=0)
def lungo(x,s): n=int(s*SR); return x[:n] if len(x)>=n else np.vstack([x,np.zeros((n-len(x),x.shape[1]))])
def coda(x,tieni,t40,sale=0.0):
    """Da `tieni` secondi in poi scende di 40 dB in `t40`."""
    t=np.arange(len(x))/SR; g=np.where(t<tieni,1.0,10**(-2*(t-tieni)/t40)); 
    if sale: g=g*np.minimum(1,t/sale)
    return lungo(x*g[:,None],min(len(x)/SR,tieni+1.9*t40))
def sposta(x,ms): return np.vstack([np.zeros((int(ms*SR/1000),x.shape[1])),x])
def strati(*L):
    """(suono, dB) uno sull'altro, ognuno a picco 1 prima del suo livello."""
    st=max(x.shape[1] for x,_ in L); n=max(len(x) for x,_ in L); o=np.zeros((n,st))
    for x,db in L: o[:len(x)]+=x/np.abs(x).max()*10**(db/20)
    return o
def _bq(x,b,a): return lfilter(b/a[0],a/a[0],x,axis=0)
def campana(x,f,db,q=1.0):
    A=10**(db/40); w=2*np.pi*f/SR; al=np.sin(w)/(2*q); c=np.cos(w); return _bq(x,np.array([1+al*A,-2*c,1-al*A]),np.array([1+al/A,-2*c,1-al/A]))
def mensola(x,f,db,alta):
    A=10**(db/40); w=2*np.pi*f/SR; al=np.sin(w)/2*np.sqrt(2); c=np.cos(w); r=2*np.sqrt(A)*al; s=-1 if alta else 1
    return _bq(x,A*np.array([(A+1)-s*(A-1)*c+r,s*2*((A-1)-s*(A+1)*c),(A+1)-s*(A-1)*c-r]),np.array([(A+1)+s*(A-1)*c+r,-s*2*((A-1)+s*(A+1)*c),(A+1)+s*(A-1)*c-r]))
def passa(x,basso=None,alto=None,ordine=2):
    """`basso`: taglia sotto; `alto`: taglia sopra."""
    if basso: x=sosfilt(butter(ordine,basso/(SR/2),"high",output="sos"),x,axis=0)
    if alto: x=sosfilt(butter(ordine,min(.99,alto/(SR/2)),"low",output="sos"),x,axis=0)
    return x
def scalda(x,db,storto=0.0):
    """Satura a quattro volte la frequenza, così niente si ripiega."""
    p=np.abs(x).max(); y=resample_poly(x/p,4,1,axis=0)*10**(db/20); y=np.tanh(y+storto)-np.tanh(storto); y=resample_poly(y,1,4,axis=0); return y/np.abs(y).max()
def picchia(x,db,ms=12):
    """Più (o meno) attacco rispetto al corpo."""
    e=np.abs(x).max(1); a=np.exp(-1/(SR*.0012)); b=np.exp(-1/(SR*ms/1000)); v=lfilter([1-a],[1,-a],e); l=lfilter([1-b],[1,-b],e); r=np.clip((v+1e-5)/(l+1e-5),1,8); g=r**(db/18.06); return x*g[:,None]
def schiaccia(x,soglia=-16,rapporto=4,att=4,ril=70):
    """Un compressore che lascia passare il primo colpo."""
    e=np.abs(x).max(1)/np.abs(x).max(); g=np.zeros(len(e)); v=0.0; a,r=np.exp(-1/(SR*att/1000)),np.exp(-1/(SR*ril/1000))
    for i,s in enumerate(e):
        k=a if s>v else r; v=k*v+(1-k)*s; d=20*np.log10(v+1e-6)-soglia; g[i]=-d*(1-1/rapporto) if d>0 else 0
    y=x*10**(g[:,None]/20); return y/np.abs(y).max()
def grana(x,bit=12,sr=26040,caldo=True):
    """Come un campionatore degli anni ottanta: meno bit, e una frequenza più bassa letta senza filtro."""
    n=int(len(x)*sr/SR); t=np.arange(n)*SR/sr; y=np.stack([np.interp(t,np.arange(len(x)),c) for c in x.T],1); p=np.abs(y).max(); q=2**(bit-1); y=np.round(y/p*q)/q*p
    k=np.minimum((np.arange(len(x))*sr/SR).astype(int),n-1); z=y[k]; return passa(z,alto=(sr*.46 if caldo else None),ordine=3)
def simile(x,bande,forza=.75,limite=8.0):
    """Porta le ottave verso quelle di riferimento, di `limite` dB al massimo: un filtro a fase minima, così l'attacco resta dov'è."""
    from measure import misure,BANDE
    for _ in range(3):
        r=misure(x,SR); d=np.array(bande)-np.array(r["b"]); d=np.where(np.array(bande)<-45,np.minimum(d,0),d); d=np.clip(d-np.average(d,weights=10**(np.array(bande)/10)),-limite,limite)*forza
        f=np.sqrt(np.array(BANDE[:-1])*np.array(BANDE[1:])); F=np.linspace(0,SR/2,2049); g=np.interp(np.log2(np.maximum(F,10)),np.log2(f),d); H=10**(g/20); h=np.fft.irfft(H**2); h=np.roll(h,len(h)//2)*np.hanning(len(h)); m=minimum_phase(h,method="homomorphic"); x=np.stack([np.convolve(c,m)[:len(c)] for c in x.T],1)
    return x/np.abs(x).max()
def seno(da,a,cade,lungo_s,giu,fase=0.0):
    """Una cassa da niente: un'onda che scende da una nota all'altra."""
    t=np.arange(int(lungo_s*SR))/SR; f=a+(da-a)*np.exp(-t/cade); return (np.sin(2*np.pi*np.cumsum(f)/SR+fase)*10**(-2*np.maximum(0,t)/giu))[:,None]
def rumore(s,seme=1,stereo=False): return np.random.default_rng(seme).standard_normal((int(s*SR),2 if stereo else 1))
def stanza(x,secondi=.25,quanto=-14,buio=6000,seme=5,prima=6):
    """Una piccola stanza, larga: rumore che si spegne, due lati diversi."""
    n=int(secondi*1.3*SR); r=rumore(n/SR,seme,True)[:n]*10**(-3*np.arange(n)/SR/secondi)[:,None]; r=passa(r,basso=180,alto=buio); r/=np.sqrt((r**2).sum(0).mean()); m=x.mean(1); w=np.stack([np.convolve(m,c) for c in r.T],1); w=sposta(w,prima); L=max(len(x),len(w)); o=np.zeros((L,2)); o[:len(x)]+=x if x.shape[1]==2 else np.repeat(x,2,1); o[:len(w)]+=w*10**(quanto/20)*np.abs(x).max()/max(1e-9,np.abs(w).max())*1.0; return o
def largo(x,ms=.35,quanto=.5,seme=3):
    """Due lati un poco diversi, che in mono restano interi: il lato è il suono filtrato a pettine fine."""
    m=x.mean(1,keepdims=True); d=sposta(m,ms*7)[:len(m)]-sposta(m,ms*11)[:len(m)]; s=passa(d,basso=700)*.5*quanto; return np.hstack([m+s,m-s])
def finisci(x,picco=-1.0,sfuma=.012):
    x=passa(x,basso=18,ordine=1); e=np.abs(x).max(1); e/=e.max(); k=np.nonzero(e>10**(-62/20))[0]; x=x[:min(len(x),k[-1]+int(.01*SR))].copy(); n=min(len(x),int(sfuma*SR)); x[-n:]*=(0.5+0.5*np.cos(np.linspace(0,np.pi,n)))[:,None]; i=min(len(x),int(.0004*SR)); x[:i]*=np.linspace(0,1,i)[:,None]; return x/np.abs(x).max()*10**(picco/20)

def denso(x,cresta):
    """Più compatto, come i colpi dei dischi: si satura solo quanto basta perché la punta stia a `cresta` dB sul corpo."""
    from measure import misure
    y=x
    for db in np.arange(1,19,1.5):
        if misure(y,SR)["cresta"]<=cresta: break
        y=scalda(x,db)
    return y
