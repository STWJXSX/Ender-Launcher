from PIL import Image, ImageDraw
import random
random.seed(7)
W,H=310,128
im=Image.new("RGB",(W,H),"#15121d"); d=ImageDraw.Draw(im)
for _ in range(90):
    x,y=random.randrange(W),random.randrange(90); d.point((x,y),random.choice(["#2b2538","#3a3249","#5a4f6e"]))
# far islands
def island(cx,cy,w,h,c):
    top,mid,low=c
    for x in range(-w//2,w//2):
        t=1-(abs(x)/(w/2))**1.6
        depth=int(h*t)+random.choice([0,0,1,2])
        y0=cy-int(2*t)
        for y in range(depth):
            col=top if y<2 else mid if y<depth*0.55 else low
            if random.random()<.06: col=mid if col!=mid else low
            d.point((cx+x,y0+y),col)
island(60,66,70,12,("#4a4650","#3a3642","#2a2733"))
island(262,58,60,10,("#4a4650","#3a3642","#2a2733"))
# pillars
for x,h,w in ((150,62,9),(182,80,11),(222,54,9),(118,44,8)):
    d.rectangle((x,96-h,x+w,100),fill="#0b0910"); d.rectangle((x,96-h,x+2,100),fill="#221c30")
    d.rectangle((x,96-h,x+w,97-h),fill="#2f2741")
    cx=x+w//2; d.rectangle((cx-2,96-h-7,cx+2,96-h-3),fill="#d6f5ea"); d.rectangle((cx-1,96-h-6,cx+1,96-h-4),fill="#39b897")
island(178,96,250,44,("#e6e3a4","#c9c586","#8f8b5c"))
# chorus
def chorus(x,y):
    d.rectangle((x,y-16,x+2,y),fill="#7a5580"); d.rectangle((x-5,y-12,x,y-10),fill="#7a5580"); d.rectangle((x-6,y-17,x-3,y-11),fill="#7a5580")
    d.rectangle((x+2,y-9,x+7,y-7),fill="#7a5580"); d.rectangle((x+6,y-14,x+8,y-8),fill="#7a5580")
    for a,b in ((x-7,y-20),(x-1,y-19),(x+5,y-17)): d.rectangle((a,b,a+4,b+3),fill="#d9b8dc"); d.rectangle((a+1,b+1,a+2,b+2),fill="#8e6594")
chorus(92,97); chorus(262,96); chorus(207,95)
im.save("ui/scene.png")
# item icons 16x16
def icon(n,rows,pal):
    i=Image.new("RGBA",(16,16),(0,0,0,0))
    for y,r in enumerate(rows):
        for x,c in enumerate(r):
            if c in pal: i.putpixel((x,y),tuple(int(pal[c][k:k+2],16) for k in (1,3,5))+(255,))
    i.save(f"ui/{n}.png")
pearl=["................",".....aaaaaa.....","...aabbbbbbaa...","..abbccccbbbba..","..abcddccbbbba..",".abccddccbbbbba.",".abcccccbbbbbea.",".abbcccbbbbbbea.",".abbbbbbbbbbeea.",".abbbbbbbbbbeea.",".abbbbbbbbbeeea.","..abbbbbbbeeea..","..aebbbbeeeeea..","...aaeeeeeeaa...",".....aaaaaa.....","................"]
icon("pearl",pearl,dict(a="#0a2b25",b="#1f7d67",c="#39b897",d="#d6f5ea",e="#125244"))
icon("stone",[("abacbaabcabaabca"*2)[y%5:y%5+16] if y not in(0,15) else "a"*16 if y==0 else "d"*16 for y in range(16)],dict(a="#e6e3a4",b="#d3cf90",c="#b5b074",d="#8f8b5c"))
icon("obs",[("aabacaabbaacabaa"*2)[(y*3)%7:(y*3)%7+16] for y in range(16)],dict(a="#1a1526",b="#2f2741",c="#4a3d66"))
icon("purpur",["abbbbbbcabbbbbbc" if y%8 not in(0,7) else("aaaaaaaaaaaaaaaa" if y%8==0 else "cccccccccccccccc") for y in range(16)],dict(a="#c9a0cb",b="#a97fac",c="#7a5580"))
