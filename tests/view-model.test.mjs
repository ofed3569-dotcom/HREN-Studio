// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

import {test} from 'node:test';
import assert from 'node:assert/strict';
import {StudioViewModel, expertDraft, preset} from '../ui/view-model.mjs';
import {createDesktopApi} from '../ui/desktop-api.mjs';
import {createViews} from '../ui/views.mjs';
import {errorMessage} from '../ui/messages.mjs';

const project = () => ({
  project: {name: 'Inbox', graph: {nodes:[{id:1}], edges:[]}, experts: []}, recent: []
});
const result = () => ({result:{trace:[{id:1},{id:4}], probabilities:[.2,.8]}});
function deferred() {
  let resolve;
  const promise = new Promise(done=>{resolve=done});
  return {promise,resolve};
}
async function model(handle) {
  const vm = new StudioViewModel((cmd,args)=>cmd==='new'?project():handle(cmd,args));
  await vm.load('new',{},'hello');
  return vm;
}

test('cancelled open preserves the current document and text', async () => {
  const vm=await model(()=>null);
  const old=vm.project;
  assert.equal(await vm.load('open',{}),null);
  assert.equal(vm.project,old);
  assert.equal(vm.text,'hello');
  assert.equal(vm.dirty,true);
});

test('save sends a snapshot and cannot erase a later edit', async () => {
  const wait=deferred();
  let payload;
  const vm=await model((cmd,data)=>{payload=data;return wait.promise});
  const saving=vm.save(true);
  vm.project.graph.nodes[0].id=2;
  wait.resolve(project());
  await saving;
  assert.equal(payload.graph.nodes[0].id,1);
  assert.ok(payload.copy && vm.dirty);
  await vm.save();
  assert.equal(vm.dirty,false);
});

test('project commands serialize; a rejected request releases the lock', async () => {
  const wait=deferred();
  const vm=await model(cmd=>cmd==='save'?wait.promise:Promise.reject(Error('broken file')));
  const saving=vm.save();
  await assert.rejects(vm.load('demo'), /busy/);
  wait.resolve(null);
  await saving;
  await assert.rejects(vm.load('open'),/broken file/);
  assert.equal(vm.project.name,'Inbox');
  assert.equal(await vm.save(),null);
});

test('graph and single-expert requests use different baseline semantics', async () => {
  const commands=[];
  const vm=await model((cmd,data)=>{commands.push([cmd,data]);return result()});
  vm.setComparison('8');
  await vm.predict('hello');
  assert.equal(commands[0][1].single,null);
  assert.equal(commands[0][1].compare,8);
  assert.deepEqual(vm.active,[1,4]);
  vm.selectSystem('4');
  await vm.predict('hello');
  assert.equal(commands[1][1].compare,null);
  assert.equal(commands[1][1].single,4);
  assert.deepEqual(vm.active,[]);
  assert.equal(vm.previous.target,'graph');
});

test('stale predictions cannot be attributed to different text or a new graph', async () => {
  for (const edit of [vm=>vm.setQuery('new'),vm=>vm.setComparison('4'),
    vm=>vm.selectSystem('3'),vm=>vm.setGraph({nodes:[],edges:[]})]) {
    const wait=deferred();
    const vm=await model(()=>wait.promise);
    const run=vm.predict('old');
    edit(vm);
    wait.resolve(result());
    assert.equal(await run,null);
    assert.equal(vm.output,null);
    assert.deepEqual(vm.active,[]);
  }
});

test('mutating an expert clears both the trace and the previous comparison', async () => {
  const vm=await model(cmd=>cmd==='predict'?result():project());
  await vm.predict('a');
  await vm.predict('b');
  assert.ok(vm.previous);
  await vm.editExpert('duplicate',{id:4});
  assert.equal(vm.output,null);
  assert.equal(vm.previous,null);
  assert.equal(vm.dirty,true);
});

test('editing a training draft does not mutate the committed config', () => {
  const expert={name:'First',samples:10,config:preset('fast')};
  const draft=expertDraft(expert);
  draft.config.epochs=99;
  assert.equal(expert.config.epochs,5);
  assert.equal(draft.source,'current');
  assert.equal(expertDraft().config.epochs,12);
  assert.equal(preset('quality').epochs,32);
});

test('desktop API preserves cancellation and translates protocol errors', async () => {
  const api=createDesktopApi(code=>'translated '+code,async (path,options)=>{
    assert.equal(options.method,'POST');
    assert.equal(options.headers['Content-Type'],'application/json');
    return path==='/api/open'?{ok:true,json:async()=>({ok:null})}:
      {ok:false,json:async()=>({error:'model'})};
  });
  assert.equal(await api.rpc('open'),null);
  await assert.rejects(api.rpc('import'),/translated model/);
});

test('memory-only chat omits previous messages when the project changes', async () => {
  const calls=[];
  const vm=await model((cmd,data)=>{calls.push(data);return cmd==='chat'?{}:project()});
  await vm.sendMessage('test',[],()=>({a:'yes',meta:''}));
  await vm.sendMessage('another',['A','B'],()=>({a:'A',meta:''}));
  assert.equal(calls[0].tokens,96);
  assert.equal(calls[1].tokens,0);
  assert.equal(calls[1].context,'test\nyes');
  await vm.load('open',{});
  assert.deepEqual(vm.chat,[]);
});

test('a screen can be rendered without a WebView or a running Rust process', () => {
  const views=createViews({t:(_,ru)=>ru,button:(_key,label)=>label});
  const state={recent:['example.hren'],recovery:true};
  const html=views.home({state});
  assert.match(html,/Создать проект/);
  assert.match(html,/example.hren/);
  assert.match(html,/контрольную точку/);
});

test('stop and progress bypass the training lock, with no stale progress or duplicate stop', async () => {
  const training=deferred(), progress=deferred();
  const calls=[];
  const vm=await model(cmd=>{
    calls.push(cmd);
    if(cmd==='train')return training.promise;
    if(cmd==='progress')return progress.promise;
    return true;
  });
  const result=vm.editExpert('train',{id:1});
  await assert.rejects(vm.exportExpert(1),/busy/);
  const poll=vm.trainingProgress();
  assert.equal(await vm.stopTraining(),true);
  assert.equal(await vm.stopTraining(),false);
  training.resolve({...project(),stopped:true});
  assert.equal((await result).stopped,true);
  progress.resolve({done:2,total:12});
  assert.equal(await poll,null);
  assert.equal(await vm.trainingProgress(),null);
  assert.equal(await vm.stopTraining(),false);
  assert.deepEqual(calls,['train','progress','stop']);
});

test('file selection preserves the draft on cancel and export leaves the project clean', async () => {
  const file={name:'training.csv',rows:20}, picks=[null,file];
  const vm=await model((cmd,data)=>{
    if(cmd==='csv')return picks.shift();
    if(cmd==='export')return data.id===2;
    if(cmd==='validate' && !data.graph.nodes.length)throw Error('Missing input');
    return true;
  });
  const draft=expertDraft();
  const initial=structuredClone(draft);
  assert.equal(await vm.chooseData(draft),false);
  assert.deepEqual(draft,initial);
  assert.equal(await vm.chooseData(draft),true);
  assert.deepEqual(draft.csv,file);
  assert.equal(draft.source,'csv');
  vm.dirty=false;
  assert.equal(await vm.exportExpert(2),true);
  assert.equal(await vm.validateGraph({nodes:[]}), 'Missing input');
  assert.equal(await vm.validateGraph(vm.project.graph),null);
  assert.equal(vm.dirty,false);
});

test('variants use the shared project and mark it as unsaved', async () => {
  const calls=[];
  const vm=await model((cmd,data)=>{calls.push(cmd);return data.graph?[{name:data.name,graph:data.graph}]:[]});
  vm.dirty=false;
  await vm.changeVariant('Parallel',vm.project.graph);
  assert.equal(vm.project.variants[0].name,'Parallel');
  assert.equal(vm.dirty,true);
  await vm.changeVariant('Parallel');
  assert.deepEqual(vm.project.variants,[]);
  assert.deepEqual(calls,['saveVariant','removeVariant']);
});

test('test set scores expire when the graph changes, including while a request is pending', async ()=>{
  const wait=deferred();
  let called=0;
  const vm=await model(()=>++called===1?{systems:[1]}:wait.promise);
  await vm.evaluate(true);
  assert.deepEqual(vm.evaluation.systems,[1]);
  const pending=vm.evaluate(false);
  vm.setGraph({nodes:[],edges:[]});
  wait.resolve({systems:[2]});
  assert.equal(await pending,null);
  assert.equal(vm.evaluation,null);
});

test('restoring and clearing checkpoints preserves an unsaved project',async ()=>{
  const vm=await model((cmd,data)=>cmd==='recover'?project():[]);
  await vm.load('recover',{slot:'009'});
  const opened=vm.project;
  await vm.dropCheckpoint('009');
  assert.equal(vm.project,opened);
  assert.equal(vm.dirty,true);
  assert.equal(vm.state.recovery,false);
});

test('built-in replies use the active graph without entering the external chat history',async()=>{
  const vm=await model((cmd,data)=>{
    assert.equal(cmd,'reply');assert.equal(data.ru,true);
    assert.deepEqual(data.graph,vm.project.graph);
    return {text:'Готово',result:{trace:[{id:2}]}};
  });
  vm.selectSystem('reply');
  await vm.reply('Мой заказ',true);
  assert.equal(vm.replies.length,1);
  assert.deepEqual(vm.active,[2]);
  assert.deepEqual(vm.chat,[]);
  vm.setGraph({nodes:[],edges:[]});
  assert.equal(vm.replies.length,0);
});

test('training device defaults to Auto and restores a persisted mode only on compatible hardware', async () => {
  const hardware = name=>({hardware:{trainingGpu:name},worker:{ready:false}});
  const unsupported = new StudioViewModel(()=>hardware(null));
  assert.equal(unsupported.trainingDevice,'auto');
  assert.equal(unsupported.trainingGpuAvailable,false);
  assert.equal(unsupported.setTrainingDevice('gpu'),false);
  assert.equal(unsupported.setTrainingDevice('invalid'),false);
  assert.equal(unsupported.setTrainingDevice('cpu'),true);
  assert.equal(unsupported.trainingDevice,'cpu');
  await unsupported.detectHardware();
  assert.equal(unsupported.trainingDevice,'cpu');

  const unavailable = new StudioViewModel(()=>hardware(null), undefined, 'gpu');
  await unavailable.detectHardware();
  assert.equal(unavailable.trainingDevice,'auto');
  const available = new StudioViewModel(()=>hardware('Test D3D11 Adapter'), undefined, 'gpu');
  assert.equal(available.trainingDevice,'auto');
  await available.detectHardware();
  assert.equal(available.trainingGpuAvailable,true);
  assert.equal(available.trainingDevice,'gpu');
  assert.equal(available.setTrainingDevice('auto'),true);
  assert.equal(available.trainingDevice,'auto');
  assert.equal(available.setTrainingDevice('gpu'),true);
  assert.equal(available.trainingDevice,'gpu');
  const corrupt = new StudioViewModel(()=>hardware('Test'), undefined, 'cuda');
  assert.equal(corrupt.trainingDevice,'auto');
});

test('all five training commands carry the selected device and preserve actual backend summaries', async () => {
  const calls=[];
  const actual={device:'gpu',adapter:'Test D3D11 Adapter',vram:123456,bufferBytes:4096};
  const vm=new StudioViewModel(async(cmd,data)=>{
    if(cmd==='hardware')return {hardware:{trainingGpu:'Test D3D11 Adapter'},worker:{}};
    calls.push([cmd,data]);
    if(cmd==='predict')return result();
    if(cmd==='chat')return {};
    return {...project(),training:actual};
  });
  await vm.detectHardware();
  for(const mode of ['auto','cpu','gpu']){
    assert(vm.setTrainingDevice(mode));
    const offset=calls.length;
    const demo=await vm.load('demo',{ru:true});
    assert.deepEqual(demo.training,actual);
    for(const cmd of ['add','train','resume','trainMixture']){
      const trained=await vm.editExpert(cmd,{id:1,config:preset('fast')});
      assert.deepEqual(trained.training,actual);
      assert.deepEqual(vm.state.training,actual);
    }
    assert.deepEqual(calls.slice(offset).map(([cmd,payload])=>[cmd,payload.device]),[
      ['demo',mode],['add',mode],['train',mode],['resume',mode],['trainMixture',mode]
    ]);
  }
  await vm.editExpert('duplicate',{id:1});
  await vm.predict('ordinary prediction');
  await vm.sendMessage('test',[],()=>({a:'yes',meta:''}));
  assert.deepEqual(calls.slice(-3).map(([cmd,data])=>[cmd,Object.hasOwn(data,'device')]),
    [['duplicate',false],['predict',false],['chat',false]]);
  assert.equal(calls.at(-1)[1].cuda,false);
});

test('training progress retains backend identity and reported memory without inference', async () => {
  const job=deferred();
  const actual={done:1,total:8,device:'gpu',adapter:'Test D3D11 Adapter',vram:0,bufferBytes:2064};
  const vm=await model(cmd=>cmd==='trainMixture'?job.promise:actual);
  const started=vm.editExpert('trainMixture',{});
  assert.deepEqual(await vm.trainingProgress(),actual);
  job.resolve({...project(),training:actual});
  assert.deepEqual((await started).training,actual);
  assert.equal(await vm.trainingProgress(),null);
});

test('device picker and actual summary are localized and omit unknown measurements', () => {
  const makeViews=t=>createViews({
    t,
    button:(id,label,_icon,cls,attrs)=>`<button data-action="${id}" class="${cls}" ${attrs}>${label}</button>`,
    esc:x=>String(x).replaceAll('<','&lt;').replaceAll('>','&gt;'),
    bytes:value=>value+' B'
  });
  const en=makeViews((en,ru)=>en);
  const ru=makeViews((en,ru)=>ru);
  const unavailable={trainingDevice:'auto',trainingGpuAvailable:false,hw:{trainingGpu:null}};
  assert.match(en.trainingPicker(unavailable),/data-action="device-auto"[^>]+aria-pressed="true"/);
  assert.match(en.trainingPicker(unavailable),/data-action="device-gpu"[^>]+disabled/);
  assert.match(ru.trainingPicker(unavailable),/Авто/);
  assert.match(ru.trainingPicker(unavailable),/Совместимый GPU не обнаружен/);
  const available={trainingDevice:'gpu',trainingGpuAvailable:true,hw:{trainingGpu:'<Test Card>'}};
  assert.match(en.trainingPicker(available),/data-action="device-gpu"[^>]+aria-pressed="true"/);
  assert.doesNotMatch(en.trainingPicker(available),/data-action="device-gpu"[^>]+disabled/);
  assert.match(en.trainingPicker(available),/&lt;Test Card&gt;/);
  assert.equal(en.trainingSummary(null),'');
  assert.equal(en.trainingSummary({device:'auto',adapter:'Unconfirmed'}),'');
  assert.equal(en.trainingSummary({device:'cpu',vram:null,bufferBytes:null}),'CPU');
  assert.equal(en.trainingSummary({device:'gpu',adapter:'Test',vram:0,bufferBytes:64}),
    'GPU · Test · VRAM 0 B · Compute buffers 64 B');
  assert.equal(ru.trainingSummary({device:'gpu',adapter:'Test',vram:null,bufferBytes:64}),
    'GPU · Test · Вычислительные буферы 64 B');
  for(const code of ['gpu_unavailable','gpu_memory','gpu_failed','device']){
    assert.notEqual(errorMessage(code,(en,ru)=>en),errorMessage('runtime',(en,ru)=>en));
    assert.notEqual(errorMessage(code,(en,ru)=>ru),errorMessage('runtime',(en,ru)=>ru));
  }
});
