// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

import {test} from 'node:test';
import assert from 'node:assert/strict';
import {StudioViewModel, expertDraft, feedbackDraft, preset, parseNamedQuery, expertArchitecture, validateArchitecture, parseLayerWidths, capacityFor, capacityLayers, ARCHITECTURE_CAPACITIES, trainingPosition, VISION_FIELDS, hasVisionFields} from '../ui/view-model.mjs';
import {createDesktopApi} from '../ui/desktop-api.mjs';
import {createViews} from '../ui/views.mjs';
import {errorMessage} from '../ui/messages.mjs';
import graphTools from '../ui/graph-model.js';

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

const signalExpert = {id:1,name:'Sensor',kind:'signal',inputs:['load','ambient'],labels:['heat'],epochs:2,width:64,params:10};
const replyExpert = {id:2,name:'Reply',kind:'reply',inputs:[],labels:['<eos>','check','tracking'],epochs:2,width:32,params:20};
const flowProject=()=>({project:{name:'Flow',experts:[signalExpert,replyExpert],
  graph:graphTools.buildFlowTemplate([signalExpert,replyExpert]),
  demoScenario:'network',exampleInput:'{"load":0.72,"ambient":0.38,"text":"urgent package"}'},recent:[]});

test('expert kind and architecture are sent to the correct CSV and training commands', async ()=>{
  const calls=[];
  const vm=new StudioViewModel((cmd,args)=>{
    calls.push([cmd,args]);
    if(cmd==='csv')return {name:'signal.csv',rows:8};
    return flowProject();
  },undefined,'auto',graphTools);
  await vm.load('new',{});
  const draft=expertDraft();
  draft.kind='signal';
  draft.architecture={family:'dense',activation:'relu',layers:[512,256]};
  assert.equal(await vm.chooseData(draft),true);
  assert.deepEqual(calls.at(-1),['csv',{kind:'signal',source:'csv'}]);
  await vm.editExpert('add',draft);
  assert.equal(calls.at(-1)[1].kind,'signal');
  assert.deepEqual(calls.at(-1)[1].architecture,draft.architecture);
  assert(!Object.hasOwn(calls.at(-1)[1],'width'));
  await vm.editExpert('add',{kind:'signal',width:128,source:'example'});
  assert.equal(calls.at(-1)[1].width,128);
  assert(!Object.hasOwn(calls.at(-1)[1],'architecture'));
  const existing=expertDraft({...signalExpert,config:preset('fast'),samples:8});
  assert.equal(existing.width,64);
  await vm.editExpert('train',existing);
  assert(!Object.hasOwn(calls.at(-1)[1],'width'));
  assert(!Object.hasOwn(calls.at(-1)[1],'architecture'));
  assert.equal(expertDraft().width,32);
  assert.deepEqual(expertDraft().architecture,{family:'dense',activation:'tanh',layers:[32]});
});

test('flow input example and prediction retain actual text, values and executed nodes',async()=>{
  let request;
  const result={labels:[],probabilities:[],values:{heat:.125},text:'check tracking',rounds:2,
    trace:[{id:1,round:1},{id:2,round:1},{id:1,round:2},{id:2,round:2}],active:20,total:30,elapsed_ms:2};
  const vm=new StudioViewModel((cmd,args)=>{
    if(cmd==='predict'){request=args;return {result,rss:20};}
    if(cmd==='evaluate')return {task:'signal',systems:[{mae:.1,rmse:.2,total:2}]};
    return flowProject();
  },undefined,'auto',graphTools);
  await vm.load('demo',{scenario:'network'},'fallback');
  assert(vm.isFlowTarget());
  assert.deepEqual(vm.inputFields(),['ambient','load']);
  assert.equal(vm.text,vm.project.exampleInput);
  vm.setComparison('1');
  assert.equal(vm.compare,'');
  await vm.predict(vm.text);
  assert.equal(request.compare,null);
  assert.equal(request.text,vm.project.exampleInput);
  assert.deepEqual(vm.output.result,result);
  assert.deepEqual(vm.active,[1,2]);
  assert.equal((await vm.evaluate(true)).task,'signal');
  vm.selectSystem('1');
  assert(vm.isFlowTarget());
  assert.deepEqual(vm.inputFields(),['load','ambient']);
  assert.equal(vm.inputExample(),'{"load":0.5,"ambient":0.5}');
});

test('HREN views show numerical values, generated text, rounds and held-out task metrics',()=>{
  const esc=value=>String(value??'').replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;').replaceAll('"','&quot;');
  const views=createViews({
    t:(en,ru)=>en,esc,
    icon:()=>'',button:(id,label)=>`<button data-action="${id}">${label}</button>`,
    mini:()=>'',opt:(v,label)=>`<option value="${v}">${label}</option>`,
    field:(label,body)=>`<label>${label}${body}</label>`,
    num:String,bytes:String,pct:value=>(value*100).toFixed(2)+'%',kindName:String
  });
  const result={labels:[],probabilities:[],values:{risk:-.125,margin:.75},text:'<action>',rounds:2,
    trace:[{round:1,kind:'memory',values:{heat:0}},{round:2,kind:'expert',expert:2,text:'preview',text_truncated:true}],
    active:20,total:30,elapsed_ms:1.2};
  const model={project:flowProject().project,output:{result,rss:10},evaluation:null,previous:null,
    target:'graph',worker:{},text:'{"load":0.7,"ambient":-0.2}',compare:'',chat:[],isFlowTarget:()=>true,inputFields:()=>['load','ambient'],inputExample:()=> '{"load":0.5,"ambient":0.5}',namedQuery:()=>({load:0.7,ambient:-0.2})};
  const html=views.resultPanel(model);
  assert.match(html,/-0\.125/);
  assert.match(html,/0\.75/);
  assert.match(html,/&lt;action&gt;/);
  assert.match(html,/Round 1/);
  assert.match(html,/Round 2/);
  assert.match(html,/preview/);
  assert.doesNotMatch(html,/%/);
  const play=views.playground(model);
  assert.doesNotMatch(play,/id="compare"/);
  assert.match(play,/type="number" min="-1" max="1" step="any" required data-named-input="load" value="0.7"/);
  assert.match(play,/data-named-input="ambient" value="-0.2"/);
  assert.match(play,/<details id="queryAdvanced" >/);
  assert.match(play,/data-named-text/);
  assert.match(play,/id="query"/);
  assert.match(play,/Use example input/);
  assert.match(play,/Demo test set/);
  const evaluation=views.resultPanel({...model,evaluation:{task:'signal',labels:['risk'],systems:[{
    mae:.01,rmse:.02,total:4,elapsed_ms:1.1,fields:[{mae:.01,rmse:.02}]}],skipped:1,skippedNames:['<old>']}});
  assert.match(evaluation,/MAE/);
  assert.match(evaluation,/RMSE/);
  assert.match(evaluation,/0\.01000/);
  assert.match(evaluation,/&lt;old&gt;/);
  assert.doesNotMatch(evaluation,/%/);
  const textEvaluation=views.resultPanel({...model,evaluation:{task:'reply',systems:[{accuracy:.75,correct:3,total:4,elapsed_ms:1.1}]}});
  assert.match(textEvaluation,/Exact match/);
  assert.match(textEvaluation,/75\.00%/);
});

test('named input edits preserve other channels and invalid drafts without coercion',async()=>{
  const text='quote " and comma, braces { } and backslash \\';
  const base={load:0.72,ambient:0.38,extra:-0.5,text};
  assert.deepEqual(parseNamedQuery(JSON.stringify(base)),base);
  assert.deepEqual(parseNamedQuery(''),{});
  assert.equal(parseNamedQuery('{"load":0.2,"load":0.8}'),null);
  assert.equal(parseNamedQuery('{"load":0.2,"extra":{"x":1,"x":2}}'),null);
  assert.equal(parseNamedQuery('{"load":1e999}'),null);
  assert.equal(parseNamedQuery('{"load":'),null);
  assert.equal(parseNamedQuery('[]'),null);

  const vm=new StudioViewModel(cmd=>cmd==='predict'?{result:{trace:[{id:1}],values:{heat:0.5}},rss:1}:flowProject(),
    undefined,'auto',graphTools);
  await vm.load('demo',{scenario:'network'});
  vm.setQuery(JSON.stringify(base));
  await vm.predict(vm.text);
  assert(vm.output);
  assert(vm.setNamedInput('load','-0.2'));
  assert.equal(vm.output,null);
  assert.deepEqual(JSON.parse(vm.text),{...base,load:-.2});
  assert(vm.setNamedInput('load','2'));
  assert.equal(JSON.parse(vm.text).load,2);
  assert(vm.setNamedInput('load','0x1'));
  assert.equal(JSON.parse(vm.text).load,'0x1'); // invalid decimal remains invalid
  assert(vm.setNamedInput('load','0'));
  assert.equal(JSON.parse(vm.text).load,0);
  assert(vm.setNamedInput('load',''));
  assert(!Object.hasOwn(JSON.parse(vm.text),'load')); // a missing field is never zero
  assert(vm.setNamedInput('text','changed'));
  assert.equal(JSON.parse(vm.text).text,'changed');
  assert.equal(JSON.parse(vm.text).extra,-.5);

  const malformed='{"load":0.2,"load":0.8}';
  vm.setQuery(malformed);
  assert(!vm.setNamedInput('ambient','0.7'));
  assert.equal(vm.text,malformed);
  vm.setQuery('{"load":0.1,"ambient":"invalid","extra":0.25}');
  assert(vm.setNamedInput('load','0.4'));
  assert.equal(JSON.parse(vm.text).ambient,'invalid');
  vm.useInputExample();
  assert.deepEqual(JSON.parse(vm.text),{load:.72,ambient:.38,extra:.25,text:'urgent package'});
});

test('architecture choice supports arbitrary widths and residual equal-layer constraints',()=>{
  const dense={family:'dense',activation:'leaky_relu',layers:[32768,17,1]};
  assert(validateArchitecture(dense));
  assert.deepEqual(parseLayerWidths('32768, 17, 1'),dense.layers);
  assert.equal(parseLayerWidths('512, 0'),null);
  assert.equal(parseLayerWidths('32769'),null);
  assert.equal(parseLayerWidths('512.5'),null);
  assert.equal(parseLayerWidths('512,'),null);
  assert.equal(parseLayerWidths(Array.from({length:33},()=>32).join(',')),null);
  assert(!validateArchitecture({family:'residual',activation:'relu',layers:[512,256]}));
  assert(!validateArchitecture({family:'residual',activation:'relu',layers:[512]}));
  assert(validateArchitecture({family:'residual',activation:'relu',layers:[512,512]}));
  for(const name of Object.keys(ARCHITECTURE_CAPACITIES)){
    assert(validateArchitecture({family:'residual',activation:'tanh',layers:capacityLayers(name,'residual')}));
    assert.equal(capacityFor(capacityLayers(name,'residual'),'residual'),name);
  }
  assert.deepEqual(capacityLayers('large'),[2048,1024,512]);
  assert.deepEqual(capacityLayers('high'),[4096,2048,1024]);
  assert.deepEqual(expertArchitecture({width:256}),{family:'dense',activation:'tanh',layers:[256]});
  const stored={family:'residual',activation:'relu',layers:[512,512,512]};
  const draft=expertDraft({architecture:stored,width:32,config:preset('fast'),samples:2});
  assert.deepEqual(draft.architecture,stored);
  draft.architecture.layers[0]=1;
  assert.equal(stored.layers[0],512);
});

test('resource estimates serialize requests, skip stale queued drafts and ignore stale results and errors',async()=>{
  const pending=[];
  let active=0,maximum=0;
  const request=(cmd,payload)=>{
    if(cmd==='estimate'){
      let resolve,reject;
      active++;maximum=Math.max(maximum,active);
      const promise=new Promise((yes,no)=>{resolve=yes;reject=no});
      pending.push({payload,resolve,reject});
      return promise.finally(()=>{active--});
    }
    return flowProject();
  };
  const vm=new StudioViewModel(request,undefined,'cpu',graphTools);
  await vm.load('new',{});
  const draft=expertDraft();
  draft.kind='signal';
  draft.source='csv';
  draft.csv={name:'sensor.csv',rows:8};
  const first=vm.estimateExpert(draft);
  assert.equal(vm.estimateStatus,'pending');
  assert.deepEqual(pending[0].payload,{kind:'signal',source:'csv',csv:{name:'sensor.csv',rows:8},
    architecture:{family:'dense',activation:'tanh',layers:[32]},config:preset('balanced'),device:'cpu',
    profile:'balanced',validationPercent:20,seed:42});
  draft.architecture={family:'dense',activation:'relu',layers:[128,64]};
  const second=vm.estimateExpert(draft);
  draft.architecture={family:'dense',activation:'relu',layers:[512,256]};
  const latest=vm.estimateExpert(draft);
  assert.equal(pending.length,1);
  assert.equal(active,1);
  pending[0].reject(Error('obsolete error'));
  assert.equal(await first,null);
  assert.equal(await second,null);
  assert.equal(pending.length,2);
  assert.deepEqual(pending[1].payload.architecture,draft.architecture);
  const report={architecture:draft.architecture,params:132000,fits:true};
  pending[1].resolve(report);
  assert.deepEqual(await latest,report);
  assert.equal(maximum,1);
  assert.equal(vm.estimateStatus,'ready');
  assert.deepEqual(vm.estimate,report);
  assert.equal(vm.estimateError,'');
  const stale=vm.estimateExpert(draft);
  vm.setTrainingDevice('auto');
  pending[2].resolve({fits:false});
  assert.equal(await stale,null);
  assert.equal(vm.estimateStatus,'idle');
  assert.equal(vm.estimate,null);
  const failed=vm.estimateExpert(draft);
  pending[3].reject(Error('Reduce model size'));
  assert.equal(await failed,null);
  assert.equal(vm.estimateStatus,'error');
  assert.equal(vm.estimateError,'Reduce model size');
  draft.architecture.layers=[0];
  assert.equal(await vm.estimateExpert(draft),null);
  assert.equal(vm.estimateStatus,'invalid');
  assert.equal(pending.length,4);
  const current=expertDraft({...signalExpert,id:1,samples:8,config:preset('fast')});
  const existing=vm.estimateExpert(current);
  assert.equal(pending[4].payload.id,1);
  assert.equal(pending[4].payload.source,'current');
  assert.deepEqual(pending[4].payload.architecture,{family:'dense',activation:'tanh',layers:[64]});
  pending[4].resolve({fits:false});
  assert.deepEqual(await existing,{fits:false});
  assert.equal(maximum,1);
});

test('exclusive session command drains an in-flight estimate and cancels queued estimates',async()=>{
  const first=deferred(),saving=deferred();
  const calls=[];
  const vm=new StudioViewModel(cmd=>{
    calls.push(cmd);
    if(cmd==='estimate')return first.promise;
    if(cmd==='save')return saving.promise;
    return flowProject();
  },undefined,'auto',graphTools);
  await vm.load('new',{});
  const draft=expertDraft();
  const estimating=vm.estimateExpert(draft);
  draft.architecture.layers=[128,64];
  const queued=vm.estimateExpert(draft);
  const save=vm.save();
  assert.deepEqual(calls,['new','estimate']);
  assert.equal(await vm.estimateExpert(draft),null);
  assert.deepEqual(calls,['new','estimate']);
  first.resolve({fits:true});
  assert.equal(await estimating,null);
  assert.equal(await queued,null);
  assert.deepEqual(calls,['new','estimate','save']);
  assert.equal(await vm.estimateExpert(draft),null);
  assert.deepEqual(calls,['new','estimate','save']);
  saving.resolve(flowProject());
  await save;
  assert.deepEqual(await vm.estimateExpert(draft),{fits:true});
  assert.deepEqual(calls,['new','estimate','save','estimate']);
});

test('genuine busy on an estimate retries a bounded number of times',async()=>{
  let count=0;
  const vm=new StudioViewModel(cmd=>{
    if(cmd==='estimate'){
      count++;
      if(count===1)throw Error('busy');
      if(count<=2)return {fits:true};
      throw Error('busy');
    }
    return flowProject();
  });
  await vm.load('new',{});
  const draft=expertDraft();
  assert.deepEqual(await vm.estimateExpert(draft),{fits:true});
  assert.equal(count,2);
  assert.equal(vm.estimateStatus,'ready');
  assert.equal(await vm.estimateExpert(draft),null);
  assert.equal(count,5);
  assert.equal(vm.estimateStatus,'error');
  assert.equal(vm.estimateError,'busy');
});

test('resource estimate renders data and budget limits, errors and explicit suggestions',()=>{
  const views=createViews({t:(en,ru)=>en,esc:String,num:String,bytes:x=>x==null?'—':x+' B',
    button:(id,label)=>`<button data-action="${id}">${label}</button>`});
  const architecture={family:'dense',activation:'relu',layers:[512,256]};
  const estimate={architecture,inputs:4,outputs:2,rows:100,params:132000,modelBytes:1584000,
    storageBytes:2200000,trainingRamBytes:3000000,ramAvailableBytes:4000000,fitsRam:true,
    projectBytes:5000000,projectLimitBytes:10000000,fitsProject:true,
    gpu:{available:true,adapter:'Test GPU',requiredBytes:500000,freeBytes:700000,batchRows:32,fits:true},
    fits:true,work:13200000,estimatedDevice:'gpu',limits:{modelBytes:8000000},
    trainingConfig:{epochs:7,rate:.003},optimizerSteps:35,trainingSamples:80,validationSamples:20,effectiveRate:.003,
    suggested:{family:'dense',activation:'relu',layers:[256,128,64]}};
  const html=views.resourceEstimate({estimateStatus:'ready',estimate,trainingDevice:'auto'},true,architecture);
  assert.match(html,/132000/);
  assert.match(html,/3000000 B \/ 4000000 B/);
  assert.match(html,/500000 B \/ 700000 B/);
  assert.match(html,/Test GPU/);
  assert.match(html,/Estimated device GPU/);
  assert.match(html,/13200000/);
  assert.match(html,/80 \/ 20/);
  assert.match(html,/0\.003/);
  assert.match(html,/data-action="architecture-suggested"/);
  assert.match(views.resourceEstimate({estimateStatus:'ready',estimate:{...estimate,fits:false,fitsRam:false},trainingDevice:'cpu'},true,architecture),/Does not fit/);
  assert.match(views.resourceEstimate({estimateStatus:'error',estimateError:'Invalid architecture'},true,architecture),/Invalid architecture/);
  assert.match(views.resourceEstimate({estimateStatus:'error',estimateError:'Invalid architecture'},true,architecture),/data-action="estimateNow"/);
});

test('training position uses only reported within-epoch rows and keeps legacy progress',()=>{
  assert.deepEqual(trainingPosition({done:2,total:10,elapsed:4,eta:16}),{position:2,eta:16,hasRows:false,rows:0});
  assert.deepEqual(trainingPosition({done:2,total:10,epochRows:25,epochTotal:100,elapsed:9,eta:30}),
    {position:2.25,eta:31,hasRows:true,rows:25});
  assert.equal(trainingPosition({done:10,total:10,epochRows:100,epochTotal:100,elapsed:20}).position,10);
});

test('self-learning sources and URL loading capture real selected data and retain split settings',async()=>{
  const calls=[];
  const vm=new StudioViewModel((cmd,args)=>{
    calls.push([cmd,args]);
    if(cmd==='csv'||cmd==='loadUrl')return {name:'corpus',rows:12,preview:[{text:'context',label:'continuation'}]};
    if(cmd==='estimate')return {fits:true,trainingConfig:{...preset('fast'),epochs:7},optimizerSteps:21,trainingSamples:10,validationSamples:2};
    return flowProject();
  },undefined,'cpu',graphTools);
  await vm.load('new',{});
  const draft=expertDraft();
  draft.kind='reply';
  draft.seed=2027;
  for(const source of ['self-text','self-vtt','self-srt']){
    assert(await vm.chooseData(draft,source));
    assert.equal(draft.source,source);
    assert.deepEqual(calls.at(-1),['csv',{kind:'reply',source}]);
    assert.equal(draft.csv.preview[0].label,'continuation');
  }
  await assert.rejects(vm.loadUrl(draft,'file:///tmp/x.txt'),/url/);
  await assert.rejects(vm.loadUrl(draft,'https://u:p@example.org/'),/url/);
  assert(await vm.loadUrl(draft,'https://example.org/captions.vtt'));
  assert.equal(draft.source,'self-url');
  assert.deepEqual(calls.at(-1),['loadUrl',{kind:'reply',url:'https://example.org/captions.vtt'}]);
  const estimate=await vm.estimateExpert(draft);
  assert.equal(estimate.trainingConfig.epochs,7);
  assert.equal(calls.at(-1)[1].validationPercent,20);
  assert.equal(calls.at(-1)[1].seed,2027);
  await vm.editExpert('add',draft);
  assert.equal(calls.at(-1)[1].profile,'balanced');
  assert.equal(calls.at(-1)[1].source,'self-url');
  assert.equal(calls.at(-1)[1].validationPercent,20);
  assert.equal(calls.at(-1)[1].seed,2027);
});

test('single-expert evaluation and teaching send exact confirmed targets',async()=>{
  const calls=[];
  const vm=new StudioViewModel((cmd,args)=>{
    calls.push([cmd,args]);
    if(cmd==='evaluate')return {task:'signal',systems:[{total:4,mae:0.1}]};
    return flowProject();
  },undefined,'cpu',graphTools);
  await vm.load('new',{});
  vm.selectSystem('1');
  await vm.evaluate(true);
  assert.equal(calls.at(-1)[1].single,1);
  assert.equal(calls.at(-1)[1].demo,false);
  const expert={...signalExpert,config:preset('balanced'),learning:{seed:99}};
  assert.equal(feedbackDraft(expert,'{"load":0.2,"ambient":0.4}','{"heat":2}'),null);
  assert.equal(feedbackDraft(expert,'input','{"heat":0.4,"extra":0}'),null);
  assert.equal(feedbackDraft(expert,'input','{"heat":0.1,"heat":0.2}'),null);
  const draft=feedbackDraft(expert,'{"load":0.2,"ambient":0.4}','{"heat":0.5}');
  assert.deepEqual(draft.sample,{text:'{"load":0.2,"ambient":0.4}',label:'{"heat":0.5}'});
  assert.equal(draft.config.epochs,5);
  await vm.editExpert('train',draft);
  assert.equal(calls.at(-1)[1].source,'feedback');
  assert.equal(calls.at(-1)[1].seed,99);
  assert.equal(calls.at(-1)[1].validationPercent,0);
  assert.equal(feedbackDraft({...expert,epochs:0},'input','{"heat":0.5}'),null);
});

test('visual folders, image input and graph goal use real backend commands',async()=>{
  const calls=[];
  const vm=new StudioViewModel((cmd,args)=>{
    calls.push([cmd,args]);
    if(cmd==='loadImages'||cmd==='loadVideo')return {name:'Pictures',source:args.source??'self-video',rows:64,files:4,preview:[{text:'{"p00_r":0}',label:'{"r":1}'}]};
    if(cmd==='imageInput')return {text:'{"load":0.2,"ambient":0.4}',name:'image.png'};
    if(cmd==='trainGoal')return {...flowProject(),training:{device:'cpu',done:3,total:3,initial_loss:.3,loss:.2,accepted:1}};
    if(cmd==='hardware')return {trainingGpu:'GPU'};
    return flowProject();
  },undefined,'gpu',graphTools);
  await vm.load('new',{});
  const draft=expertDraft();
  draft.kind='signal';
  assert(await vm.loadImages(draft,'self-images',123));
  assert.equal(draft.seed,123);
  assert.deepEqual(calls.at(-1),['loadImages',{kind:'signal',source:'self-images',seed:123}]);
  assert.equal(draft.csv.files,4);
  assert(await vm.loadImages(draft,'self-frames'));
  assert.equal(draft.source,'self-frames');
  assert(await vm.loadVideo(draft,456));
  assert.equal(draft.source,'self-video');
  assert.equal(draft.seed,456);
  assert.deepEqual(calls.at(-1),['loadVideo',{kind:'signal',seed:456}]);
  draft.kind='signal-classifier';
  assert(await vm.loadImages(draft,'image-classes'));
  assert.equal(calls.at(-1)[1].kind,'signal-classifier');
  vm.selectSystem('1');
  assert(await vm.chooseImage());
  assert.deepEqual(calls.at(-1),['imageInput',{id:1}]);
  assert.deepEqual(JSON.parse(vm.text),{load:.2,ambient:.4});
  vm.selectSystem('graph');
  const config={iterations:3,step:.01,seed:42};
  const trained=await vm.editExpert('trainGoal',{config});
  assert.equal(calls.at(-1)[0],'trainGoal');
  assert.equal(calls.at(-1)[1].device,'cpu');
  assert.deepEqual(calls.at(-1)[1].config,config);
  assert.equal(trained.training.loss,.2);
  assert(vm.dirty);
});

const visualExpert={...signalExpert,id:7,name:'Visual',inputs:VISION_FIELDS.slice().reverse(),labels:VISION_FIELDS.slice(),learning:{source:'csv'}};
const visualValues=Object.fromEntries(VISION_FIELDS.map((name,i)=>[name,i/2048]));
const visualData={name:'images',rows:8,files:4,tokensPerImage:196,dimensions:192,preview:[]};
const imageData={name:'photo.png',text:JSON.stringify(visualValues),tokensPerImage:196,dimensions:192,elapsedMs:387};
function visionProject(visionReady=true){
  return {visionReady,recent:[],project:{name:'Vision',experts:[signalExpert,visualExpert],exampleInput:JSON.stringify({load:.2,ambient:.4,extra:.5,text:'Inspect this image'}),
    graph:{rounds:1,nodes:[{id:1,kind:'input'},{id:2,kind:'expert',expert:1},{id:3,kind:'expert',expert:7},{id:4,kind:'output'}],
      edges:[{from:1,to:2},{from:1,to:3},{from:2,to:4},{from:3,to:4}]}}};
}

test('DeiT sources require installed weights and use the exact dataset protocol',async()=>{
  const calls=[];
  let install=null;
  const vm=new StudioViewModel((cmd,args)=>{
    calls.push([cmd,args]);
    if(cmd==='installVision')return install;
    if(cmd==='loadImages'||cmd==='loadVideo')return visualData;
    return visionProject(false);
  },undefined,'cpu',graphTools);
  await vm.initialize();
  const draft=expertDraft();
  draft.kind='signal';
  await assert.rejects(vm.loadImages(draft,'deit-images',55),/vision_unavailable/);
  await assert.rejects(vm.exportVisionTokens(),/vision_unavailable/);
  assert.equal(calls.length,1);
  assert.equal(await vm.installVision(false),null);
  assert.deepEqual(calls.at(-1),['installVision',{download:false}]);
  assert.equal(vm.state.visionReady,false);
  install={ready:true};
  assert.deepEqual(await vm.installVision(true),install);
  assert.deepEqual(calls.at(-1),['installVision',{download:true}]);
  assert.equal(vm.state.visionReady,true);
  for(const source of ['deit-images','deit-frames']){
    assert(await vm.loadImages(draft,source,55));
    assert.deepEqual(calls.at(-1),['loadImages',{kind:'signal',source,seed:55}]);
    assert.equal(draft.source,source);
    assert.equal(draft.seed,55);
    assert.equal(draft.csv.tokensPerImage,196);
    assert.equal(draft.csv.dimensions,192);
  }
  assert(await vm.loadVideo(draft,56,'deit-video'));
  assert.deepEqual(calls.at(-1),['loadVideo',{kind:'signal',source:'deit-video',seed:56}]);
  assert.equal(draft.source,'deit-video');
  draft.kind='signal-classifier';
  assert(await vm.loadImages(draft,'deit-classes'));
  assert.deepEqual(calls.at(-1),['loadImages',{kind:'signal-classifier',source:'deit-classes',seed:56}]);
  await vm.load('open',{});
  assert.equal(vm.state.visionReady,false);
});

test('cancelling visual data preparation bypasses the session lock and preserves the selected dataset',async()=>{
  const job=deferred(),calls=[];
  const vm=new StudioViewModel((cmd,args)=>{
    calls.push([cmd,args]);
    if(cmd==='loadVideo')return job.promise;
    if(cmd==='stop')return {};
    if(cmd==='loadImages')return visualData;
    return visionProject();
  },undefined,'auto',graphTools);
  await vm.initialize();
  const draft=expertDraft();
  draft.kind='signal';
  await vm.loadImages(draft,'deit-images',41);
  const old=structuredClone(draft);
  const preparation=vm.loadVideo(draft,42,'deit-video');
  await assert.rejects(vm.installVision(false),/busy/);
  assert(await vm.stopTraining());
  assert.equal(await vm.stopTraining(),false);
  assert.deepEqual(calls.at(-1),['stop',undefined]);
  job.resolve(null);
  assert.equal(await preparation,false);
  assert.deepEqual(draft,old);
  assert.equal(await vm.stopTraining(),false);
  assert(await vm.loadImages(draft,'deit-frames',43));
});

test('imported DeiT experts and direct graph input accept image embeddings without losing other channels',async()=>{
  const calls=[];
  const vm=new StudioViewModel((cmd,args)=>{
    calls.push([cmd,args]);
    if(cmd==='imageInput')return imageData;
    if(cmd==='exportVisionTokens')return {tokensPerImage:196,dimensions:192};
    return visionProject();
  },undefined,'auto',graphTools);
  await vm.load('open',{});
  assert(hasVisionFields(visualExpert.inputs));
  assert(!hasVisionFields([...VISION_FIELDS.slice(1),'deit_192']));
  assert(!hasVisionFields([...VISION_FIELDS.slice(1),VISION_FIELDS[1]]));
  assert.equal(vm.visionExpert()?.id,7);
  assert.equal(vm.inputExample().includes('deit_000'),false);
  assert.deepEqual(await vm.chooseImage(),imageData);
  assert.deepEqual(calls.at(-1),['imageInput',{id:7}]);
  assert.deepEqual(vm.namedQuery(),{load:.2,ambient:.4,extra:.5,text:'Inspect this image',...visualValues});
  assert.equal(vm.visionInput.elapsedMs,387);
  vm.selectSystem('7');
  vm.setQuery('Plain text');
  assert(await vm.chooseImage());
  assert.deepEqual(vm.namedQuery(),{text:'Plain text',...visualValues});
  vm.setQuery('{"duplicate":1,"duplicate":2}');
  await assert.rejects(vm.chooseImage(),/vision_input/);
  assert.equal(vm.text,'{"duplicate":1,"duplicate":2}');
  assert.deepEqual(await vm.exportVisionTokens(),{tokensPerImage:196,dimensions:192});
  assert.deepEqual(calls.at(-1),['exportVisionTokens',{}]);
  vm.selectSystem('graph');
  const graph=structuredClone(vm.project.graph);
  graph.edges=graph.edges.filter(e=>!(e.from===1&&e.to===3));
  graph.edges.push({from:2,to:3});
  vm.setGraph(graph);
  assert.equal(vm.visionExpert(),null);
});

test('cancelled or stale DeiT image results leave the current input intact',async()=>{
  let response=null;
  const vm=new StudioViewModel(cmd=>cmd==='imageInput'?response:visionProject(),undefined,'auto',graphTools);
  await vm.load('open',{});
  const before=vm.text;
  assert.equal(await vm.chooseImage(),null);
  assert.equal(vm.text,before);
  const job=deferred();
  response=job.promise;
  const choosing=vm.chooseImage();
  vm.setQuery('{"load":0.91}');
  job.resolve(imageData);
  assert.equal(await choosing,null);
  assert.equal(vm.text,'{"load":0.91}');
  assert.equal(vm.visionInput,null);
  response={...imageData,text:'{"deit_000":0.01}'};
  await assert.rejects(vm.chooseImage(),/vision_compute/);
  assert.equal(vm.text,'{"load":0.91}');
});

test('Playground exposes installation, token export and compact visual inputs and results in both languages',async()=>{
  const makeViews=locale=>createViews({
    t:(en,ru)=>locale==='ru'?ru:en,esc:String,icon:()=>'',
    button:(id,label,_icon,_cls,attrs='')=>`<button data-action="${id}" ${attrs}>${label}</button>`,
    mini:()=>'',opt:(v,label)=>`<option value="${v}">${label}</option>`,field:(label,body)=>`<label>${label}${body}</label>`,
    num:String,bytes:String,pct:value=>String(value),kindName:String
  });
  const vm=new StudioViewModel(cmd=>cmd==='imageInput'?imageData:visionProject(false),undefined,'auto',graphTools);
  await vm.load('open',{});
  const en=makeViews('en'),ru=makeViews('ru');
  const missing=en.playground(vm);
  assert.match(missing,/Download 22\.9 MB from Hugging Face/);
  assert.match(missing,/Apache-2\.0/);
  assert.match(missing,/data-action="imageInput" disabled/);
  assert.match(missing,/data-action="exportVisionTokens" disabled/);
  assert.match(missing,/<details id="visualFeatures"><summary>CLS input details · 192/);
  assert.match(missing,/data-named-input="deit_000" value=""/);
  assert.match(missing,/data-named-input="load" value="0.2"/);
  assert.match(ru.playground(vm),/Скачать 22,9 МБ с Hugging Face/);
  vm.state.visionReady=true;
  await vm.chooseImage();
  const ready=en.playground(vm);
  assert.match(ready,/photo\.png · 196 × 192 · 387 ms/);
  assert.doesNotMatch(ready,/data-action="imageInput" disabled/);
  assert.doesNotMatch(ready,/data-action="exportVisionTokens" disabled/);
  vm.output={target:'graph',result:{rounds:1,values:{...visualValues,heat:.75},trace:[],active:10,total:12,elapsed_ms:2},rss:20};
  const results=en.resultPanel(vm);
  assert.match(results,/<details><summary>CLS embedding · 192 dimensions/);
  assert.match(results,/heat.*?CLS embedding/s);
  for(const code of ['vision_unavailable','vision_weights','vision_download','vision_install','vision_export','vision_compute']){
    assert.notEqual(errorMessage(code,(en,ru)=>en),errorMessage('runtime',(en,ru)=>en));
    assert.notEqual(errorMessage(code,(en,ru)=>ru),errorMessage('runtime',(en,ru)=>ru));
  }
});
