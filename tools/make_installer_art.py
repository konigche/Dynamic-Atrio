#!/usr/bin/env python3
# Usage: python3 tools/make_installer_art.py installer/art
# Dynamic Atrio installer art: espresso ground, Atrio's arch mark in cream, ochre dot.
import sys
from PIL import Image, ImageDraw
ESP=(0x1F,0x15,0x10); CREAM=(0xF4,0xE9,0xDA); OCHRE=(0xE9,0xB9,0x5A); TERRA=(0xC2,0x63,0x3A); LINEN=(0xF6,0xED,0xE0)
SS=4
def mark(d, cx, cy, s, fg=CREAM, dot=OCHRE):
    # 100-unit box like oyen::app_icon: outer arch 30..70, inner 41..59, top 46/47, bottom 74.
    def P(x,y): return (cx*SS+(x-50)*s/100*SS, cy*SS+(y-50)*s/100*SS)
    k=s/100*SS
    # outer arch: rect from y46..74 + half circle radius 20 centered (50,46)
    d.rectangle([P(30,46),P(70,74)], fill=fg)
    d.ellipse([P(30,26),P(70,66)], fill=fg)
    # inner cut
    bg=d._bg
    d.rectangle([P(41,47),P(59,74.5)], fill=bg)
    d.ellipse([P(41,38),P(59,56)], fill=bg)
    d.ellipse([P(44,57),P(56,69)], fill=dot)
def canvas(w,h,bg,alpha=False):
    im=Image.new('RGBA' if alpha else 'RGB',(w*SS,h*SS),bg+((0,) if alpha else ()))
    d=ImageDraw.Draw(im); d._bg=bg+((255,) if alpha else ()) if alpha else bg
    return im,d
def tall(w,h):
    im,d=canvas(w,h,ESP)
    # warm horizon band and terracotta sun low in the frame
    d.rectangle([0,int(h*0.78*SS),w*SS,h*SS], fill=(0x2D,0x20,0x19))
    r=w*0.22*SS; cx=w*0.5*SS; cy=h*0.78*SS
    d.pieslice([cx-r,cy-r,cx+r,cy+r],180,360,fill=TERRA)
    mark(d, w*0.5, h*0.36, w*0.62)
    return im.resize((w,h),Image.LANCZOS)
def header(w,h):
    im,d=canvas(w,h,ESP)
    mark(d, w-h*0.55, h*0.5, h*0.9)
    return im.resize((w,h),Image.LANCZOS)
def small(n):
    im=Image.new('RGBA',(n*SS,n*SS),(0,0,0,0)); d=ImageDraw.Draw(im)
    rad=int(0.24*n*SS); d.rounded_rectangle([0,0,n*SS-1,n*SS-1],rad,fill=ESP+(255,))
    d._bg=ESP+(255,)
    mark(d,n/2,n/2,n,fg=CREAM+(255,),dot=OCHRE+(255,))
    return im.resize((n,n),Image.LANCZOS)
out=sys.argv[1]
tall(164,314).save(f'{out}/nsis-welcome.bmp')
header(150,57).save(f'{out}/nsis-header.bmp')
for w,h in [(202,386),(336,643),(430,824)]:
    tall(w,h).save(f'{out}/wizard-{w}x{h}.png')
for n in [58,77,97,116,124,143,159]:
    small(n).save(f'{out}/wizard-small-{n}.png')
