#!/usr/bin/env python3
# Copyright (C) 2027 AQUILA contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""How the eight choir recordings in plugins/aq-suite/assets/voices were made: stretches of Choir Voices & Soundscapes by
Signature Sounds (CC0), made round so that they have no end, freed of rumble and brought to one loudness. Kept as it was
used; its comments are in Italian."""
import sys, os, numpy as np, soundfile as sf
from scipy.signal import resample_poly, butter, sosfiltfilt
from fractions import Fraction
# The folder of the collection, with the beginning of its files' names.
S=os.environ.get("CHOIRS","")+"/Choir_Voices_Soundscapes_"
D=sys.argv[1] if len(sys.argv)>1 else os.path.join(os.path.dirname(os.path.abspath(__file__)),"../../plugins/aq-suite/assets/voices")
# nome, file, da quale secondo, cent da togliere
V=[("nave","02",139,3),("drift","03",56,3),("undertow","2_04",22,2),("halo","08",19,1),("glimmer","09",4,2),("hearth","10",4,-12),("ember","11",13,-7),("tide","05",76,0)]
os.makedirs(D,exist_ok=True); tot=0
for n,f,a,c in V:
    sr=sf.info(S+f+".wav").samplerate; x,_=sf.read(S+f+".wav",start=a*sr,frames=21*sr,dtype="float64",always_2d=True)
    if c: q=Fraction(2**(c/1200)).limit_denominator(900); x=resample_poly(x,q.numerator,q.denominator,axis=0)
    x=sosfiltfilt(butter(3,50,"hp",fs=sr,output="sos"),x,axis=0)  # sotto i 50 Hz c'e' solo rimbombo
    x=x[:20*sr]; x*=10**(-20/20)/np.sqrt((x**2).mean()); p=np.abs(x).max(); x*=min(1,0.95/p)
    r=int(.03*sr); w=0.5-0.5*np.cos(np.pi*np.arange(r)/r); x[:r]*=w[:,None]; x[-r:]*=w[::-1,None]
    o=f"{D}/{n}.ogg"; sf.write(o,x.astype("float32"),sr,format="OGG",subtype="VORBIS",compression_level=0.62); k=os.path.getsize(o); tot+=k; print(f"{n:9} {k//1024:5} kB picco {p:.2f}")
print(tot//1024,"kB")
