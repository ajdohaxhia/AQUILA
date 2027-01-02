#!/usr/bin/env python3
# Copyright (C) 2027 AQUILA contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""How the photographs in plugins/aq-suite/assets/machines were made ready. Kept as it was used.

prepare.py <folder of pictures> [name...]

Each picture is one machine on black. It is cut to what is on it, made small enough for a window on a sharp screen, and kept as a
JPEG. What moves in the program is taken out first: the needle of a meter is painted over with the dial around it, and a reel or a
pulley goes into a picture of its own, so that the program can turn it. Prints, for every machine, its shape and where those parts
are, as fractions of its width and height."""
import os,sys,numpy as np
from PIL import Image
HERE=os.path.dirname(os.path.abspath(__file__)); OUT=os.path.join(HERE,"..","..","plugins","aq-suite","assets","machines")
# The file it comes from; its name here; the widest it is kept; its needles (pivot, tip, half width, how far from the pivot it comes out); its round parts (name, x, y, radius).
ALL=[("valvole","valves",1100,[],[]),("bobine","reels",1000,[((700,690),(738,628),4,16),((840,690),(878,628),4,16)],[("reel-left",452,443,151),("reel-right",1085,443,151)]),
 ("eco-nastro","tape-loop",1260,[],[]),("cassetta","cassette",900,[],[("hub-left",558,504,71),("hub-right",974,504,71)]),
 ("giradischi","turntable",960,[],[]),("canale-eq","desk-eq",1260,[],[]),("preampli","preamp",1260,[((396,602),(467,486),5,40)],[]),
 ("comp-valvole","valve-comp",1260,[((767,617),(870,515),7,24)],[]),("comp-banco","desk-comp",1260,[((307,600),(395,492),5,24)],[]),("comp-diodi","diode-comp",1260,[((288,553),(238,482),3,31)],[]),("eq-valvole","valve-eq",1260,[],[]),
 ("molle","springs",1260,[],[]),("piastra","plate",1100,[],[]),("circuito","circuit",1260,[],[]),("cassa-1x12","cab-one",560,[],[]),("cassa-4x12","cab-four",560,[],[]),
 ("cassa-basso","cab-bass",420,[],[]),("mic-dinamico","mic-dynamic",420,[],[]),("mic-condensatore","mic-condenser",360,[],[]),("mic-nastro","mic-ribbon",360,[],[]),("woofer","woofer",640,[],[]),
 ("rotante","rotary",620,[],[]),("lampadina","lamp",560,[],[]),("radio","radio",900,[],[]),("chip","chip",620,[],[]),("anelli","rings",620,[],[]),("diapason","forks",1100,[],[]),("cristalli","crystals",1100,[],[]),
 ("sabbia","sand",1200,[],[]),("clessidra","hourglass",460,[],[]),("busti","busts",1100,[],[]),("testa","head",620,[],[]),("due-microfoni","two-mics",1000,[],[]),("due-casse","two-speakers",1200,[],[]),
 ("prisma","prism",1200,[],[]),("scultura-onda","wave",1200,[],[])]

# Places, whole: what they fill is cut from their middle by the program.
PLACES=[("luogo-sala","place-hall"),("luogo-camera","place-chamber"),("luogo-navata","place-nave"),("luogo-studio","place-studio"),("luogo-stelle","place-stars"),
 ("luogo-aurora","place-aurora"),("luogo-canyon","place-canyon"),("luogo-tunnel","place-tunnel"),("luogo-coro","place-choir")]

# What one sees of a song template in the opening window.
TEMPLATES=[("modello-hip-hop","hip-hop"),("modello-trap","trap"),("modello-lo-fi","lo-fi"),("modello-pop","pop"),("modello-voce","vocals"),("modello-rock","rock"),("modello-film","film"),("modello-house","house"),
 ("modello-ambient","ambient"),("modello-latino","latin"),("modello-podcast","podcast")]

# The records of the DJ mode, from above.
DISCS=[("disco-nero","black"),("disco-ghiaccio","ice"),("disco-ambra","amber")]

# Where one sings karaoke: lit at the sides, dark where the words are.
STAGES=[("karaoke-sipario","curtain"),("karaoke-palco","concert"),("karaoke-specchi","mirrors"),("karaoke-tetto","terrace"),("karaoke-mare","moonlight"),("karaoke-estate","harbour"),("karaoke-bosco","woods"),
 ("karaoke-neve","snow"),("karaoke-pioggia","rain"),("karaoke-cinema","cinema")]

def no_needle(a,pivot,tip,half,out):
    """Paints over a thin dark line with what is on both sides of it."""
    (x0,y0),(x1,y1)=pivot,tip; d=np.array([x1-x0,y1-y0],float); long=np.hypot(*d); d/=long; n=np.array([-d[1],d[0]]); y,x=np.mgrid[0:a.shape[0],0:a.shape[1]]
    t=(x-x0)*d[0]+(y-y0)*d[1]; s=(x-x0)*n[0]+(y-y0)*n[1]; on=(np.abs(s)<half+2)&(t>out)&(t<long+6); ys,xs=np.where(on); far=half+5
    def at(px,py):
        i,j=np.clip(py,0,a.shape[0]-2),np.clip(px,0,a.shape[1]-2); i0,j0=i.astype(int),j.astype(int); fy,fx=(i-i0)[:,None],(j-j0)[:,None]
        return (a[i0,j0]*(1-fx)+a[i0,j0+1]*fx)*(1-fy)+(a[i0+1,j0]*(1-fx)+a[i0+1,j0+1]*fx)*fy
    S=s[on]; bx,by=x0+t[on]*d[0],y0+t[on]*d[1]; up=at(bx+far*n[0],by+far*n[1]); down=at(bx-far*n[0],by-far*n[1]); w=((S+far)/(2*far))[:,None]; new=down*(1-w)+up*w
    edge=np.clip((half+2-np.abs(S))/1.6,0,1)[:,None]; b=a.copy(); b[ys,xs]=a[on]*(1-edge)+new*edge; return b

# The three coils of the spring tank: how far down they are, half as high as they are, where they begin and end.
COILS=((.321,.510,.700),.045,.188,.816)

def coils(a):
    """The tank with the shadow of its coils, and the light on them alone: together they are the photograph, apart they can shake."""
    from scipy.ndimage import minimum_filter1d,uniform_filter1d
    h,w=a.shape[:2]; rows,half,x0,x1=COILS; y,x=np.mgrid[0:h,0:w]/np.array([h,w])[:,None,None]; on=np.zeros((h,w)); dark=uniform_filter1d(minimum_filter1d(a,15,axis=1),31,axis=1)
    for r in rows: on=np.maximum(on,np.clip((half-np.abs(y-r))*h/3,0,1)*np.clip((x-x0)*w/3,0,1)*np.clip((x1-x)*w/3,0,1))
    tank=a*(1-on[...,None])+np.minimum(a,dark)*on[...,None]; return tank,np.clip(a-tank,0,255)

def save(a,name,wide,quality=88,out=OUT):
    i=Image.fromarray(np.clip(a,0,255).round().astype("uint8"))
    if i.width>wide: i=i.resize((wide,round(i.height*wide/i.width)),Image.LANCZOS)
    b=np.asarray(i).astype(float); b[b.max(-1)<7]=0; i=Image.fromarray(b.astype("uint8")); os.makedirs(out,exist_ok=True); p=os.path.join(out,name+".jpg"); i.save(p,quality=quality,subsampling=0,optimize=True); return i.size,os.path.getsize(p)

def main():
    src,only=sys.argv[1],sys.argv[2:]; os.makedirs(OUT,exist_ok=True); total=0; rust=[]
    for file,name,wide,needles,rounds in ALL:
        p=os.path.join(src,file+".png")
        if (only and name not in only and file not in only) or not os.path.exists(p): continue
        a=np.asarray(Image.open(p).convert("RGB")).astype(float)
        if name=="head": a=a[:,::-1].copy()   # it sings to the right
        for pivot,tip,half,out in needles: a=no_needle(a,pivot,tip,half,out)
        lit=a.max(-1)>18; rows,cols=np.where(lit.sum(1)>2)[0],np.where(lit.sum(0)>2)[0]; m=6; x0,y0,x1,y1=max(0,cols[0]-m),max(0,rows[0]-m),min(a.shape[1],cols[-1]+m),min(a.shape[0],rows[-1]+m); w,h=x1-x0,y1-y0; said=[]
        for part,cx,cy,r in rounds:
            yy,xx=np.mgrid[0:a.shape[0],0:a.shape[1]]; k=np.clip(r-np.hypot(xx-cx,yy-cy)+.5,0,1)[...,None]; R=r+3; disc=(a*k)[cy-R:cy+R,cx-R:cx+R]; a=a*(1-k); size,many=save(disc,part,round(2*R*wide/w)); total+=many; rust.append((part,size))
            said.append(f"{part} at ({(cx-x0)/w:.4f}, {(cy-y0)/h:.4f}), {R/w:.4f} of the width")
        said+=[f"needle from ({(v[0][0]-x0)/w:.4f}, {(v[0][1]-y0)/h:.4f}), long {np.hypot(v[1][0]-v[0][0],v[1][1]-v[0][1])/w:.4f}" for v in needles]
        if name=="springs":
            tank,light=coils(a[y0:y1,x0:x1]); a=a.copy(); a[y0:y1,x0:x1]=tank; size,many=save(light,"coils",wide); total+=many; rust.append(("coils",size))
        size,many=save(a[y0:y1,x0:x1],name,wide); total+=many; rust.append((name,size)); print(f"{name:14} {size[0]}x{size[1]}  {many//1024:4} kB  cut at {x0},{y0} of {w}x{h}  "+"; ".join(said))
    for file,name in PLACES:
        p=os.path.join(src,file+".png")
        if (only and name not in only and file not in only) or not os.path.exists(p): continue
        size,many=save(np.asarray(Image.open(p).convert("RGB")).astype(float),name,1080,82); total+=many; rust.append((name,size)); print(f"{name:14} {size[0]}x{size[1]}  {many//1024:4} kB")
    for file,name in DISCS:
        p=os.path.join(src,file+".png")
        if (only and name not in only and file not in only) or not os.path.exists(p): continue
        a=np.asarray(Image.open(p).convert("RGB")).astype(float); lit=a.max(-1)>26; rows,cols=np.where(lit.sum(1)>3)[0],np.where(lit.sum(0)>3)[0]; cx,cy=(cols[0]+cols[-1])/2,(rows[0]+rows[-1])/2; r=max(cols[-1]-cols[0],rows[-1]-rows[0])/2+1
        yy,xx=np.mgrid[0:a.shape[0],0:a.shape[1]]; a*=np.clip(r-np.hypot(xx-cx,yy-cy)+.5,0,1)[...,None]; n=int(round(2*r)); x,y=int(round(cx-r)),int(round(cy-r)); b=np.zeros((n,n,3)); X0,Y0=max(0,x),max(0,y); c=a[Y0:y+n,X0:x+n]; b[Y0-y:Y0-y+c.shape[0],X0-x:X0-x+c.shape[1]]=c
        size,many=save(b,name,640,86,os.path.join(HERE,"..","..","crates","os-app","assets","dj")); print(f"{name:14} {size[0]}x{size[1]}  {many//1024:4} kB, a record")
    small=[]
    for k in range(1,37):
        p=os.path.join(src,f"copertina-{k:02}.png")
        if (only and "covers" not in only) or not os.path.exists(p): continue
        i=Image.open(p).convert("RGB"); small.append(i.resize((176,176),Image.LANCZOS)); d=os.path.join(HERE,"..","..","crates","os-app","assets","covers"); os.makedirs(d,exist_ok=True); i.resize((1800,1800),Image.LANCZOS).save(os.path.join(d,f"{k:02}.jpg"),quality=80,subsampling=0,optimize=True)
    if len(small)==36:
        i=Image.new("RGB",(6*176,6*176)); [i.paste(x,(k%6*176,k//6*176)) for k,x in enumerate(small)]; i.save(os.path.join(d,"all.jpg"),quality=88,subsampling=0,optimize=True); print("36 covers and all of them small")
    for file,name in STAGES:
        p=os.path.join(src,file+".png")
        if (only and name not in only and file not in only) or not os.path.exists(p): continue
        size,many=save(np.asarray(Image.open(p).convert("RGB")).astype(float),name,1440,80,os.path.join(HERE,"..","..","crates","os-app","assets","karaoke")); print(f"{name:14} {size[0]}x{size[1]}  {many//1024:4} kB, a stage")
    for file,name in TEMPLATES:
        p=os.path.join(src,file+".png")
        if (only and name not in only and file not in only) or not os.path.exists(p): continue
        size,many=save(np.asarray(Image.open(p).convert("RGB")).astype(float),name,720,84,os.path.join(HERE,"..","..","crates","os-app","assets","start")); print(f"{name:14} {size[0]}x{size[1]}  {many//1024:4} kB, a song template")
    print(f"{total/1048576:.1f} MB")
    for n,z in rust: print(f'        {n.upper().replace("-","_")} "{n}" {z[0]} {z[1]};')
main()
