import json,sys,glob,statistics as st
def load(p):
    ev=[]
    for i,l in enumerate(open(p)):
        if i==0 or not l.strip(): continue
        try: ev.append(json.loads(l))
        except Exception: pass
    return ev
def contacts(ev):
    cur={}; done=[]; held=set(); lastkey=None; keydowns=[]
    notekeys=set()
    for e in ev:
        if 'key' in e:
            k=e['key']
            if k['down']: held.add(k['key']); lastkey=k['t']; keydowns.append(k['t'])
            else: held.discard(k['key'])
            continue
        f=e['touch']; t=f['t']; ids={x['id'] for x in f['touches']}
        for x in f['touches']:
            if x['phase']=='Began' or x['id'] not in cur:
                others=[c for c in cur.values()]
                cur[x['id']]=dict(id=x['id'],t0=t,x0=x['x'],y0=x['y'],s0=x['size'],pts=[],nheld=len(held),
                  since=(t-lastkey)/1e6 if lastkey else 1e9, nother=len(others),first_press=None)
                # time to first-seen: ms since the most recent keydown
            c=cur[x['id']]; c['pts'].append((t,x['x'],x['y'],x['pressure'],x['size'],x['major'],x['minor']))
            if x['phase']=='Ended':
                c['t1']=t; done.append(cur.pop(x['id']))
        for i in list(cur):
            if i not in ids:
                c=cur.pop(i); c['t1']=c['pts'][-1][0]; done.append(c)
    return done
def feat(c):
    p=c['pts']; dur=(c['t1']-c['t0'])/1e6
    xs=[q[1] for q in p]; ys=[q[2] for q in p]
    travel=sum(abs(ys[i+1]-ys[i]) for i in range(len(ys)-1))
    tx=sum(abs(xs[i+1]-xs[i]) for i in range(len(xs)-1))
    return dict(dur=dur,x0=c['x0'],y0=c['y0'],yr=max(ys)-min(ys),xr=max(xs)-min(xs),travel=travel,
      maxsize=max(q[4] for q in p),size0=p[0][4],maxp=max(q[3] for q in p),major=max(q[5] for q in p),minor=max(q[6] for q in p),
      nheld=c['nheld'],since=c['since'],nother=c['nother'],n=len(p))
# Reads Ed's input logs (default scratch/logs/*.jsonl), prints the contact statistics
# quoted in docs/palm-rejection.md. The mode comparison table is `oqo palm <logs>`.
if __name__=='__main__':
    import collections
    glob_ = sys.argv[1:] or sorted(glob.glob('scratch/logs/*.jsonl'))
    allc=[]
    for f in glob_:
        cs=contacts(load(f)); 
        for c in cs: c['f']=f[-16:-6]
        allc+=cs
    allc=[c for c in allc if c['pts'] and 't1' in c]
    print(len(allc),'contacts')
    F=[feat(c) for c in allc]
    for c,f in zip(allc,F): f['major0']=c['pts'][0][5]
    def hist(sel):
        return sorted(collections.Counter(int(f['major0']) for f in F if sel(f)).items())
    print('major at touch-down (mm), interior contacts :',hist(lambda f:.03<=f['x0']<=.97))
    print('major at touch-down (mm), x<0.03 or x>0.97  :',hist(lambda f:f['x0']<.03 or f['x0']>.97))
    print('x0 histogram (20 bins):',sorted(collections.Counter(int(f['x0']*20) for f in F).items()))
