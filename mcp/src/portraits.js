// The editor only changes local appearance. Existing agents have stable, unique names.
function agentPortraits({open,body,dialog,msg}){
  const kinds=['Поиск закупок','Проверка закупки','Проверка договора'];
  const shapes={blob:'Зефир',cube:'Куб',triangle:'Треугольник',sphere:'Шар',pill:'Капсула',drop:'Капля',cloud:'Облако',ghost:'Призрак'};
  const eyes={neutral:'Обычные',calm:'Точки',happy:'Радость',sleepy:'Сонные',squinted:'Прищур',inspecting:'Подмигивание'};
  const colors=['#76dfbd','#8abaff','#b69afa','#ff9ebc','#ff9665','#ffd462','#c5e971','#faf5ea','#34344b'];
  const storageKey=name=>'kanzo.mascot.v1.'+name;
  function defaults(name){
    const i=kinds.indexOf(name);
    const n=i>=0?i:Array.from(name).reduce((v,ch)=>(31*v+ch.codePointAt(0))>>>0,0);
    return {species:Object.keys(shapes)[n%Object.keys(shapes).length],color:colors[i>=0?i*2:n%colors.length],
      mood:i===2?'calm':'neutral'};
  }
  function settings(name){
    const config=defaults(name);
    try{
      const saved=JSON.parse(localStorage.getItem(storageKey(name)));
      if(saved){
        for(const [key,options] of Object.entries({species:shapes,mood:eyes})){
          if(typeof saved[key]==='string'&&Object.hasOwn(options,saved[key]))config[key]=saved[key];
        }
        if(typeof saved.color==='string'&&/^#[0-9a-f]{6}$/i.test(saved.color))config.color=saved.color;
      }
    }catch{}
    return config;
  }
  const stills=new Map();
  let kit;
  async function draw(canvas,config,yaw=-0.24,focus){
    try{
      kit??=import('/workspace/mascotkit.js');
      const {paint}=await kit;
      await paint(canvas,{...config},yaw,focus);
    }catch{
      // A plain avatar also works when the webview has disabled WebGL.
      const ctx=canvas.getContext('2d');
      if(!ctx)return;
      ctx.setTransform(canvas.width/100,0,0,canvas.height/100,0,0);
      ctx.clearRect(0,0,100,100);
      ctx.fillStyle=config.color;
      ctx.beginPath();ctx.arc(50,50,35,0,Math.PI*2);ctx.fill();
      ctx.fillStyle=parseInt(config.color.slice(3,5),16)<88?'#fff':'#222135';
      for(const x of [40,60]){
        ctx.beginPath();ctx.ellipse(x,49,3,5,0,0,Math.PI*2);ctx.fill();
      }
      if(dialog.open&&body.contains(canvas))msg('Для просмотра 3D нужен WebGL 2. Сейчас виден только цвет.');
    }
  }
  function portrait(name,large=false){
    const size=large?300:72;
    const node=el('canvas',{width:size,height:size,class:large?'agent-model':'agent-face','aria-hidden':true,'data-mascot':name});
    const config=settings(name);
    if(large)draw(node,config);
    else{
      const key=JSON.stringify(config);
      if(!stills.has(key)){
        if(stills.size>=64)stills.delete(stills.keys().next().value);
        const sample=node.cloneNode();
        stills.set(key,draw(sample,config).then(()=>sample));
      }
      stills.get(key).then(sample=>node.getContext('2d')?.drawImage(sample,0,0));
    }
    return node;
  }
  function stage(name){
    const label='Изменить маскота · '+name;
    return el('button',{type:'button',class:'agent-stage mascot-edit',title:label,'aria-label':label,onclick:()=>edit(name)},
      portrait(name,true),el('span',{},icon('rename')));
  }
  function edit(name){
    let draft=settings(name),yaw=-0.24;
    const action=(label,onclick,cls)=>el('button',{type:'button',class:cls,onclick},label);
    const preview=el('div',{class:'mascot-preview',title:'Потяните, чтобы повернуть. Двойной щелчок вернёт исходный ракурс.'});
    const options=el('div',{class:'mascot-options'});
    function render(){
      const canvas=el('canvas',{width:448,height:448,tabindex:0,'aria-label':'Повернуть фигурку мышью или стрелками'});
      let start;
      const turn=angle=>{yaw=angle;draw(canvas,draft,yaw);};
      canvas.onpointerdown=e=>{
        canvas.setPointerCapture(e.pointerId);
        start={x:e.clientX,angle:yaw};
      };
      canvas.onpointermove=e=>{
        if(start&&canvas.hasPointerCapture(e.pointerId))turn(start.angle+(e.clientX-start.x)*0.025);
      };
      canvas.onlostpointercapture=()=>{start=null;};
      canvas.onkeydown=e=>{
        if(e.key==='ArrowLeft'||e.key==='ArrowRight'){
          e.preventDefault();turn(yaw+(e.key==='ArrowLeft'?-1:1)*0.25);
        }
      };
      canvas.ondblclick=()=>turn(-0.24);
      preview.replaceChildren(canvas);
      turn(yaw);
    }
    function choices(label,key,items,example){
      const current=el('span',{},items[draft[key]]);
      const group=el('div',{class:'mascot-row',role:'group','aria-label':label});
      const buttons=[];
      for(const [value,title] of Object.entries(items)){
        const sample=el('canvas',{width:96,height:96,'aria-hidden':true});
        draw(sample,example(value),key==='species'?-0.24:0,key);
        const button=action(sample,()=>{
          draft[key]=value;
          yaw=-0.24;
          for(const b of buttons)b.setAttribute('aria-pressed',String(b===button));
          current.textContent=title;
          render();
        });
        button.title=title;
        button.setAttribute('aria-label',title);
        button.setAttribute('aria-pressed',String(draft[key]===value));
        buttons.push(button);
        group.append(button);
      }
      options.append(el('div',{class:'mascot-label'},label,current),group);
    }
    function paletteRow(){
      const custom=el('input',{type:'color',value:draft.color,title:'Свой цвет','aria-label':'Свой цвет'});
      const value=el('span',{},draft.color.toUpperCase());
      const row=el('div',{class:'mascot-colors',role:'group','aria-label':'Цвет'});
      const swatches=colors.map(color=>{
        const b=action('',()=>choose(color));
        b.style.backgroundColor=color;
        b.setAttribute('aria-label',color);
        b.setAttribute('aria-pressed',String(color===draft.color));
        return b;
      });
      function choose(color){
        draft.color=custom.value=color;
        value.textContent=color.toUpperCase();
        swatches.forEach((b,i)=>b.setAttribute('aria-pressed',String(colors[i]===color)));
        render();
      }
      custom.oninput=()=>choose(custom.value);
      row.append(...swatches,custom);
      options.append(el('div',{class:'mascot-label'},'Цвет',value),row);
    }
    function controls(){
      options.replaceChildren();
      const plain={color:'#adadce',mood:'neutral',species:'sphere'};
      choices('Форма','species',shapes,species=>({...plain,species}));
      paletteRow();
      choices('Глаза','mood',eyes,mood=>({...plain,mood}));
    }
    function save(){
      try{localStorage.setItem(storageKey(name),JSON.stringify(draft));}
      catch{msg('Не удалось сохранить маскота. Разрешите локальное хранение данных.');return;}
      for(const canvas of document.querySelectorAll('canvas[data-mascot]')){
        if(canvas.dataset.mascot===name)canvas.replaceWith(portrait(name,canvas.classList.contains('agent-model')));
      }
      dialog.close();
    }
    open('Маскот · '+name);
    body.append(preview,options,el('div',{class:'mascot-actions'},
      action('Сбросить',()=>{draft=defaults(name);yaw=-0.24;controls();render();}),
      action('Отмена',()=>dialog.close()),action('Сохранить',save,'do')));
    controls();
    render();
  }
  return {portrait,stage};
}
