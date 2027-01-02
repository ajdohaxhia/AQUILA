# Copyright (C) 2027 AQUILA contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Misure di un colpo di batteria: bande, durata, attacco. Servono a confrontare i nostri kit con i pacchetti di riferimento (solo misurati, mai copiati)."""
import numpy as np, soundfile as sf, subprocess
BANDE=[20,60,120,250,500,1000,2000,4000,8000,16000]
def leggi(f):
    try: x,sr=sf.read(f,always_2d=True,dtype="float32")
    except Exception:
        r=subprocess.run(["ffmpeg","-v","error","-i",f,"-f","f32le","-ar","44100","-ac","2","-"],capture_output=True).stdout; x,sr=np.frombuffer(r,np.float32).reshape(-1,2),44100
    return x,sr
def misure(x,sr):
    m=x.mean(1) if x.ndim>1 else x; a=np.abs(m); p=a.max()
    if p<1e-4 or len(m)<400: return None
    i=int(np.argmax(a>.05*p)); m=m[i:]; w=max(1,int(.004*sr)); e=np.sqrt(np.convolve(m**2,np.ones(w)/w,"same"))+1e-9; k=int(np.argmax(e[:int(.12*sr)])); d=20*np.log10(e/e[k]); d[:k]=0
    def giu(db):
        # l'ultima volta che è sopra, dopo il picco
        s=np.nonzero(d>-db)[0]; return (s[-1]-k)/sr if len(s) else 0
    n=max(len(m),4096); F=np.abs(np.fft.rfft(m,n))**2; f=np.fft.rfftfreq(n,1/sr); T=F[f>20].sum()+1e-12
    b=[10*np.log10(F[(f>=u)&(f<v)].sum()/T+1e-7) for u,v in zip(BANDE,BANDE[1:])]
    seg=m[int(.06*sr):int(.06*sr)+8192]; f0=0
    if len(seg)>2000: G=np.abs(np.fft.rfft(seg*np.hanning(len(seg)),65536)); g=np.fft.rfftfreq(65536,1/sr); q=(g>25)&(g<400); f0=g[q][int(np.argmax(G[q]))]
    z=m[:int(.05*sr)]; cresta=20*np.log10(np.abs(z).max()/np.sqrt((z**2).mean()+1e-12))
    return dict(salita=1000*k/sr,t20=giu(20),t40=giu(40),f0=f0,cresta=cresta,b=b,lungo=len(m)/sr)
def riga(r): return f"sale {r['salita']:4.0f} ms  -20 {1000*r['t20']:5.0f}  -40 {1000*r['t40']:5.0f} ms  f0 {r['f0']:4.0f}  cresta {r['cresta']:4.1f} | "+" ".join(f"{v:4.0f}" for v in r["b"])
