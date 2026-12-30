const {test}=require('node:test');
const assert=require('node:assert/strict');
const {readFileSync}=require('node:fs');
const {resolve}=require('node:path');
const vm=require('node:vm');

const ctx=vm.createContext({});
vm.runInContext(readFileSync(resolve(__dirname,'../src/purchase-fields.js'),'utf8'),ctx);

test('price and extended cost use exact kopecks, optional quotes and half-up rounding',()=>{
  const {purchaseKopecks:price,purchaseTotal:total}=ctx;
  assert.equal(total('35',price('213,55')),747425);
  assert.equal(total('1,5',price('1.01')),152);
  assert.equal(total('0.000001',price('5000')),1);
  assert.equal(total('35',price('')),null);
  assert.equal(total('',price('12.3')),null);
  for(const value of ['-1','1e5','1.555','0','90000000000000.01'])assert.throws(()=>price(value));
  for(const value of ['-1','1e5','1.0000001','0','999999999999'])assert.throws(()=>total(value,100000));
});

test('a legacy tender link never masquerades as a supplier offer',()=>{
  const url='http://estore.gz-spb.ru/electronicshop/procedure/form/view/123/';
  const source=ctx.purchaseSource({plan:{},url});
  assert.equal(source.offer,'');
  assert.equal(source.spec,url);
  const quoted=ctx.purchaseSource({plan:{spec_url:url},url:'https://example.org/product'});
  assert.equal(quoted.offer,'https://example.org/product');
  assert.equal(quoted.spec,url);
});

test('purchase lists expose the selected price, quantity and supplier without the full specification',()=>{
  const product={unit:'шт',quantity:'35',unit_kopecks:100,supplier:'Магазин',parameters:[{name:'Цвет',value:'Красный'}]};
  for(const key of ['plan','product']){
    const summary=ctx.purchaseSummary({[key]:product,price_kopecks:3500},n=>n/100+' ₽');
    assert.equal(summary,'35 шт × 1 ₽ = 35 ₽ · Магазин');
  }
  assert.equal(ctx.purchaseSummary({plan:{quantity:'35',unit:'шт'}},String),'35 шт');
});
