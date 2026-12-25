"""turns.py <rows.json> <folder of a take's pictures> [more folders]: how each card's image is turned in each folder's
pictures (degrees clockwise, eyes up is 0), against the rule: up = world up less its share along the velocity, the velocity
being the card's rotation times its EmissionDirection as single precision turns the look vector to it"""
import sys,math,json,os,numpy as np
from PIL import Image,ImageFilter
from collections import Counter
H,W,COLS=1236,2734,28; k=(H/2)/math.tan(math.radians(21))/40; R=int(1.05*k)
ROWS=json.load(open(sys.argv[1])); E=4.371139e-8
D={'To':(0,1,E),'Bo':(0,-1,E),'Ri':(1,0,E),'Le':(-1,0,E),'Ba':(-2*E,0,1),'Fr':(0,0,-1)}
SCENES=['attachments','exact','parts','ways','tiny','leans']
blur=lambda a: np.asarray(Image.fromarray(np.clip(a,0,255).astype(np.uint8)).filter(ImageFilter.GaussianBlur(1.5)),float)
def middle(w):
    ys,xs=np.nonzero(w); m=w[ys,xs]; cx,cy=(xs*m).sum()/m.sum(),(ys*m).sum()/m.sum()
    return np.asarray(Image.fromarray(w.astype(np.uint8)).transform((2*R,2*R),Image.AFFINE,(1,0,cx-R,0,1,cy-R),Image.BILINEAR),float)
def cards(f,n):
    a=255-np.asarray(Image.open(f).convert('L'),float); a=np.where(a>120,a,0); o=[]
    for i in range(n):
        px,py=round(W/2+(i%COLS-13.5)*2.2*k),round(H/2+(i//COLS-6)*2.2*k); w=a[max(0,py-R):py+R,max(0,px-R):px+R]
        o.append(None if w.sum()<2000 else w)
    return o
# upright: card 1 of "exact" (unturned, Top), whose eyes point up in every picture
def shapes(folder):
    w=cards(os.path.join(folder,'exact.png'),1)[0]; g=[blur(middle(np.asarray(Image.fromarray(w.astype(np.uint8)).rotate(-d,Image.BILINEAR),float))) for d in range(360)]
    return np.array([x.ravel()/np.linalg.norm(x) for x in g])
def turn(w,G):
    if w is None: return None
    x=blur(middle(w)).ravel(); return int(np.argmax(G@(x/np.linalg.norm(x))))
def rule(r):
    v=np.array([float(x) for x in r[2:]]).reshape(3,3)@np.array(D[r[1]],np.float64); up=np.array([-v[0],-v[2]])*np.sign(v[1])*(-1 if r[0]=='falling' else 1)
    return None if (up**2).max()<1.17549435e-38 else math.degrees(math.atan2(up[0],-up[1]))%360
off=lambda a,b: 0 if a is None and b is None else 999 if (a is None)!=(b is None) else min((a-b)%360,(b-a)%360)
if __name__=='__main__':
    for folder in sys.argv[2:]:
        G=shapes(folder); T={}
        for s in [x for x in SCENES if os.path.exists(os.path.join(folder,x+'.png'))]:
            r=ROWS[s]; t=T[s]=[turn(w,G) for w in cards(os.path.join(folder,s+'.png'),len(r))]; e=[off(a,rule(b)) for a,b in zip(t,r)]
            wrong=[i for i,x in enumerate(e) if x>6]; print(folder,s,len(r),'cards, not as the rule:',len(wrong),dict(Counter(r[i][0] for i in wrong)),'missing',sum(x is None for x in t),'largest other difference',round(max([x for x in e if x<=6] or [0]),1),wrong[:6])
        json.dump(T,open(folder.rstrip('/').replace('/','-')+'.turns.json','w'))
