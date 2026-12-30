// Small, local 3D models. A directory owns one animation loop; board avatars
// are cached stills. There are no downloaded assets or external renderers.
function agentPortraits(){
  const reduce=window.matchMedia('(prefers-reduced-motion: reduce)');
  const cache=new Map();
  const kinds=['Поиск закупок','Проверка закупки','Проверка договора'];
  function portrait(name,large=false){
    const index=kinds.indexOf(name);
    const hash=Array.from(name).reduce((v,ch)=>(31*v+ch.codePointAt(0))>>>0,0);
    const kind=index>=0?index:hash%3;
    const size=large?300:72;
    const node=el('canvas',{width:size,height:size,class:large?'agent-model':'agent-face','aria-hidden':true,'data-character':kind});
    if(large)robot(node,0);
    else{
      if(!cache.has(kind)){
        const sample=node.cloneNode();
        robot(sample,0);cache.set(kind,sample);
      }
      node.getContext('2d')?.drawImage(cache.get(kind),0,0);
    }
    return node;
  }
const meshes=new Map()
function model(w,h,d,p){
 const key=[w,h,d,p].join(',')
 if(meshes.has(key))return meshes.get(key)
 const polys=[]
 const pow=q=>Math.sign(q)*Math.pow(Math.abs(q),p)
 const vertex=(x,y)=>{
  const a=x*Math.PI/10,b=y*Math.PI/10
  return [w*pow(Math.cos(b)*Math.sin(a)),h*pow(Math.sin(b)),d*pow(Math.cos(b)*Math.cos(a))]
 }
 for(let y=-5;y<5;y++)for(let x=-10;x<10;x++){
  const q=[vertex(x,y),vertex(x+1,y),vertex(x+1,y+1),vertex(x,y+1)]
  const u=q[2].map((v,i)=>v-q[0][i]),v=q[3].map((a,i)=>a-q[1][i])
  let n=[u[1]*v[2]-u[2]*v[1],u[2]*v[0]-u[0]*v[2],u[0]*v[1]-u[1]*v[0]]
  const l=Math.hypot(...n)
  polys.push([q,n.map(a=>a/l)])
 }
 meshes.set(key,polys)
 return polys
}
const palette=[[67,137,255],[156,99,246],[26,190,149]]
function robot(canvas,sec){
 const k=+canvas.dataset.character,big=canvas.width>100,ctx=canvas.getContext('2d')
 if(!ctx)return
 const accent=palette[k],pearl=[228,235,253],dark=[25,39,63],glass=[17,34,55],light=[138,252,255],gold=[255,178,62]
 const t=sec+1.8*k,s=Math.sin(t*1.4),float=big?Math.sin(t*2.1)*3:0
 const yaw=[.24,-.3,-.16][k]+.19*s,tilt=.14+.052*Math.cos(t*1.9)
 const c=Math.cos(yaw),a=Math.sin(yaw),u=Math.cos(tilt),v=Math.sin(tilt)
 const turn=([x,y,z])=>[c*x+a*z,u*y+v*(c*z-a*x),u*(c*z-a*x)-v*y]
 const scale=canvas.width/(big?164:133)
 ctx.setTransform(scale,0,0,scale,canvas.width/2,canvas.width/2+(big?float:14)*scale)
 ctx.clearRect(-110,-110,220,220)
 ctx.lineJoin='round';ctx.lineWidth=.78
 function block(x,y,z,w,h,d,base,p=.53,roll=0){
  const cs=Math.cos(roll),sn=Math.sin(roll)
  const rotate=([i,j,l])=>turn([i*cs-j*sn,j*cs+i*sn,l])
  const [cx,cy]=turn([x,y,z])
  for(const [q,n] of model(w,h,d,p)){
   const [nx,ny,nz]=rotate(n)
   if(nz<=0)continue
   const lum=-.48*nx-.7*ny+.52*nz
   const shine=Math.max(0,-.33*nx-.43*ny+.84*nz)**10
   const intensity=.70+.33*Math.max(lum,0)+.09*nz-.1*ny
   const rgb=base.map(b=>Math.round(b*intensity+shine*(base===glass?22:47)+Math.max(ny,0)*6))
   ctx.strokeStyle=ctx.fillStyle='rgb('+rgb.join(',')+')'
   ctx.beginPath()
   for(const pt of q){
    const [rx,ry]=rotate(pt)
    ctx.lineTo(rx+cx,ry+cy)
   }
   ctx.closePath();ctx.fill();ctx.stroke()
  }
 }
 if(big){
  block(0,26,0,14,10,12,dark)
  for(const side of [-1,1]){
   block(side*14,57,0,10,6,14,accent,.62)
   block(side*33,38+side*s*2,0,7,13,10,accent,.78,side*(.23+.12*s))
  }
  block(0,37,0,24,17,17,pearl,.68)
  block(0,37,15,11,6,3,dark)
  for(let i=-1;i<=1;i++)block(i*5,37,18,1.25,2.1+i*.52,1,accent)
 }
 if(k===0){
  block(0,-49,0,2.6,12,2.6,dark)
  block(0,-61,0,6.5,6.5,6.5,gold,1)
 }else if(k===1){
  for(const side of [-1,1])block(side*25,-40,0,10,13,11,accent,.4,side*.69)
 }else{
  block(0,-44,0,12,7,13,dark)
  block(0,-51,0,8,7,9,accent,.7)
  block(0,-51,8,4,3,2,gold)
 }
 const side=yaw>0?1:-1
 function ear(i){
  block(i*41,-13,0,7,15,14,accent,.66)
  block(i*46,-13,0,3,9,9,pearl,.7)
 }
 ear(side)
 block(0,-13,0,[42,40,41][k],[30,30,29][k],29,k===1?accent:pearl,k===2?.68:.52)
 ear(-side)
 block(0,-12,22,36,24,12,k===1?pearl:accent,.62)
 block(0,-12,26,33,21,11,glass,.62)
 const blink=big&&Math.sin(t*2.15)>.984?1:7
 if(k===2){
  block(0,-12,36,15,15,5,pearl,1)
  block(0,-12,39,12,12,5,accent,1)
  block(1+s*2,-12,43,7,7,3,dark,1)
  block(-1+s*2,-14,46,2.8,2.8,1.6,light,1)
 }else{
  for(const i of [-1,1])block(13*i+1.7*s,-13,37,3.9,blink,1.65,light,.84,k===1?i*.1:0)
  for(let i=-1;i<=1;i++)block(i*2.2,-3-Math.abs(i)*.8,37,1.4,1,1,light,1)
 }
}
  let frame;
  function stop(){cancelAnimationFrame(frame);}
  function animate(host){
    stop();
    let last=0;
    function draw(t){
      if(!host.isConnected)return;
      if(!document.hidden&&!reduce.matches&&t-last>=66){
        last=t;
        for(const canvas of host.querySelectorAll('.agent-model')){
          const rect=canvas.getBoundingClientRect();
          if(rect.top<innerHeight&&rect.bottom>0)robot(canvas,t/1000);
        }
      }
      frame=requestAnimationFrame(draw);
    }
    frame=requestAnimationFrame(draw);
  }
  return {portrait,animate,stop};
}
