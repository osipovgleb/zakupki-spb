// The plan and independent purchases share the same units and rounding.
function purchaseMoney(n){
  return (n/100).toLocaleString('ru-RU',{style:'currency',currency:'RUB'});
}
function purchaseKopecks(raw){
  const value=raw.trim().replace(',','.');
  if(!value)return null;
  if(!/^\d+(\.\d{1,2})?$/.test(value))throw new Error('Введите цену с точностью до копейки');
  const [a,b='']=value.split('.');
  const n=Number(a+b.padEnd(2,'0'));
  if(n<=0||n>9e15)throw new Error('Проверьте цену за единицу');
  return n;
}
function purchaseTotal(quantity,price){
  const value=quantity.trim().replace(',','.');
  if(!value||price==null)return null;
  if(!/^\d{1,12}(\.\d{1,6})?$/.test(value))throw new Error('Проверьте количество');
  const [whole,fraction='']=value.split('.');
  const scale=10n**BigInt(fraction.length);
  const total=(BigInt(whole+fraction)*BigInt(price)+scale/2n)/scale;
  if(total<=0n||total>9000000000000000n)throw new Error('Проверьте стоимость позиции');
  return Number(total);
}
function purchaseSource(c){
  const p=c.plan||c.product||{};
  // Older plans used the registry notice as their only URL.
  const notice=c.plan&&/^https?:\/\/estore\.gz-spb\.ru\/electronicshop\/(?:procedure\/form\/view|procedures\/file\/download)\//i.test(c.url||'');
  return {offer:notice?'':c.url||'',spec:p.spec_url||(notice?c.url:'')};
}
function purchaseSummary(c,money=purchaseMoney){
  const p=c.plan||c.product||{};
  const quantity=p.quantity?[p.quantity,p.unit].filter(Boolean).join(' '):'';
  const amount=p.unit_kopecks!=null?money(p.unit_kopecks):'';
  const total=c.price_kopecks!=null?money(c.price_kopecks):'';
  const cost=quantity&&amount?[quantity+' × '+amount,total].filter(Boolean).join(' = '):
    [quantity,amount&&amount+' за ед.',total&&'Итого '+total].filter(Boolean).join(' · ');
  return [cost,p.supplier].filter(Boolean).join(' · ');
}
function purchaseFields(c,manual=false){
  const p=c.plan||c.product||{};
  const field=(value,attrs={})=>el('input',{class:'field',value:value??'',...attrs});
  const label=(caption,control)=>el('label',{},caption,control);
  const row=(...fields)=>el('div',{class:'flow-pair'},...fields);
  const decimal=value=>value==null?'':Math.floor(value/100)+','+String(value%100).padStart(2,'0');
  const qty=field(p.quantity,{inputmode:'decimal',placeholder:'Например, 35'});
  const unit=field(p.unit,{maxlength:40,required:!manual,placeholder:'шт, кг, л'});
  const price=field(decimal(p.unit_kopecks),{inputmode:'decimal',placeholder:'0,00'});
  const total=field(decimal(c.price_kopecks),{inputmode:'decimal',placeholder:'—',readonly:!manual});
  const supplier=field(p.supplier,{maxlength:300,placeholder:'Название или магазин'});
  const {offer,spec}=purchaseSource(c);
  const url=field(offer,{type:'url',placeholder:'https://',maxlength:2048,required:manual&&!c.id?.startsWith('manual-')&&!!c.id});
  const specUrl=field(spec,{type:'url',maxlength:2048,placeholder:'https://'});
  const parameters=el('div',{class:'item-params'});
  const pairs=new Map();
  const add=el('button',{type:'button',class:'btn item-add'},'+ Параметр');
  function append(param={}){
    const name=field(param.name,{maxlength:80,placeholder:'Объём','aria-label':'Название параметра'});
    const value=field(param.value,{maxlength:500,placeholder:'1,5 л','aria-label':'Значение параметра'});
    const remove=el('button',{class:'ghost',type:'button','aria-label':'Удалить параметр',onclick:()=>{
      pairs.delete(pair);pair.remove();add.disabled=false;
    }},icon('close'));
    const pair=el('div',{class:'item-param'},name,value,remove);
    pairs.set(pair,{name,value});parameters.append(pair);
    add.disabled=pairs.size>=64;
    return name;
  }
  for(const param of p.parameters||[])append(param);
  if(!pairs.size)append();
  add.onclick=()=>append().focus();
  let savedTotal=p.unit_kopecks==null?total.value:'';
  total.oninput=()=>{if(!total.readOnly)savedTotal=total.value;};
  function recalculate(){
    if(manual&&!price.value.trim()){
      if(total.readOnly)total.value=savedTotal;
      total.readOnly=false;return;
    }
    total.readOnly=true;
    try{total.value=decimal(purchaseTotal(qty.value,purchaseKopecks(price.value)));}
    catch{total.value='';}
  }
  qty.oninput=price.oninput=recalculate;
  recalculate();
  const fields=el('div',{class:'item-fields'},
    el('div',{class:'item-param-title'},'Основные параметры',add),parameters,
    row(label('Количество',qty),label('Единица',unit)),
    row(label('Цена за единицу, ₽',price),label('Общая стоимость, ₽',total)),
    label('Поставщик',supplier),label('Ссылка на товар или предложение',url),
    manual?null:label('Источник требований',specUrl));
  function read(){
    const rows=[];
    for(const {name,value} of pairs.values()){
      const key=name.value.trim(),val=value.value.trim();
      if(!key&&!val)continue;
      if(!key||!val){
        (key?value:name).focus();
        throw new Error('Заполните название и значение параметра или удалите строку');
      }
      rows.push({name:key,value:val});
    }
    const unit_kopecks=purchaseKopecks(price.value);
    purchaseTotal(qty.value,unit_kopecks);
    const product={quantity:qty.value.trim()||null,unit:unit.value.trim()||null,unit_kopecks,
      supplier:supplier.value.trim()||null,parameters:rows};
    return manual?{product,price:total.value,url:url.value.trim()}:
      {...product,url:url.value.trim()||null,spec_url:specUrl.value.trim()||null};
  }
  return {fields,read};
}
function purchaseDetail(c,link){
  const money=purchaseMoney;
  const p=c.plan||c.product||{},source=purchaseSource(c);
  const term=(name,value)=>[el('dt',{},name),el('dd',{},value||'—')];
  const pair=(name,value)=>el('div',{},...term(name,value));
  const quantity=[p.quantity,p.quantity&&p.unit].filter(Boolean).join(' ');
  const unitPrice=p.unit_kopecks!=null?money(p.unit_kopecks):'';
  const total=c.price_kopecks!=null?money(c.price_kopecks):'';
  const requirements=el('dl',{class:'item-info'});
  for(const {name,value} of p.parameters||[])requirements.append(...term(name,value));
  if(!p.parameters?.length)requirements.append(...term('Параметры',c.decision?'См. примечание':''));
  if(source.spec)requirements.append(...term('Источник требований',link('Открыть источник ↗',source.spec)));
  const supply=el('dl',{class:'item-info'},...term('Поставщик',p.supplier),
    ...term('Ссылка на товар',link('Открыть предложение ↗',source.offer)));
  if(c.delivery_date)supply.append(...term('Доставка',c.delivery_date.split('-').reverse().join('.')));
  return el('section',{class:'item-detail'},
    el('div',{class:'item-heading'},el('h3',{},c.title),c.plan?el('span',{},c.archived?'Архив':orderStates[p.status]):null),
    el('dl',{class:'item-cost'},pair('Количество',quantity),pair('Цена за единицу',unitPrice),pair('Общая стоимость',total)),
    requirements,supply);
}
