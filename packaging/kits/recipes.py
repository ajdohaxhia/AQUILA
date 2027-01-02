# Copyright (C) 2027 AQUILA contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""I cinque kit: sedici colpi ciascuno, tutti da registrazioni CC0, con quello che un produttore farebbe su un campionatore."""
import re,os,json,glob,numpy as np
from sound import *
Q=os.path.dirname(os.path.abspath(__file__)); RIF=json.load(open(Q+"/targets.json"))
V,B,F,T,P="virtuosity_drums/Samples/","big-rusty-drums/Samples/","frankensnare/Samples/","tr808-fischer/","sonic-pi/etc/samples/"; G="stargate/stargate-sample-pack/**/"; K="vcsl/Idiophones/Struck Idiophones/"; usati={}
def forte(d,forza=1.0,giro=1,cerca=""):
    """Il colpo di una cartella con quella forza (da 0 a 1) e quel giro."""
    L=[f for f in glob.glob(C+glob.escape(d)+"/*") if re.search(r"vl\d+",os.path.basename(f)) and re.search(cerca,os.path.basename(f))]
    if not L: return forte(d+"/"+sorted(x for x in os.listdir(C+d) if os.path.isdir(C+d+"/"+x))[0],forza,giro,cerca)
    v=sorted({int(re.search(r"vl(\d+)",f)[1]) for f in L}); w=v[round(forza*(len(v)-1))]; H=sorted(f for f in L if int(re.search(r"vl(\d+)",f)[1])==w); return os.path.relpath(H[(giro-1)%len(H)],C)
b=lambda k: RIF[k]["b"]
def c(f,**k): return carica(f,**k)
def in_do(x,hz=32.703):
    """Accordato: la coda, misurata dove suona ferma, diventa un do."""
    m=x[int(.15*SR):int(.75*SR)].mean(1); F=np.abs(np.fft.rfft(m*np.hanning(len(m)),1<<19)); f=np.fft.rfftfreq(1<<19,1/SR); q=(f>25)&(f<90); return alza(x,12*np.log2(hz/f[q][int(np.argmax(F[q]))]))

def kit_808():
    bd=lambda n: c(T+f"bd8/BD{n}.WAV"); basso=in_do(bd("1075"))
    return [
    ("Kick",scalda(coda(bd("5025"),.03,.42),3),0), ("Kick Long",scalda(coda(bd("2575"),.12,1.3),2),-.5), ("Snare",c(T+"sd8/SD5050.WAV"),-2), ("Snare Tight",picchia(c(T+"sd8/SD7525.WAV"),2),-3),
    ("Clap",largo(coda(c(T+"cp8/CP.WAV"),.05,.3),quanto=.45),-3), ("Rim",c(T+"rs8/RS.WAV"),-6), ("Closed Hat",c(T+"ch8/CH.WAV"),-9), ("Maracas",c(T+"ma8/MA.WAV"),-12),
    ("Open Hat",coda(c(T+"oh8/OH25.WAV"),.05,.42),-9), ("Cymbal",coda(c(T+"cy8/CY5050.WAV"),.1,1.5),-10), ("Low Tom",c(T+"lt8/LT50.WAV"),-3), ("High Tom",c(T+"ht8/HT50.WAV"),-4),
    ("Cowbell",c(T+"cb8/CB.WAV"),-10), ("Conga",c(T+"mc8/MC50.WAV"),-6), ("Claves",c(T+"cl8/CL.WAV"),-9), ("808 Bass",scalda(coda(basso,1.0,2.6,.001),6,.12),-1)]

def kit_trap():
    corpo=seno(210,51,.016,.45,.13); clic=passa(c(G+"sdbkit-kick.wav"),basso=900)
    kick=simile(scalda(strati((corpo,0),(coda(c(T+"bd8/BD7500.WAV"),.02,.1),-7),(coda(clic,.002,.025),-17)),7),b("trap/kick"),.6)
    pancia=simile(scalda(coda(alza(c(G+"kick-2-B.wav"),-2),.03,.11),6),b("trap/kick"),.5)
    sn=strati((coda(c(T+"sd8/SD7550.WAV"),.012,.09),0),(coda(c(G+"snare_12x5.wav"),.01,.085),-3),(coda(passa(rumore(.3,7),basso=1800),.004,.11,.001),-10)); sn=simile(scalda(picchia(sn,4),4),b("trap/snare"),.7)
    sn2=simile(scalda(coda(alza(c(G+"212211__alexthegr81__tapesnare-18.wav"),2),.015,.1),4),b("trap/snare"),.6)
    cl=strati((coda(c(G+"x0xproc1-clap.wav"),.03,.09),0),(coda(c(F+"xtra_claps/clap_stack_rr2.flac"),.025,.08),-2),(coda(c(T+"cp8/CP.WAV"),.03,.07),-5)); cl=largo(simile(cl,b("trap/clap"),.7),quanto=.6)
    hh=simile(coda(strati((alza(c(T+"ch8/CH.WAV"),1.5),0),(c(G+"sdbkit-hatclsd.wav"),-4)),.014,.075),b("trap/chiuso"),.6)
    h2=simile(coda(alza(c(P+"hat_cab.flac"),2),.005,.04),b("trap/chiuso"),.5)
    oh=largo(simile(coda(strati((c(G+"x0xproc2-hatopen.wav"),0),(c(G+"sdbkit-hatopen.wav"),-3)),.12,.46),b("trap/aperto"),.5),quanto=.7)
    rim=simile(coda(strati((c(T+"rs8/RS.WAV"),0),(c(P+"perc_snap.flac"),-4)),.006,.05),b("trap/rim"),.5)
    basso=scalda(coda(in_do(c(T+"bd8/BD1075.WAV")),1.1,2.9,.001),11,.18); basso=passa(basso,alto=3200)
    bot=scalda(strati((coda(seno(150,32.7,.09,1.6,1.1),.05,1.0),0),(coda(passa(rumore(.9,11,True),alto=900),.01,.5),-15)),5)
    zap=coda(passa(c(G+"distkit-zap.wav"),basso=200),.05,.25)
    return [("Kick",kick,0),("Kick Deep",pancia,-.5),("Snare",sn,-1.5),("Snare Tape",sn2,-2.5),("Clap",cl,-2.5),("Rim",rim,-6),("Closed Hat",hh,-10),("Hat Tick",h2,-12),("Open Hat",oh,-11),
    ("Crash",largo(coda(c(G+"104217__minorr__crash-zildian-a-custom-16-centr-f.wav"),.15,1.7),quanto=.9),-11),("Low Tom",scalda(coda(seno(150,62,.05,.6,.4),.02,.34),5),-4),("High Tom",scalda(coda(seno(240,98,.045,.5,.32),.02,.28),5),-5),
    ("Perc",coda(c(G+"sdbkit-fmperc.wav"),.02,.14),-10),("Drop",bot,-3),("Zap",zap,-10),("808 Bass",basso,-2)]

def kit_boombap():
    gr=lambda x,bit=12,sr=26040: grana(x,bit,sr)
    k1=strati((alza(c(forte(B+"kick_24/kick/kick",1)),1.5),0),(coda(seno(105,52,.022,.5,.36),.06,.26),-1),(c(G+"kick_Szpaderski_24_dampened.wav"),-5)); k1=simile(gr(scalda(schiaccia(coda(k1,.05,.24),-14,4),7)),b("boom-bap/kick"),.7)
    k2=simile(gr(scalda(schiaccia(coda(strati((c(forte(V+"kickmic/kick",1,2,"snoff")),0),(coda(seno(92,49,.022,.5,.4),.06,.28),-2)),.03,.2),-16,4),4)),b("boom-bap/kick"),.6)
    s1=strati((c(forte(B+"snare_14/center/top",.9)),0),(c(forte(B+"snare_14/center/btm",.9)),-5),(c(forte(B+"snare_14/center/oh",.9)),-7),(coda(c(G+"448221__toxicfilmzsrsounds__hip-hop-clap.wav"),.02,.07),-9)); s1=simile(gr(scalda(schiaccia(picchia(coda(s1,.02,.14),3),-15,4),5)),b("boom-bap/snare"),.65)
    s2=simile(gr(scalda(schiaccia(coda(alza(strati((c(forte(F+"14p_basic/top",.9)),0),(c(forte(F+"14p_basic/btm",.9)),-4)),1),.02,.13),-15,5),6)),b("boom-bap/snare"),.55)
    cl=simile(gr(scalda(strati((c(G+"493707__bastianpusch__handclap01.wav"),0),(sposta(c(F+"xtra_claps/clap_person1_rr1.flac"),4),-3),(sposta(c(F+"xtra_claps/clap_person2_rr2.flac"),9),-4)),2)),b("lo-fi/clap"),.5); cl=coda(cl,.03,.15)
    st=gr(scalda(coda(strati((c(forte(B+"snare_14/sidestick/top",.9)),0),(c(forte(B+"snare_14/sidestick/oh",.9)),-5)),.01,.09),3))
    h1=simile(gr(coda(strati((c(G+"hihat_BRD_tight.wav"),0),(c(forte(B+"hihat_14/cl/cl",.7)),-3)),.008,.09)),b("boom-bap/hat"),.6); h2=simile(gr(coda(c(forte(B+"hihat_14/chik/cl",.8)),.01,.08)),b("boom-bap/hat"),.45)
    oh=gr(largo(coda(c(forte(B+"hihat_14/open/cl",.6)),.06,.42),quanto=.6),12,30000)
    rd=largo(grana(coda(c(forte(B+"ride_22/rd",.6)),.15,1.3),12,30000),quanto=.7)
    lt=gr(scalda(coda(c(forte(B+"tom_18/center",.9)),.04,.42),3)); ht=gr(scalda(coda(c(forte(B+"tom_14/center",.9)),.04,.34),3))
    sh=gr(coda(c(K+"Shaker, Large/LShaker_Shake1D_rr2_Mid.wav"),.05,.12)); tb=gr(coda(c(forte(F+"xtra_tamb",.8)),.03,.18))
    sub=grana(scalda(strati((coda(seno(70,55,.02,1.2,1.2),.35,.5,.002),0),(coda(passa(seno(110,110,.02,1.2,.8),alto=900),.1,.5,.002),-16)),7,.2),12,26040)
    return [("Kick",k1,0),("Kick Round",k2,-.5),("Snare",s1,-1.5),("Snare Crack",s2,-2),("Clap",largo(cl,quanto=.5),-4),("Sidestick",st,-7),("Closed Hat",h1,-9),("Pedal Hat",h2,-12),("Open Hat",oh,-11),("Ride",rd,-13),
    ("Low Tom",lt,-4),("High Tom",ht,-5),("Shaker",sh,-13),("Tambourine",tb,-13),("Scratch",gr(c(P+"vinyl_scratch.flac")),-8),("Sub Bass",sub,-6)]

def kit_lofi():
    gr=lambda x,bit=12,sr=20000: grana(x,bit,sr); nastro=lambda x,db=4: passa(mensola(scalda(x,db,.08),6500,-5,True),alto=9000)
    k1=simile(nastro(gr(coda(strati((c(forte(V+"mid/kick",1,1,"snoff")),0),(coda(seno(84,50,.022,.5,.26),.045,.19),-1)),.03,.15)),5),b("lo-fi/kick"),.7)
    k2=simile(nastro(gr(coda(c(P+"drum_bass_soft.flac"),.03,.16)),4),b("lo-fi/kick"),.6)
    s1=simile(nastro(gr(coda(strati((c(forte(V+"snaremic/snare",.7,1,"snare_center")),0),(c(G+"173087__yellowtree__wood-snare-sample-3.wav"),-3)),.02,.16)),4),b("lo-fi/snare"),.65)
    s2=simile(nastro(gr(coda(c(forte(F+"14d_brush/top",.9)),.03,.16)),3),b("lo-fi/snare"),.5)
    cl=simile(nastro(gr(strati((c(F+"xtra_claps/clap_person3_rr2.flac"),0),(sposta(c(F+"xtra_claps/clap_person1_rr3.flac"),7),-3))),2),b("lo-fi/clap"),.5); cl=coda(cl,.03,.17); sn=nastro(gr(coda(c(P+"perc_snap2.flac"),.02,.12)),2)
    h1=simile(nastro(gr(coda(c(forte(B+"hihat_14/cl/cl",.4)),.01,.11),12,24000),2),b("lo-fi/hat"),.5); h2=nastro(gr(coda(c(forte(B+"hihat_14/cl_brush/cl",.8)),.01,.12),12,24000),1); oh=largo(nastro(gr(coda(c(forte(B+"hihat_14/ho/cl",.5)),.06,.4),12,24000),2),quanto=.6)
    rd=largo(nastro(gr(coda(c(forte(V+"oh/ride",.5,1,"ride_ride")),.12,1.1),12,24000),1),quanto=.7)
    lt=nastro(gr(coda(c(forte(V+"mid/ltom",.7)),.04,.36)),3); ht=nastro(gr(coda(c(forte(V+"mid/htom",.7)),.04,.3)),3)
    sh=nastro(gr(coda(c(K+"Shaker, Large/LShaker_Shake1U_rr1_Mid.wav"),.06,.14),12,24000),1); bo=nastro(gr(coda(c(G+"99752__menegass__bongo2.wav"),.03,.2)),2)
    vin=passa(c(P+"vinyl_hiss.flac",stereo=True)[:int(3.2*SR)],basso=150,alto=8000); sub=passa(scalda(coda(seno(62,55,.03,1.3,1.5),.4,.6,.004),5,.15),alto=700)
    return [("Kick",k1,0),("Kick Soft",k2,-1),("Snare",s1,-2),("Snare Brush",s2,-4),("Clap",largo(cl,quanto=.5),-5),("Snap",sn,-6),("Closed Hat",h1,-10),("Hat Brush",h2,-12),("Open Hat",oh,-12),("Ride",rd,-13),
    ("Low Tom",lt,-5),("High Tom",ht,-6),("Shaker",sh,-13),("Bongo",bo,-8),("Vinyl",vin,-22),("Sub Bass",sub,-6)]

def kit_house():
    k1=strati((seno(260,50,.011,.6,.3),0),(coda(c(G+"x0xproc2-kick.wav"),.05,.2),-6),(coda(passa(c(P+"bd_klub.flac"),basso=1200),.003,.03),-15)); k1=simile(scalda(coda(k1,.06,.24),6),b("house/kick"),.5)
    k2=simile(scalda(coda(strati((seno(190,46,.014,.6,.34),0),(c(P+"bd_haus.flac"),-6)),.06,.26),5),b("house/kick"),.4)
    cl=strati((c(T+"cp8/CP.WAV"),0),(c(G+"x0xproc2-clap.wav"),-2),(c(G+"sdbkit-clap.wav"),-6)); cl=stanza(simile(coda(cl,.05,.2),b("house/clap"),.6),.28,-15)
    cl2=stanza(simile(coda(strati((c(F+"xtra_claps/clap_stack_rr5.flac"),0),(c(G+"synthkit-clap.wav"),-4)),.04,.16),b("house/clap"),.5),.2,-17)
    sn=simile(scalda(coda(strati((c(G+"sdbkit-snare.wav"),0),(c(T+"sd8/SD2575.WAV"),-3)),.03,.18),3),b("house/snare"),.5)
    hh=coda(strati((c(G+"339278__cabled-mess__hihat-closed-raw-03-gate-eq.wav"),0),(c(G+"x0xproc1-hatclsd.wav"),-4)),.01,.075); oh=largo(coda(strati((c(G+"165028__rodrigo-the-mad__mini-909ish-open-hat.wav"),0),(c(G+"x0xproc1-hatopen.wav"),-3)),.07,.28),quanto=.6)
    rd=largo(coda(c(G+"x0xproc1-ride.wav"),.08,.8),quanto=.8); cr=largo(coda(c(G+"x0xproc1-crash.wav"),.1,1.4),quanto=.9); rim=strati((c(T+"rs8/RS.WAV"),0),(c(G+"x0xproc2-rimshot.wav"),-5))
    lt=scalda(coda(c(G+"x0xproc2-lotom.wav"),.04,.3),3); ht=scalda(coda(c(G+"x0xproc2-hitom.wav"),.04,.24),3); sh=largo(coda(c("vcsl/Idiophones/Struck Idiophones/Cabasa/*.wav") if glob.glob(C+"vcsl/Idiophones/Struck Idiophones/Cabasa/*.wav") else c(T+"ma8/MA.WAV"),.03,.09),quanto=.6)
    co=coda(c(G+"Quinto_HitN_v3_rr1_Sum.wav"),.03,.2); stab=scalda(coda(passa(sum(seno(f,f,.01,.5,.5) for f in (55,110.3,164.8,220.5)),alto=1400),.08,.22,.002),8,.1)
    n=rumore(2.0,21,True); t=np.arange(len(n))/SR; salita=sum(passa(n,basso=f,alto=f*1.8)*np.exp(-.5*((t-.25-i*.19)/.17)**2)[:,None] for i,f in enumerate(300*1.5**np.arange(9)))*((t/2)**1.5)[:,None]
    return [("Kick",k1,0),("Kick Deep",k2,-.5),("Snare",sn,-3),("Rim",rim,-7),("Clap",cl,-2.5),("Clap Dry",cl2,-3.5),("Closed Hat",hh,-10),("Shaker",sh,-13),("Open Hat",oh,-8),("Ride",rd,-12),("Low Tom",lt,-4),("High Tom",ht,-5),("Conga",co,-7),("Crash",cr,-11),("Riser",salita,-12),("Bass Stab",stab,-3)]
KIT={"808":kit_808,"Trap":kit_trap,"Boom Bap":kit_boombap,"Lo-Fi":kit_lofi,"House":kit_house}
