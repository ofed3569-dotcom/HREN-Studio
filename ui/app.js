// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

import {StudioViewModel, preset, expertDraft, feedbackDraft, ARCHITECTURE_CAPACITIES, validateArchitecture, parseLayerWidths, expertArchitecture, capacityFor, capacityLayers, trainingPosition, isVisionSource, isVisionField, isImageSource, hasVisionFields} from './view-model.mjs';
import {createDesktopApi} from './desktop-api.mjs';
import {createViews} from './views.mjs';
import {errorMessage} from './messages.mjs';

const $=id=>document.getElementById(id);
const view=$('view'), dialog=$('dialog');
const esc=x=>String(x??'').replace(/[<>"'&]/g,k=>({'<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;','&':'&amp;'}[k]));
let lang=localStorage.lang==='ru'?'ru':'en', theme=localStorage.theme==='light'?'light':'dark';
const t=(en,ru)=>lang==='ru'?ru:en;
const icons={
 home:'M3 10 12 3l9 7v10H15v-7H9v7H3z',
 experts:'M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM17.5 14v7M14 17.5h7',
 builder:'M3 9h6v6H3zM15 3h6v6h-6zM15 15h6v6h-6zM9 12h1q2 0 2-3t3-3M10 12q2 0 2 3t3 3',
 playground:'M5 4h14q2 0 2 2v10q0 2-2 2H9l-5 3v-3q-1 0-1-2V6q0-2 2-2zM8 9l2 2-2 2m5 0h3',
 settings:'M3 6h4m4 0h10M3 12h11m4 0h3M3 18h5m4 0h9M7 4h4v4H7zM14 10h4v4h-4zM8 16h4v4H8z',
 plus:'M12 5v14M5 12h14',open:'M3 18V5h7l2 3h8v3M5 20h14l3-9H7l-4 9z',
 save:'M4 3h13l4 4v14H3V3zM7 3v6h9V3M7 20v-7h10v7',
 play:'M7 4l13 8-13 8z', next:'M4 12h15m-6-6 6 6-6 6', close:'M6 6l12 12M18 6 6 18',
 more:'M5 12a.75.75 0 1 1 0 .1M12 12a.75.75 0 1 1 0 .1M19 12a.75.75 0 1 1 0 .1',
 down:'M12 3v12m-5-5 5 5 5-5M4 15v5h16v-5', up:'M12 15V3m-5 5 5-5 5 5M4 15v5h16v-5',
 copy:'M8 8h12v13H8zM4 16H3V3h12v1', trash:'M4 6h16M9 6V3h6v3M6 6l1 15h10l1-15M10 10v7m4-7v7',
 edit:'M4 16 17 3l4 4L8 20l-5 1zM14 6l4 4', file:'M5 3h9l5 5v13H5zM14 3v5h5M9 12h6m-6 4h4',
 word:'M3 6h18M3 10h12M3 14h16M3 18h8',char:'M4 19 10 5l6 14m-10-4h8M18 6v6m-3-3h6',
 hybrid:'M3 8l9-5 9 5-9 5zM3 12l9 5 9-5M3 16l9 5 9-5',
 signal:'M3 17h18M3 17l5-8 4 5 5-10 4 7',
 'signal-classifier':'M3 20h18M5 16v-5h4v5M10 16V4h4v12M15 16V8h4v8',
 reply:'M3 5h18v13H9l-5 3v-3H3zM7 9h10M7 13h7',
 info:'M12 11v5M12 7v.5M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0',
 clock:'M12 7v5l3 2M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0'
};
const icon=k=>k?`<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${icons[k]}"/></svg>`:'';
const button=(id,label,k='',cls='',attrs='')=>`<button type="button" class="${cls}" data-action="${id}" ${attrs}>${icon(k)}${esc(label)}</button>`;
const mini=(id,k,title)=>button(id,'',k,'ghost icon',`title="${esc(title)}" aria-label="${esc(title)}"`);
const opt=(v,text,selected)=>`<option value="${esc(v)}" ${selected?'selected':''}>${esc(text)}</option>`;
const field=(name,body)=>`<label class="field">${esc(name)}${body}</label>`;
const num=x=>Number(x).toLocaleString(lang==='ru'?'ru-RU':'en-US');
const bytes=b=>b==null?'—':b>=1073741824?`${(b/1073741824).toFixed(1)} GiB`:b>=1048576?`${(b/1048576).toFixed(1)} MiB`:`${(b/1024).toFixed(1)} KiB`;
const pct=p=>(p*100).toFixed(2)+'%';
const kindName=k=>({word:t('Words','Слова'),char:t('Characters','Символы'),hybrid:t('Words + characters','Слова и символы'),
  signal:t('Signal regression','Регрессия сигналов'),'signal-classifier':t('Signal classifier','Классификация сигналов'),reply:t('Text generator','Генерация текста')})[k]||k;
const pageNames=()=>({home:t('Home','Главная'),experts:t('Experts','Эксперты'),builder:t('Builder','Конструктор'),playground:t('Playground','Тестирование'),settings:t('Settings','Настройки')});

const message=code=>errorMessage(code,t);
const {rpc,readNotices}=createDesktopApi(message);
const vm=new StudioViewModel(rpc,()=>message('busy'),localStorage.trainingDevice,window.HrenGraphModel);
const screens=createViews({t,icon,button,mini,opt,field,num,bytes,pct,esc,kindName});
let page='home',cleanup=null,logs=[],blocking=false,notifyTimer;

function notify(msg){
  clearTimeout(notifyTimer);$('toast').textContent=msg;$('toast').hidden=false;
  notifyTimer=setTimeout(()=>$('toast').hidden=true,3300);
}
function log(msg){logs.unshift([new Date().toLocaleTimeString(),msg]);logs.length=Math.min(100,logs.length)}
function report(err){
  const msg=err.message||String(err);log(msg);
  if(dialog.open && $('error')){$('error').textContent=msg;$('error').hidden=false}
  else notify(msg);
}
function modal(title,html,foot='',step=''){
  dialog.innerHTML=`<div class="row between"><div>${step?`<div class="step">${esc(step)}</div>`:''}<h2>${esc(title)}</h2></div>${blocking?'':mini('close','close',t('Close','Закрыть'))}</div><div class="body stack">${html}</div><p class="error" hidden id="error" role="alert"></p>${foot?`<div class="foot">${foot}</div>`:''}`;
  if(!dialog.open)dialog.showModal();
  dialog.scrollTop=0;
}
const cancel=()=>button('close',t('Cancel','Отмена'),'','ghost');
function ask(msg,yes=t('Continue','Продолжить'),danger=false,details=''){
  return new Promise(resolve=>{
    modal(msg,details,cancel()+button('approve',yes,'',danger?'danger':'primary'));
    dialog.addEventListener('close',()=>resolve(dialog.returnValue==='yes'),{once:true});
    dialog.returnValue='';
  });
}
dialog.addEventListener('cancel',e=>{if(blocking)e.preventDefault()});
function closeModal(){if(dialog.open)dialog.close('')}
const discard=async()=>!vm.dirty||await ask(t('Discard unsaved changes?','Закрыть проект без сохранения?'),t('Discard','Не сохранять'),true);
window.requestExit=async()=>{
  if(blocking){report(new Error(message('busy')));return}
  if(dialog.open){closeModal();return}
  if(await discard())window.ipc.postMessage('exit');
};
function warnRecent(s){
  if(s?.recent_ok===false)notify(t('Recent list could not be updated.','Не удалось обновить список недавних проектов.'));
}
function setTheme(){
  document.documentElement.lang=lang;
  document.documentElement.dataset.theme=theme;
  window.ipc.postMessage(theme);
}
function header(){
  const {project,dirty}=vm;
  $('head').innerHTML=`${project?`<span class="crumb truncate" title="${esc(project.name)}">${esc(project.name)}</span><span class="muted">/</span>`:''}<span>${pageNames()[page]}</span><span class="spacer"></span>${project?`${dirty?`<span class="dot" title="${t('Unsaved','Не сохранено')}"></span>`:''}${button('save',t('Save','Сохранить'),'save','ghost','title="Ctrl+S"')}${mini('saveAs','more',t('Save as…','Сохранить как…'))}`:''}`;
}
function go(next){
  if(blocking)return;
  if(cleanup){cleanup();cleanup=null}
  page=next;view.className='';view.innerHTML='';view.scrollTop=0;
  const nav=k=>`<button data-action="go-${k}" class="ghost ${page===k?'current':''}" title="${pageNames()[k]}" aria-label="${pageNames()[k]}" ${page===k?'aria-current="page"':''}>${icon(k)}<span>${pageNames()[k]}</span></button>`;
  $('rail').innerHTML=`<div class="brand row"><img src="/mark.svg" alt=""><span>HREN Studio</span></div><nav>${['home','experts','builder','playground'].map(nav).join('')}</nav><div class="spacer"></div>${nav('settings')}`;
  header();
  if(!vm.project && !['home','settings'].includes(page) && !(page==='playground'&&vm.worker.ready)){
    view.innerHTML=`<div class="center">${icon(next)}<h2>${t('Start with a project','Начните с проекта')}</h2><p>${t('Create a workspace for your experts or try the help desk demo.','Создайте проект для экспертов или запустите демо службы поддержки.')}</p><div class="row">${button('create',t('Create Project','Создать проект'),'plus','primary')}${button('demo',t('Try Demo','Запустить демо'),'play')}</div></div>`;return;
  }
  ({home,experts,builder,playground,settings})[page]();
}
function home(){view.innerHTML=screens.home(vm)}
function experts(){view.innerHTML=screens.experts(vm)}
function settings(){view.innerHTML=screens.settings(vm,lang,theme)}
function requestedDevice(){
  const mode=screens.trainingDeviceName(vm.trainingDevice);
  return vm.trainingDevice==='gpu' && vm.trainingGpuAvailable ? mode+' · '+vm.hw.trainingGpu : mode;
}
function updateTrainingPickers(){
  for(const picker of document.querySelectorAll('[data-training-picker]')){
    for(const choice of picker.querySelectorAll('button[data-action^="device-"]')){
      const device=choice.dataset.action.slice(7), selected=device===vm.trainingDevice;
      choice.classList.toggle('selected',selected);
      choice.setAttribute('aria-pressed',String(selected));
      choice.disabled=device==='gpu'&&!vm.trainingGpuAvailable;
    }
    picker.querySelector('[data-device-hint]').textContent=screens.trainingHint(vm);
  }
}
function selectTrainingDevice(device){
  if(!vm.setTrainingDevice(device))throw Error(message(device==='gpu'?'gpu_unavailable':'device'));
  localStorage.trainingDevice=vm.trainingDevice;
  updateTrainingPickers();
  if($('architectureEstimate'))scheduleEstimate();
}
function playground(){
  if(!vm.project)vm.selectSystem('chat');
  view.innerHTML=screens.playground(vm);
  if(['chat','reply'].includes(vm.target))$('chatlog').scrollTop=$('chatlog').scrollHeight;
}
async function loadProject(cmd,args={}){
  if(cmd!=='new' && !(await discard()))return;
  const initial=cmd==='demo'?(args.scenario==='network'?JSON.stringify({load:.72,ambient:.38,price:.25,reserve:.8}):
    args.scenario==='text-flow'?'urgent package':t('My package is late. Where is my order?','Где мой заказ? Доставка задерживается.')):'';
  const demo=cmd==='demo';
  let preparing=false,timer,s;
  if(demo){
    blocking=true;view.inert=true;
    timer=setTimeout(()=>{
      preparing=true;
      modal(t('Training demo','Обучение демо'),`<progress></progress><div class="training-backend"><span>${t('Selected mode','Выбранный режим')}</span><strong class="break">${esc(requestedDevice())}</strong></div><p>${t('Preparing demo experts…','Подготовка демоэкспертов…')}</p>`);
    },180);
  }
  try{
    s=await vm.load(cmd,{...args,ru:lang==='ru'},initial);
  }finally{
    if(demo){
      clearTimeout(timer);blocking=false;view.inert=false;
      if(preparing)closeModal();
    }
  }
  if(!s)return;
  warnRecent(s);closeModal();
  go(demo?'builder':'experts');
  log(t('Project opened','Проект открыт')+' · '+vm.project.name);
  const actual=screens.trainingSummary(s.training);
  if(demo&&actual){
    const summary=t('Demo trained','Демо обучено')+' · '+actual;
    log(summary);if(s.recent_ok!==false)notify(summary);
  }
}
async function save(copy=false){
  if(!vm.project||blocking)return;
  let saved;
  try {
    blocking=true;view.inert=true;
    saved=await vm.save(copy);
  }finally{blocking=false;view.inert=false}
  if(saved){
    header();
    if(page==='home')home();
    notify(saved.recent_ok?t('Project saved','Проект сохранён'):t('Saved. Recent list unavailable.','Проект сохранён. Список недавних проектов недоступен.'));
    log(t('Saved','Сохранено')+' · '+vm.project.name)
  }
}
function builder(){
  view.className='canvas';
  cleanup=window.mountBuilder(view,{tr:t,escape:esc,icon,project:vm.project,active:vm.active,kindName,architectureFor:expertArchitecture,architectureDescription:screens.architectureDescription,
    onMount:window.previewMode?(api=>window.canvasTest=api):null,
    change:graph=>{vm.setGraph(graph);header()},
    validate:graph=>vm.validateGraph(graph),
    saveVariant:async(name,graph)=>{const items=await vm.changeVariant(name,graph);header();return items},
    removeVariant:async name=>{const items=await vm.changeVariant(name);header();return items},
    trainMixture:async()=>{
      if(await ask(t('Train the gate and update all connected experts for 8 epochs?',
        'Обучить шлюз и обновить веса всех подключённых экспертов за 8 эпох?'),t('Train together','Обучить вместе'),false,
        `<div class="training-backend"><span>${t('Selected mode','Выбранный режим')}</span><strong class="break">${esc(requestedDevice())}</strong></div>
        <p>${t('Saved variants use the same weights. Save a project copy first to keep the current weights.','Варианты используют общие веса. Для сохранения прежних весов сначала сохраните копию проекта.')}</p>`))await training('trainMixture',{});
    },
    trainGoal:()=>goalEditor(),
    run:()=>{vm.selectSystem('graph');go('playground')},
    add:()=>{go('experts');wizard()},notify,confirm:ask});
}
let edit,step,estimateTimer,estimateJob=null,estimateInputValid=true;
function resetEstimate(){
  clearTimeout(estimateTimer);estimateJob=null;vm.invalidateEstimate();
}
function capacityOptions(){
  const names={compact:t('Compact','Компактный'),medium:t('Medium','Средний'),deep:t('Deep','Глубокий'),large:t('Large','Большой'),high:t('High capacity','Высокая ёмкость')};
  return Object.keys(ARCHITECTURE_CAPACITIES).map(name=>opt(name,names[name]+' · '+capacityLayers(name,edit.architecture.family).join(' → '),edit.capacity===name)).join('')+
    opt('custom',t('Custom layers','Свои слои'),edit.capacity==='custom');
}
function architectureControls(){
  const a=edit.architecture;
  if(edit.id!=null)return `<div class="architecture-panel"><strong>${t('Fixed architecture','Фиксированная архитектура')}</strong><p class="break">${esc(screens.architectureDescription(edit))}</p><small>${t('Training keeps these weights and layers. Create another expert to change architecture.','Обучение сохраняет архитектуру и продолжает обучение весов. Для другой архитектуры создайте нового эксперта.')}</small></div>`;
  return `<div class="architecture-panel"><strong>${t('Architecture and capacity','Архитектура и размер')}</strong>
    ${field(t('Capacity','Размер модели'),`<select id="architectureCapacity">${capacityOptions()}</select>`)}
    <div id="customArchitectureLayers" ${edit.capacity==='custom'?'':'hidden'}>${field(t('Hidden layer widths, separated by commas','Ширины скрытых слоёв через запятую'),`<input id="architectureLayers" value="${esc(edit.layerText)}" placeholder="512, 256" spellcheck="false">`)}<small>${t('1–32 layers, each 1–32,768 neurons.','1–32 слоя, от 1 до 32 768 нейронов в каждом.')}</small></div>
    <div class="two architecture-selects">
      ${field(t('Network','Сеть'),`<select id="architectureFamily">${['dense','residual'].map(f=>opt(f,screens.architectureFamily(f),a.family===f)).join('')}</select>`)}
      ${field(t('Activation','Активация'),`<select id="architectureActivation">${['tanh','relu','leaky_relu'].map(v=>opt(v,screens.activationName(v),a.activation===v)).join('')}</select>`)}
    </div><small id="architectureFamilyHint" ${a.family==='residual'?'':'hidden'}>${t('Residual MLP needs at least two equal-width hidden layers.','Остаточная MLP требует не менее двух скрытых слоёв одинаковой ширины.')}</small></div>`;
}
function refreshArchitectureControls(){
  if(!$('architectureCapacity'))return;
  $('architectureCapacity').innerHTML=capacityOptions();
  $('architectureCapacity').value=edit.capacity;$('architectureLayers').value=edit.layerText;
  $('customArchitectureLayers').hidden=edit.capacity!=='custom';
  $('architectureFamily').value=edit.architecture.family;$('architectureActivation').value=edit.architecture.activation;
  $('architectureFamilyHint').hidden=edit.architecture.family!=='residual';
}
function readArchitecture(showError=false){
  if(edit.id!=null)return validateArchitecture(edit.architecture);
  edit.capacity=$('architectureCapacity').value;
  edit.layerText=$('architectureLayers').value;
  const layers=edit.capacity==='custom'?parseLayerWidths(edit.layerText):capacityLayers(edit.capacity,$('architectureFamily').value);
  const architecture={family:$('architectureFamily').value,activation:$('architectureActivation').value,layers};
  edit.architecture.family=architecture.family;edit.architecture.activation=architecture.activation;
  if(!validateArchitecture(architecture)){
    $('architectureLayers').setCustomValidity(architecture.family==='residual'&&layers?
      t('Use at least two equal-width hidden layers for a residual MLP.','Для остаточной MLP задайте не менее двух скрытых слоёв одинаковой ширины.'):
      t('Enter 1–32 whole numbers from 1 to 32768, separated by commas.','Введите 1–32 целых числа от 1 до 32768 через запятую.'));
    if(showError)$('architectureLayers').reportValidity();
    return false;
  }
  $('architectureLayers').setCustomValidity('');
  edit.architecture=architecture;
  return true;
}
function estimateKey(){
  return JSON.stringify([edit.id,edit.kind,edit.source,edit.csv,edit.architecture,edit.config,edit.profile,edit.validationPercent,edit.seed,vm.trainingDevice]);
}
function updateEstimatePanel(){
  const panel=$('architectureEstimate');
  if(!panel)return;
  panel.innerHTML=screens.resourceEstimate(vm,estimateInputValid,edit.architecture);
  const start=dialog.querySelector('[data-action=start]');
  if(start)start.disabled=!estimateInputValid||vm.estimateStatus==='pending'||vm.estimateStatus==='idle'||vm.estimateStatus==='error'||(vm.estimateStatus==='ready'&&!vm.estimate?.fits);
}
function requestEstimate(){
  clearTimeout(estimateTimer);
  if(!dialog.open||step!==3||!$('architectureEstimate'))return Promise.resolve(null);
  estimateInputValid=readArchitecture()&&readConfig(false);
  if(!estimateInputValid){resetEstimate();updateEstimatePanel();return Promise.resolve(null)}
  const key=estimateKey();
  if(estimateJob?.key===key&&vm.estimateStatus!=='idle')return estimateJob.promise;
  const job={key,promise:null};
  estimateJob=job;
  job.promise=vm.estimateExpert(edit).then(result=>{
    if(estimateJob===job&&dialog.open&&step===3&&$('architectureEstimate'))updateEstimatePanel();
    return result;
  });
  updateEstimatePanel();
  return job.promise;
}
function scheduleEstimate(){
  if(!dialog.open||step!==3||!$('architectureEstimate'))return;
  resetEstimate();
  estimateInputValid=readArchitecture()&&readConfig(false);
  updateEstimatePanel();
  if(estimateInputValid)estimateTimer=setTimeout(()=>void requestEstimate(),120);
}
async function startTraining(){
  if(!readArchitecture(true)||!readConfig(true))return;
  const draft=edit,key=estimateKey();
  const estimate=await requestEstimate();
  if(edit!==draft||!dialog.open||step!==3||!$('architectureEstimate')||estimateKey()!==key||!estimate?.fits)return;
  await training(edit.id?'train':'add',edit);
}
dialog.addEventListener('close',()=>{if(!dialog.open)resetEstimate()});
function wizard(expert){
  edit=expertDraft(expert);
  wizardView(expert?2:1);
}
function dataPreview(data){
  if(!data)return '';
  const rows=Array.isArray(data.preview)?data.preview.slice(0,5):[];
  const classes=Array.isArray(data.classes)?data.classes:[];
  const vision=isVisionSource(edit.source);
  return `<div class="group stack"><strong class="break">${esc(data.name)} · ${num(data.rows)} ${t('examples','примеров')}</strong>
    ${Number.isFinite(data.files)?`<small>${num(data.files)} ${['self-video','self-frames','deit-video','deit-frames'].includes(edit.source)?t('frames used','кадров использовано'):t('images used','изображений использовано')}</small>`:''}
    ${isImageSource(edit.source)?`<small>${t('Selected data seed','Начальное число выбранной выборки')} · ${num(edit.seed)}</small>`:''}
    ${vision&&Number.isFinite(data.tokensPerImage)&&Number.isFinite(data.dimensions)?`<small>${num(data.tokensPerImage)} ${t('patch tokens per image','токенов фрагментов на изображение')} · ${num(data.dimensions)} ${t('CLS components','компоненты CLS')}</small>`:''}
    ${classes.length?`<small class="break">${classes.slice(0,12).map(c=>esc(c.label)+' · '+num(c.count)).join('  ·  ')}${classes.length>12?' …':''}</small>`:''}
    ${rows.length?`<details ${vision?'':'open'}><summary>${t('Data preview','Предпросмотр данных')}</summary><div class="data-preview">${rows.map(r=>`<div><small>${esc(String(r.text??'').slice(0,600))}</small><strong>${esc(String(r.label??'').slice(0,600))}</strong></div>`).join('')}</div></details>`:''}</div>`;
}
function wizardView(n,openVision=false){
  resetEstimate();step=n;
  let html='',title='';
  if(step===1){
    title=t('Create an expert','Создание эксперта');
    const choices=[['hybrid',t('Text classification · combined features.','Классификация текста по словам и символам.')],
      ['word',t('Text classification · word features.','Классификация текста по словам.')],
      ['char',t('Text classification · short patterns.','Классификация по сочетаниям символов.')],
      ['signal',t('Numerical inputs → numerical outputs.','Числовые входы → числовые выходы.')],
      ['signal-classifier',t('Numerical inputs → class probabilities.','Числовые входы → вероятности классов.')],
      ['reply',t('Text input → learned response.','Текстовый вход → обученный ответ.')]];
    html=field(t('Expert name','Имя эксперта'),`<input id="expertName" maxlength="64" value="${esc(edit.name)}" placeholder="${t('e.g. Order support','Например, Поддержка')}">`)+
      `<div class="wizard-types wizard-kinds">${choices.map(([k,d])=>`<button data-action="kind-${k}" class="${k===edit.kind?'selected':''}">${icon(k)}<span>${kindName(k)}<small>${d}</small></span></button>`).join('')}</div>`;
  }else if(step===2){
    title=t('Choose training data','Данные для обучения');
    const current=vm.project.experts.find(e=>e.id===edit.id);
    const dataHints=edit.kind==='signal' ?
      [t('Numerical signal example','Пример числовых сигналов'),t('Named inputs and targets in the range −1 to 1.','Именованные входы и целевые значения от −1 до 1.'),'in:<field>,…,out:<field>,…'] :
      edit.kind==='signal-classifier' ? [t('Signal classification example','Пример классификации сигналов'),t('Normalized numerical inputs and class labels.','Нормированные числовые входы и метки классов.'),'in:<field>,…,label'] :
      edit.kind==='reply' ? [t('Text response example','Пример текстовых ответов'),t('Paired input texts and target responses.','Пары текстов и целевых ответов.'),'text,response'] :
      [t('Help desk example','Сообщения в поддержку'),t('60 messages about billing, delivery and returns.','60 обращений об оплате, доставке и возврате.'),'text,label'];
    const self=edit.source.startsWith('self-')||edit.source==='image-classes';
    const visualKind=['signal','signal-classifier'].includes(edit.kind);
    const fileButton=(source,action,label,hint)=>`<button data-action="${action}" class="${edit.source===source?'selected':''}" ${isVisionSource(source)&&!vm.state.visionReady?'disabled':''}>${icon('open')}<span class="break">${label}<small>${hint}</small></span></button>`;
    html=`<div class="wizard-types">${current?.samples?`<button data-action="source-current" class="${edit.source==='current'?'selected':''}">${icon('file')}<span>${t('Current data','Текущие данные')}<small>${current.samples} ${t('examples','примеров')}${current.learning?.validationSamples?' · '+num(current.learning.validationSamples)+' '+t('validation','валидация'):''}</small></span></button>`:''}
      <button data-action="source-example" class="${edit.source==='example'?'selected':''}">${icon('play')}<span>${esc(dataHints[0])}<small>${esc(dataHints[1])}</small></span></button>
      ${fileButton('csv','csv',t('Choose CSV file','Выбрать CSV'),'UTF-8 · '+esc(dataHints[2]))}</div>
      ${visualKind?field(t('Seed for the next image or video load','Начальное число для следующей выборки изображений или видео'),`<input id="visualSeed" type="number" min="0" max="4294967295" step="1" value="${edit.seed}" required>`):''}
      ${visualKind?`<details class="group stack" ${openVision||isVisionSource(edit.source)?'open':''}><summary>${t('DeiT Tiny visual encoder','Визуальный энкодер DeiT Tiny')}</summary>${screens.visionControls(vm)}
        <small>${t('196 patch tokens per image · 192-dimensional L2-normalized CLS input. The encoder runs on CPU. The expert trains on CPU or GPU.','196 токенов фрагментов на изображение · 192 компоненты входного вектора CLS с L2-нормировкой. Энкодер работает на CPU, эксперт обучается на CPU или GPU.')}</small>
        <div class="wizard-types">${edit.kind==='signal-classifier'?
          fileButton('deit-classes','loadDeit-classes',t('Class folders','Папки классов'),t('One subfolder per class. Folder names are class labels.','По подпапке на класс. Имена папок служат метками классов.')):
          fileButton('deit-images','loadDeit-images',t('Image folder','Папка изображений'),t('Predict the original CLS embedding from a partly masked image.','Прогноз вектора CLS исходного изображения по частично закрытому изображению.'))+
          fileButton('deit-frames','loadDeit-frames',t('Folder of video frames','Папка кадров видео'),t('Frames in filename order. Predict the next frame’s CLS embedding.','Кадры в порядке имён файлов. Прогноз вектора CLS следующего кадра.'))+
          fileButton('deit-video','loadDeit-video',t('Local video file','Локальный видеофайл'),t('MP4, MOV, AVI · predict the next sampled frame’s CLS embedding.','MP4, MOV, AVI · прогноз вектора CLS следующего кадра выборки.'))}</div>
        </details>`:''}
      ${['signal','reply','signal-classifier'].includes(edit.kind)?`<details class="group stack" ${self?'open':''}><summary>${edit.kind==='signal-classifier'?t('RGB image data','Данные изображений RGB'):t('Self-learning sources','Источники самообучения')}</summary><div class="wizard-types">
        ${edit.kind==='signal'?fileButton('self-signal','csv-signal',t('CSV signal sequence','Последовательность сигналов CSV'),t('Named columns, values −1 to 1; predict the next row.','Именованные столбцы, значения от −1 до 1; прогноз следующей строки.'))+
        fileButton('self-images','loadImages-images',t('Image folder','Папка изображений'),t('PNG, JPEG, BMP · predict center RGB from its eight neighbors.','PNG, JPEG, BMP · прогноз RGB центрального пикселя по восьми соседям.'))+
        fileButton('self-frames','loadImages-frames',t('Folder of video frames','Папка кадров видео'),t('Sort frames by filename (e.g. 0001.png). Previous 3×3 RGB patch → next center pixel.','Имена кадров по порядку (например, 0001.png). Предыдущая область RGB 3×3 → центральный пиксель следующего кадра.'))+
        fileButton('self-video','loadVideo',t('Local video file','Локальный видеофайл'),t('MP4, MOV, AVI · decoded frames at about 1 fps from up to 120 seconds, subject to resource limits.','MP4, MOV, AVI · декодирование примерно одного кадра в секунду из фрагмента до 120 секунд с учётом ресурсов.')):
        edit.kind==='signal-classifier'?fileButton('image-classes','loadImages-classes',t('Class folders','Папки классов'),t('One subfolder per class · classify 4×4 spatial RGB averages.','По подпапке на класс · классификация по средним RGB в сетке 4×4.')):
        fileButton('self-text','csv-text',t('Text corpus · TXT','Текстовый корпус · TXT'),t('Learns to continue text from its preceding words.','Обучение продолжению текста по предыдущим словам.'))+
        `<div class="two">${fileButton('self-vtt','csv-vtt','VTT',t('Captions','Субтитры'))}${fileButton('self-srt','csv-srt','SRT',t('Captions','Субтитры'))}</div>
        <div class="stack">${field(t('Web page or captions URL','Адрес веб-страницы или субтитров'),'<input type="url" id="sourceUrl" placeholder="https://…" maxlength="2048" required>')}${button('loadUrl',t('Load text','Загрузить текст'),'','ghost')}<small>${t('Open web text or subtitle files.','Открытый текст веб-страницы или файл субтитров.')}</small></div>`}
        </div></details>`:''}
      ${edit.source==='csv'||self||isVisionSource(edit.source)?dataPreview(edit.csv):''}
      ${isImageSource(edit.source)?`<small>${t('Use several distinct images or frame pairs for a separate validation set.','Для отдельной проверочной выборки используйте несколько разных изображений или пар кадров.')}</small>`:''}
      <p class="small">${t('The project will include a copy of the training data.','Копия обучающих данных войдёт в файл проекта.')}</p>`;
  }else{
    title=t('Training profile','Режим обучения');
    const c=edit.config;
    const input=(key,label,min,max,inc=1)=>field(label,`<input type="number" id="cfg-${key}" min="${min}" max="${max}" step="${inc}" value="${c[key]}" required>`);
    html=architectureControls()+`<div class="segments">${Object.entries({fast:t('Fast','Быстро'),balanced:t('Balanced','Баланс'),quality:t('Extended','Расширенный'),custom:t('Custom','Вручную')}).map(([k,v])=>button('profile-'+k,v,'',edit.profile===k?'selected':'')).join('')}</div>
      ${edit.profile==='custom'?`<div class="two">${input('epochs',t('Epochs','Эпохи'),1,1000)}${input('rate',t('Learning rate','Скорость обучения'),0.0000001,1,'any')}
      ${input('batch',t('Batch size','Размер пакета'),1,1024)}${field(t('Optimizer','Оптимизатор'),`<select id="cfg-optimizer">${opt('adam','Adam',c.optimizer==='adam')}${opt('sgd','SGD',c.optimizer==='sgd')}</select>`)}</div>
      <details><summary>${t('Advanced','Дополнительно')}</summary><div class="two">${input('accumulation',t('Batches per update','Пакетов на шаг'),1,1024)}${input('checkpoint',t('Save every N epochs','Сохранять через N эпох'),0,1000)}</div>
      <small>${t('0 disables periodic saves. Saves replace the checkpoint for this editing session.','0 отключает периодическую запись. Обновляется точка текущего сеанса проекта.')}</small></details>`:
       `<small>${t('The profile adapts the number of epochs and learning rate to this dataset.','Режим рассчитывает число эпох и скорость обучения по выборке.')}</small>`}
      ${edit.source==='current'?`<small>${t('The existing validation set is retained.','Сохраняется прежняя проверочная выборка.')}</small>`:
      field(t('Validation, % (0–40)','Валидация, % (0–40)'),`<input type="number" id="validationPercent" min="0" max="40" step="1" value="${edit.validationPercent}" required>`)}
      <details><summary>${t('Reproducibility','Воспроизводимость')}</summary>${field(t('Random seed','Начальное число генератора'),`<input id="trainingSeed" type="number" min="0" max="4294967295" step="1" value="${edit.seed}" ${isImageSource(edit.source)?'readonly':''} required>`)}</details>
      <div class="training-device-field"><strong>${t('Training device','Устройство обучения')}</strong>${screens.trainingPicker(vm)}</div>
      <div class="resource-panel" id="architectureEstimate" aria-live="polite"></div>`;
  }
  const back=step>(edit.id?2:1)?button('back',t('Back','Назад'),'','ghost'):cancel();
  const next=step===3?button('start',t('Start training','Начать обучение'),'play','primary'):button('next',t('Continue','Далее'),'next','primary');
  modal(title,html,back+next,t('Step','Шаг')+' '+(edit.id?step-1:step)+' / '+(edit.id?3:4));
  $('expertName')?.focus();
  if(step===3)scheduleEstimate();
}
function readConfig(showError=true){
  for(const [id,key] of [['validationPercent','validationPercent'],['trainingSeed','seed']]){
    const el=$(id);
    if(!el)continue;
    if(!el.checkValidity()){
      if(showError){if(el.closest('details'))el.closest('details').open=true;el.reportValidity()}
      return false;
    }
    edit[key]=Number(el.value);
  }
  if(edit.profile!=='custom')return true;
  const next={};
  for(const key of Object.keys(edit.config)){
    const el=$('cfg-'+key);
    if(!el.checkValidity()){
      if(showError){if(el.closest('details'))el.closest('details').open=true;el.reportValidity()}
      return false;
    }
    next[key]=key==='optimizer'?el.value:Number(el.value);
  }
  edit.config=next;
  return true;
}
async function mutate(cmd,params){
  const next=await vm.editExpert(cmd,params);
  if(!next)return;
  warnRecent(next);
  closeModal();go('experts');return next;
}
async function training(cmd,args){
  if(blocking)return;
  const joint=cmd==='trainMixture', feedback=args.source==='feedback';
  const title=joint?t('Neural mixture','Нейросетевая смесь'):args.name||vm.project.experts.find(e=>e.id===args.id)?.name;
  blocking=true;
  modal(t('Training','Обучение')+' · '+title,`<progress id="progress"></progress><div class="training-backend" aria-live="polite"><span id="backendLabel">${t('Selected mode','Выбранный режим')}</span><strong class="break" id="backendName">${esc(requestedDevice())}</strong><small id="backendFallback" class="break"></small></div><p id="stat">${t('Preparing data…','Подготовка данных…')}</p><div id="qualityMetrics"></div><div class="metrics" id="meters"></div>${joint?'':`<small>${t('Stopping keeps only completed epochs.','При остановке сохраняются только завершённые эпохи.')}</small>`}`,button('stop',joint?t('Cancel and discard updates','Отменить изменения'):t('Stop and save checkpoint','Остановить и сохранить')),t('Final step','Последний шаг'));
  let running=true;
  const clock=x=>x==null?'—':x.toFixed(2)+t(' s',' с');
  async function poll(){
    if(!running)return;
    try{
      const p=await vm.trainingProgress();
      if(p&&running){
        const position=trainingPosition(p);
        $('progress').max=p.total;$('progress').value=position.position;
        $('stat').textContent=`${p.done} / ${p.total} ${t('epochs','эпох')} · ${t('Loss','Потери')} ${p.loss?.toFixed(6)??'—'}${position.hasRows&&p.done<p.total?` · ${num(position.rows)} / ${num(p.epochTotal)} ${t('rows','строк')}`:''}`;
        const actual=screens.trainingInfo(p);
        if(actual){
          const label=t('Actual device','Фактическое устройство');
          if($('backendLabel').textContent!==label)$('backendLabel').textContent=label;
          if($('backendName').textContent!==actual.backend)$('backendName').textContent=actual.backend;
          if($('backendFallback').textContent!==actual.fallback)$('backendFallback').textContent=actual.fallback;
        }
        $('qualityMetrics').innerHTML=`${p.trainMetrics?`<small>${t('Training','Обучение')}</small><div class="metrics">${screens.learningMetrics(p.trainMetrics)}</div>`:''}
          ${p.validationMetrics?`<small>${t('Validation','Валидация')}</small><div class="metrics">${screens.learningMetrics(p.validationMetrics)}</div>`:''}
          ${Number.isFinite(p.effectiveRate)?`<small>${t('Learning rate','Скорость обучения')} · ${Number(p.effectiveRate.toPrecision(6))}</small>`:''}`;
        $('meters').innerHTML=`<span>${t('Elapsed','Прошло')} <b>${clock(p.elapsed)}</b></span><span>${t('Estimated remaining','Осталось, оценка')} <b>${clock(position.eta)}</b></span><span>RAM <b>${bytes(p.rss)}</b></span>${(actual?.memory||[]).map(({label,value})=>`<span>${esc(label)} <b>${esc(value)}</b></span>`).join('')}`;
      }
    }finally{if(running)setTimeout(()=>poll().catch(report),130)}
  }
  setTimeout(()=>poll().catch(report),80);
  try{
    const s=await vm.editExpert(cmd,args);
    if(!s){closeModal();return}
    warnRecent(s);
    const actual=screens.trainingSummary(s.training), deviceNote=actual?' · '+actual:'';
    if(joint){
      closeModal();
      const msg=t('Mixture trained','Смесь обучена')+' · '+t('Loss','Потери')+' '+vm.project.mixture.loss.toFixed(5)+deviceNote;
      notify(msg);log(msg);return;
    }
    const e=cmd==='add'?vm.project.experts.at(-1):vm.project.experts.find(e=>e.id===args.id);
    const msg=s.stopped?t('Paused at last completed epoch','Сохранена последняя завершённая эпоха'):t('Training complete','Обучение завершено');
    const validation=e.learning?.history?.at(-1)?.validation;
    const validationNote=Number.isFinite(validation?.loss)?' · '+t('Validation loss','Потери валидации')+' '+validation.loss.toFixed(5):'';
    log(msg+' · '+e.name+' · '+t('Loss','Потери')+' '+(e.loss?.toFixed(6)??'—')+validationNote+deviceNote);
    notify(msg+' · '+e.name+validationNote+deviceNote);closeModal();
  }catch(e){
    if(!joint&&args===edit&&cmd!=='resume'){blocking=false;wizardView(3)}else closeModal();
    report(e)
  }finally{blocking=false;running=false;if(feedback){vm.selectSystem(String(args.id));go('playground')}else go(joint?'builder':'experts')}
}
function expertMenu(e){
  const channels=(label,names,fallback='—')=>{
    const list=names?.map(esc).join(' · ')||fallback;
    if((names?.length||0)<=12)return `<small>${label} · ${list}</small>`;
    const summary=hasVisionFields(names)?t('CLS · 192 components','CLS · 192 компоненты'):num(names.length);
    return `<details><summary>${label} · ${summary}</summary><small>${list}</small></details>`;
  };
  modal(e.name,`<p class="break">${esc(kindName(e.kind))} · ${num(e.params)} ${t('parameters','параметров')}<br>${t('Architecture','Архитектура')} · ${esc(screens.architectureDescription(e))}<br>${t('Training examples','Примеры обучения')} · ${num(e.samples)}<br>${t('Loss','Потери')} · ${e.loss?.toFixed(6)??'—'}</p>
    <div class="expert-channels">${channels(t('Inputs','Входы'),e.inputs,t('Text','Текст'))}${e.kind==='reply'?`<small>${t('Outputs','Выходы')} · ${t('Generated text','Сгенерированный текст')} · ${num(e.labels?.length||0)} ${t('tokens','токенов')}</small>`:channels(t('Outputs','Выходы'),e.labels)}</div>
    ${screens.learningHistory(e)}
    <div class="menuList">${button('rename-'+e.id,t('Rename','Переименовать'),'edit','ghost')}${button('duplicate-'+e.id,t('Duplicate','Дублировать'),'copy','ghost')}
    ${button('export-'+e.id,t('Export model','Экспорт модели'),'up','ghost')}${button('remove-'+e.id,t('Remove','Удалить'),'trash','ghost danger')}</div>`);
}
function feedbackEditor(e){
  if(vm.output?.target!==String(e.id)||vm.output.text!==vm.text||!e.epochs)return;
  const result=vm.output.result, labels=e.labels||[];
  let control;
  if(e.kind==='signal'){
    const values=Object.fromEntries(labels.map(name=>[name,result.values?.[name]??0]));
    control=field(t('Expected output (JSON, −1 to 1)','Целевой выход (JSON, от −1 до 1)'),`<textarea id="feedbackTarget" rows="3" maxlength="16384">${esc(JSON.stringify(values))}</textarea>`);
  }else if(e.kind==='reply'){
    control=field(t('Correct response','Правильный ответ'),`<textarea id="feedbackTarget" rows="4" maxlength="16384">${esc(result.text||'')}</textarea>`);
  }else{
    const best=result.probabilities?.indexOf(Math.max(...result.probabilities))??-1;
    control=field(t('Correct class','Правильный класс'),`<select id="feedbackTarget">${labels.map(label=>opt(label,label,label===result.labels?.[best])).join('')}</select>`);
  }
  modal(t('Teach expert','Обучить эксперта')+' · '+e.name,`
    <div class="group stack"><small>${t('Input from this test','Вход из текущего теста')}</small><div class="break feedback-text">${esc(vm.output.text)}</div></div>
    ${control}
    <p class="small">${t('Confirm the target. This example is added to the existing training dataset; the architecture, vocabulary and output fields stay fixed. Five training epochs will update the expert.','Подтвердите целевой результат. Пример добавится к имеющимся обучающим данным; архитектура, словарь и выходные поля сохранятся. Эксперт обучится ещё пять эпох.')}</p>`,
    cancel()+button('feedbackTrain-'+e.id,t('Confirm and train','Подтвердить и обучить'),'','primary'));
  $('feedbackTarget').focus();
}
function goalEditor(){
  modal(t('Train toward a graph goal','Обучение по цели графа'),`
    <p>${t('Choose a CSV of target outputs for the current graph. CPU search tests small changes to expert weights and retains improvements on these examples.','Выберите CSV с целевыми выходами текущего графа. Поиск на CPU проверяет небольшие изменения весов экспертов и сохраняет улучшения на этих примерах.')}</p>
    <small>${esc(t('CSV: text,label · text,response · in:<field>,out:<field>. Up to 256 examples. Use a separate test set to check quality.','CSV: text,label · text,response · in:<field>,out:<field>. До 256 примеров. Проверяйте качество на отдельной выборке.'))}</small>
    <div class="two">${field(t('Iterations','Итерации'),'<input id="goalIterations" type="number" min="1" max="128" step="1" value="24" required>')}
    ${field(t('Weight step','Шаг изменения веса'),'<input id="goalStep" type="number" min="0.00001" max="0.5" step="any" value="0.01" required>')}</div>
    ${field(t('Random seed','Начальное число генератора'),'<input id="goalSeed" type="number" min="0" max="4294967295" step="1" value="42" required>')}
    <small>${t('Graph variants share these weights. Save a project copy to retain the current weights.','Варианты графа используют общие веса. Для сохранения текущих весов запишите копию проекта.')}</small>`,
    cancel()+button('goalStart',t('Choose CSV and train','Выбрать CSV и обучить'),'play','primary'));
}
async function trainGoal(){
  const fields=['goalIterations','goalStep','goalSeed'].map($);
  const invalid=fields.find(input=>!input.checkValidity());
  if(invalid){invalid.reportValidity();return}
  const [iterations,step,seed]=fields.map(input=>Number(input.value));
  const destination=page;
  blocking=true;
  modal(t('Graph goal training','Обучение по цели графа'),`<progress id="goalProgress"></progress><p id="goalStatus">${t('Choose the target CSV…','Выберите целевой CSV…')}</p>
    <div class="training-backend"><span>${t('Device','Устройство')}</span><strong>CPU</strong></div><div class="metrics" id="goalMetrics"></div>`,
    button('stop',t('Stop and retain accepted updates','Остановить и сохранить принятые изменения')));
  let running=true;
  async function poll(){
    if(!running)return;
    try{
      const progress=await vm.trainingProgress();
      if(progress&&running){
        $('goalProgress').max=progress.total;
        $('goalProgress').value=progress.done;
        $('goalStatus').textContent=`${progress.done} / ${progress.total} ${t('iterations','итераций')}`;
        $('goalMetrics').innerHTML=`<span>${t('Initial loss','Начальные потери')} <b>${progress.initial_loss?.toFixed(6)??'—'}</b></span>
          <span>${t('Current loss','Текущие потери')} <b>${progress.loss?.toFixed(6)??'—'}</b></span><span>${t('Accepted updates','Принятые изменения')} <b>${num(progress.accepted)}</b></span>`;
      }
    }finally{if(running)setTimeout(()=>poll().catch(report),130)}
  }
  setTimeout(()=>poll().catch(report),80);
  try{
    const state=await vm.editExpert('trainGoal',{config:{iterations,step,seed}});
    if(state){
      const result=state.training;
      const msg=t('Goal training','Обучение по цели')+` · ${t('Loss','Потери')} ${result.initial_loss.toFixed(5)} → ${result.loss.toFixed(5)} · ${num(result.accepted)} ${t('accepted updates','принятых изменений')}`;
      notify(msg);log(msg);
    }
    closeModal();
  }catch(error){closeModal();report(error)}
  finally{running=false;blocking=false;go(destination)}
}
function syncNamedForm(updateValues=true){
  const inputs=[...view.querySelectorAll('[data-named-input]')];
  if(!inputs.length)return;
  const values=vm.namedQuery();
  if(updateValues){
    for(const input of inputs){
      const value=values?.[input.dataset.namedInput];
      input.value=Number.isFinite(value)?String(value):'';
      input.disabled=!values;
    }
    const text=view.querySelector('[data-named-text]');
    text.value=typeof values?.text==='string'?values.text:'';
    text.disabled=!values;
  }
  view.querySelector('[data-named-warning]').hidden=Boolean(values);
  const fields=new Set(inputs.map(input=>input.dataset.namedInput));
  view.querySelector('[data-named-extra]').hidden=!Object.keys(values||{}).some(name=>name!=='text'&&!fields.has(name));
  const visualStatus=view.querySelector('[data-vision-status]');
  if(visualStatus)visualStatus.textContent=screens.visionStatus(vm);
}
function updateQuery(text){
  const hadResult=Boolean(vm.output||vm.evaluation);
  vm.setQuery(text);
  if(hadResult&&!vm.output)$('results').innerHTML=screens.resultPanel(vm);
}
async function run(){
  const {target}=vm;
  if(blocking)return;
  const namedInputs=[...view.querySelectorAll('[data-named-input]')];
  $('playError').textContent='';
  if(namedInputs.length){
    if($('query').value!==vm.text){updateQuery($('query').value);syncNamedForm()}
    if(!vm.namedQuery()){
      if($('visualFeatures')?.contains($('query'))) $('visualFeatures').open=true;
      $('queryAdvanced').open=true;$('query').focus();
      $('playError').textContent=t('Correct the advanced JSON before testing.','Исправьте JSON перед запуском.');
      return;
    }
    const invalid=namedInputs.find(input=>!input.checkValidity());
    if(invalid){
      if(vm.visionExpert()&&isVisionField(invalid.dataset.namedInput)&&$('visualFeatures')&&!$('visualFeatures').open){
        $('playError').textContent=t('Load an image or fill in the CLS input fields.','Загрузите изображение или заполните входные поля CLS.');
        const trigger=view.querySelector('[data-action=imageInput]:not(:disabled)');
        (trigger||$('visualFeatures').querySelector('summary')).focus();return;
      }
      if($('visualFeatures')?.contains(invalid)) $('visualFeatures').open=true;
      $('playError').textContent=t('Enter a number from −1 to 1 for each input.','Введите число от −1 до 1 для каждого входа.');
      invalid.focus();invalid.reportValidity();return;
    }
  }
  const q=$('query').value.trim();
  if(!q){$('query').focus();return}
  const b=view.querySelector('[data-action=run]');
  const controls=[...view.querySelectorAll('input,textarea,select,button')];
  controls.forEach(el=>el.disabled=true);
  b.textContent=t('Running…','Выполняется…');
  blocking=true;
  try{
    if(target==='reply'){
      await vm.reply(q,lang==='ru');
      playground();
    }else if(target==='chat'){
      const options=$('choices').value.split('\n').map(s=>s.trim()).filter(Boolean);
      if(options.length===1||options.length>5||options.some(s=>[...s].length>1000))throw Error(t('Enter two to five options.','Введите от двух до пяти вариантов.'));
      await vm.sendMessage(q,options,(r,cuda)=>{
        const a=options.length?options[r.answer.selected]+' · '+pct(r.answer.probabilities[r.answer.selected]):r.text;
        return {a,meta:`${cuda?'CUDA':'CPU'} · ${r.seconds.toFixed(2)} ${t('s','с')} · ${t('Active models','Активные модели')} ${r.active_models}`};
      });
      playground();
    }else{
      const data=await vm.predict(q);
      if(!data)return;
      $('results').innerHTML=screens.resultPanel(vm);
      log(t('Test completed','Тест выполнен')+' · '+data.result.elapsed_ms.toFixed(3)+t(' ms',' мс'));
    }
  }catch(e){$('playError').textContent=e.message;log(e.message)}
  finally{blocking=false;controls.forEach(el=>el.disabled=false);b.innerHTML=icon('play')+esc(['chat','reply'].includes(target)?t('Send','Отправить'):t('Run test','Запустить тест'))}
}
let renaming;
async function about(){
  const [rights,license,notices]=await readNotices();
  if(page!=='settings'||dialog.open)return;
  modal(t('About HREN Studio','О HREN Studio'),`<div class="about stack">
    <p>Hierarchical Recurrent Expert Network<br>0.5.0 · Public Alpha</p>
    <p class="credit">${esc(rights.split('\n')[0])}</p>
    <strong class="terms">${t('GPLv3 + Commercial License','GPLv3 + коммерческая лицензия')}</strong>
    <p>${t('GNU GPLv3 allows commercial use and redistribution under its terms, without royalties. No warranty is provided to the extent permitted by law.','На условиях GNU GPLv3 программу можно распространять и использовать в бизнесе без отчислений. В пределах, разрешённых законом, программа предоставляется без гарантий.')}</p>
    <p>${t('For a separate license to distribute a closed-source version, contact','Для распространения закрытой версии на других условиях напишите на')} <span class="credit">me@olegfed.ru</span>.</p>
    <details><summary>GNU GPL v3</summary><pre id="licenseText" tabindex="0"></pre></details>
    <details><summary>${t('Third-party notices','Сторонние компоненты')}</summary><pre id="thirdPartyText" tabindex="0"></pre></details>
  </div>`);
  $('licenseText').textContent=license;
  $('thirdPartyText').textContent=notices;
}
async function visualTask(title,description,operation,{wizard=false,cancelable=false,openVision=false,installing=false}={}){
  const started=performance.now(),seed=$('visualSeed')?.value;
  blocking=true;view.inert=true;
  modal(title,`<p>${description}</p><progress></progress><small id="visualElapsed" role="status"></small>`,
    cancelable?button('stop',t('Cancel preparation','Отменить подготовку'),'','ghost'):'');
  const update=()=>{$('visualElapsed').textContent=t('Elapsed time','Прошло времени')+' · '+Math.floor((performance.now()-started)/1000)+' '+t('s','с')};
  update();
  const timer=setInterval(update,500);
  try{
    return await operation();
  }catch(error){
    const msg=error instanceof RangeError?message(error.message):error.message;
    if(msg===message('vision_unavailable')||(!installing&&msg===message('vision_weights')))vm.state.visionReady=false;
    throw new Error(msg);
  }finally{
    clearInterval(timer);blocking=false;view.inert=false;
    if(wizard){
      wizardView(2,openVision);
      if(seed!==undefined && !isImageSource(edit.source))$('visualSeed').value=seed;
    }else{
      closeModal();playground();
    }
  }
}
async function act(action){
  if(blocking&&action!=='stop')return;
  const [cmd,arg]=action.split('-'),id=Number(arg),e=vm.project?.experts.find(e=>e.id===id);
  if(cmd==='go'){go(arg);return}
  switch(cmd){
    case 'close':closeModal();break;
    case 'approve':dialog.close('yes');break;
    case 'create':
      if(!await discard())break;
      modal(t('Create Project','Создать проект'),field(t('Project name','Имя проекта'),`<input id="projectName" maxlength="64" value="${t('My project','Мой проект')}">`),cancel()+button('new',t('Create','Создать'),'','primary'));
      $('projectName').select();break;
    case 'new':await loadProject('new',{name:$('projectName').value});break;
    case 'recent':await loadProject('recent',{index:id});break;
    case 'open':await loadProject(cmd);break;
    case 'demo':await loadProject(cmd,arg?{scenario:arg==='text'?'text-flow':arg}:{});break;
    case 'recover':await loadProject(cmd,{slot:arg});break;
    case 'forget':{
      const checkpoint=vm.state.checkpoints.find(item=>item.id===arg);
      if(checkpoint&&await ask(t('Delete this checkpoint? ','Удалить эту контрольную точку? ')+checkpoint.name,t('Delete','Удалить'),true)){
        await vm.dropCheckpoint(arg);home();
      }
      break;
    }
    case 'evaluate':{
      const trigger=view.querySelector(`[data-action="${action}"]`);
      blocking=true;view.inert=true;
      const label=trigger.innerHTML;
      trigger.textContent=t('Evaluating…','Идёт проверка…');$('playError').textContent='';
      try{
        const result=await vm.evaluate(arg==='demo');
        if(result){
          $('results').innerHTML=screens.resultPanel(vm);
          $('results').scrollIntoView({block:'nearest'});
        }
      }catch(error){$('playError').textContent=error.message;log(error.message)}
      finally{trigger.innerHTML=label;blocking=false;view.inert=false}
      break;
    }
    case 'save':case 'saveAs':await save(cmd==='saveAs');break;
    case 'add':wizard();break;
    case 'kind':edit.name=$('expertName').value;if(edit.kind!==arg){edit.kind=arg;edit.csv=null;edit.source='example'}wizardView(1);break;
    case 'source':edit.source=arg;edit.csv=null;wizardView(2);break;
    case 'csv':{
      const draft=edit;
      const source=arg?'self-'+arg:'csv';
      blocking=true;
      try{await vm.chooseData(draft,source)}
      finally{blocking=false;if(dialog.open&&edit===draft)wizardView(2)}
      break;
    }
    case 'loadUrl':{
      const draft=edit, input=$('sourceUrl');
      if(!input.value.trim()||!input.checkValidity()){input.reportValidity();return}
      const trigger=dialog.querySelector('[data-action=loadUrl]');
      trigger.disabled=true;trigger.textContent=t('Loading…','Загрузка…');
      blocking=true;
      let loaded=false;
      try{
        loaded=await vm.loadUrl(draft,input.value);
      }catch(error){throw Error(error instanceof RangeError?message('url'):error.message)}
      finally{blocking=false;if(trigger.isConnected){trigger.disabled=false;trigger.textContent=t('Load text','Загрузить текст')}}
      if(loaded&&edit===draft&&dialog.open)wizardView(2);
      break;
    }
    case 'loadImages':{
      const draft=edit, source=arg==='classes'?'image-classes':'self-'+arg;
      const seed=$('visualSeed');
      if(!seed.checkValidity()){seed.reportValidity();return}
      await visualTask(t('Prepare image data','Подготовка изображений'),t('Choose a folder. Extracting RGB features…','Выберите папку. Извлечение признаков RGB…'),
        ()=>vm.loadImages(draft,source,Number(seed.value)),{wizard:true,cancelable:true});
      break;
    }
    case 'loadVideo':{
      const draft=edit, seed=$('visualSeed');
      if(!seed.checkValidity()){seed.reportValidity();return}
      await visualTask(t('Prepare video data','Подготовка видео'),t('Choose a video. Decode sampled frames and extract RGB features.','Выберите видео. Декодирование кадров выборки и извлечение признаков RGB.'),
        ()=>vm.loadVideo(draft,Number(seed.value)),{wizard:true,cancelable:true});
      break;
    }
    case 'installVision':{
      const wizard=dialog.open&&step===2;
      const download=arg==='download';
      const result=await visualTask(t('Install DeiT Tiny weights','Установка весов DeiT Tiny'),download?
        t('Downloading 22.9 MB from Hugging Face and checking the weights.','Скачивание 22,9 МБ с Hugging Face и проверка весов.'):
        t('Choose the local model.safetensors file. Its weights will be checked.','Выберите локальный файл model.safetensors. Веса будут проверены.'),
        ()=>vm.installVision(download),{wizard,openVision:true,installing:true});
      if(result?.ready)notify(t('Visual encoder ready','Визуальный энкодер готов'));
      break;
    }
    case 'loadDeit':{
      const draft=edit,seed=$('visualSeed'),source='deit-'+arg;
      if(!seed.checkValidity()){seed.reportValidity();return}
      await visualTask(t('Prepare visual features','Подготовка визуальных признаков'),arg==='video'?
        t('Choose a video. Decode sampled frames and encode them with DeiT Tiny on CPU.','Выберите видео. Декодирование кадров выборки и обработка энкодером DeiT Tiny на CPU.'):
        t('Choose a folder. Encode the images with DeiT Tiny on CPU.','Выберите папку. Обработка изображений энкодером DeiT Tiny на CPU.'),
        ()=>arg==='video'?vm.loadVideo(draft,Number(seed.value),source):vm.loadImages(draft,source,Number(seed.value)),
        {wizard:true,cancelable:true,openVision:true});
      break;
    }
    case 'profile':edit.profile=arg;if(arg!=='custom')edit.config=preset(arg);wizardView(3);break;
    case 'device':selectTrainingDevice(arg);break;
    case 'inputExample':{
      vm.useInputExample();$('query').value=vm.text;syncNamedForm();
      $('results').innerHTML=screens.resultPanel(vm);
      $('playError').textContent='';
      const first=[...view.querySelectorAll('[data-named-input]:not(:disabled)')].find(input=>!input.closest('details:not([open])'));
      if(first){$('queryAdvanced').open=false;first.focus()}
      else if(vm.visionExpert())view.querySelector('[data-action=imageInput]:not(:disabled)')?.focus();
      else $('query').focus();
      break;
    }
    case 'imageInput':{
      const vision=vm.visionExpert();
      const data=await visualTask(t('Load image','Загрузка изображения'),vision?
        t('Choose an image. DeiT Tiny encodes it on CPU.','Выберите изображение. Энкодер DeiT Tiny работает на CPU.'):
        t('Choose an image to extract RGB features.','Выберите изображение для извлечения признаков RGB.'),()=>vm.chooseImage());
      if(data)notify(t('Image features loaded','Признаки изображения загружены'));
      break;
    }
    case 'exportVisionTokens':{
      const data=await visualTask(t('Export visual tokens','Экспорт визуальных токенов'),
        t('Choose an image and a JSON file for the exported tokens.','Выберите изображение и файл JSON для экспорта токенов.'),()=>vm.exportVisionTokens());
      if(data)notify(`${t('Visual tokens exported','Визуальные токены экспортированы')} · ${num(data.tokensPerImage)} × ${num(data.dimensions)}`);
      break;
    }
    case 'next':
      if(step===1){
        edit.name=$('expertName').value.trim();
        if(!edit.name)throw Error(message('name'));
        if(vm.project.experts.some(x=>x.name.toLowerCase()===edit.name.toLowerCase()))throw Error(message('duplicate_name'));
      }
      wizardView(step+1);break;
    case 'back':wizardView(step-1);break;
    case 'start':await startTraining();break;
    case 'estimateNow':resetEstimate();await requestEstimate();break;
    case 'architecture':{
      const suggestion=vm.estimate?.suggested;
      if(arg==='suggested'&&validateArchitecture(suggestion)){
        edit.architecture=structuredClone(suggestion);edit.capacity=capacityFor(suggestion.layers,suggestion.family);edit.layerText=suggestion.layers.join(', ');
        refreshArchitectureControls();scheduleEstimate();
      }
      break;
    }
    case 'stop':if(await vm.stopTraining()&&dialog.open){const b=dialog.querySelector('[data-action=stop]');if(b){b.disabled=true;b.textContent=t('Stopping…','Остановка…')}}break;
    case 'train':wizard(e);break;
    case 'resume':await training('resume',{id});break;
    case 'test':if(e?.epochs>0){vm.selectSystem(String(id));go('playground')}break;
    case 'feedback':if(e)feedbackEditor(e);break;
    case 'feedbackTrain':{
      if(!e||vm.output?.target!==String(e.id)||vm.output.text!==vm.text)return;
      const draft=feedbackDraft(e,vm.output.text,$('feedbackTarget').value);
      if(!draft)throw Error(message('feedback'));
      await training('train',draft);
      break;
    }
    case 'goal':goalEditor();break;
    case 'goalStart':await trainGoal();break;
    case 'menu':expertMenu(e);break;
    case 'rename':renaming=id;modal(t('Rename expert','Переименовать эксперта'),field(t('Name','Имя'),`<input id="rename" maxlength="64" value="${esc(e.name)}">`),cancel()+button('renamed',t('Rename','Переименовать'),'','primary'));$('rename').select();break;
    case 'renamed':await mutate('rename',{id:renaming,name:$('rename').value});break;
    case 'duplicate':await mutate('duplicate',{id});break;
    case 'import':await mutate('import',{});break;
    case 'export':if(await vm.exportExpert(id)){closeModal();notify(t('Model exported without training data','Модель экспортирована без обучающих текстов'))}break;
    case 'remove':if(await ask(t('Remove this expert and its connections?','Удалить эксперта и его связи?'),t('Remove','Удалить'),true))await mutate('remove',{id});break;
    case 'run':await run();break;
    case 'about':await about();break;
    case 'logs':modal(t('Session log','Журнал сеанса'),`<div class="logs">${logs.map(([time,msg])=>`<p>${time} · ${esc(msg)}</p>`).join('')||t('No entries yet.','Пока нет записей.')}</div>`);break;
    case 'clearChat':if(vm.target==='reply'){vm.replies=[];vm.active=[]}else vm.chat=[];playground();break;
    case 'release':await vm.release();settings();notify(t('Models unloaded','Модели выгружены'));break;
  }
}
document.addEventListener('click',ev=>{
  const b=ev.target.closest('button[data-action]');
  if(b&&!b.disabled)act(b.dataset.action).catch(report);
});
document.addEventListener('change',ev=>{
  const {id,value}=ev.target;
  if(id==='theme'||id==='lang'){
    if(id==='theme'){theme=value;localStorage.theme=value}
    else{lang=value;localStorage.lang=value}
    setTheme();go(page);
  }
  if(id==='cuda')vm.cuda=ev.target.checked;
  if(id==='architectureCapacity'){
    edit.capacity=value;
    if(value!=='custom'){
      edit.architecture.layers=capacityLayers(value,edit.architecture.family);
      edit.layerText=edit.architecture.layers.join(', ');
    }
    refreshArchitectureControls();scheduleEstimate();
  }
  if(id==='architectureFamily'){
    edit.architecture.family=value;
    if(edit.capacity!=='custom'){
      edit.architecture.layers=capacityLayers(edit.capacity,value);
      edit.layerText=edit.architecture.layers.join(', ');
    }
    refreshArchitectureControls();scheduleEstimate();
  }
  if(id==='architectureActivation'||id.startsWith('cfg-')||['trainingSeed','validationPercent'].includes(id))scheduleEstimate();
  if(id==='system'){
    if(blocking){ev.target.value=vm.target;return}
    vm.selectSystem(value);playground();
  }
  if(id==='compare'){vm.setComparison(value);$('results').innerHTML=screens.resultPanel(vm)}
});
document.addEventListener('input',ev=>{
  if(ev.target.id==='architectureLayers'||ev.target.id.startsWith('cfg-')||['trainingSeed','validationPercent'].includes(ev.target.id))scheduleEstimate();
  if(ev.target.id==='query'&&!['chat','reply'].includes(vm.target)){
    updateQuery(ev.target.value);
    syncNamedForm();
  }else if(ev.target.matches('[data-named-input],[data-named-text]')){
    const hadResult=Boolean(vm.output||vm.evaluation);
    if(vm.setNamedInput(ev.target.dataset.namedInput??'text',ev.target.value)){
      $('query').value=vm.text;
      syncNamedForm(false);
      if(hadResult&&!vm.output)$('results').innerHTML=screens.resultPanel(vm);
    }
  }
});
document.addEventListener('keydown',ev=>{
  if(ev.key==='Enter'&&dialog.open&&ev.target.tagName==='INPUT'){
    const b=dialog.querySelector('.foot .primary');if(b){ev.preventDefault();act(b.dataset.action).catch(report)}
  }
  if(dialog.open||blocking)return;
  if(ev.ctrlKey&&ev.code==='KeyS'){ev.preventDefault();document.activeElement?.blur();save(ev.shiftKey).catch(report)}
  if(ev.ctrlKey&&ev.key==='Enter'&&page==='playground'&&$('query')){ev.preventDefault();run().catch(report)}
});
async function boot(){
  setTheme();
  await vm.initialize();
  go('home');
  // Wait for the adapter probe before a saved GPU preference can start a job.
  blocking=true;view.inert=true;
  try { await vm.detectHardware(); }
  finally {blocking=false;view.inert=false}
  if(localStorage.trainingDevice==='gpu'&&!vm.trainingGpuAvailable){
    const changed=t('GPU unavailable. Training switched to Auto.', 'GPU недоступен. Выбран автоматический режим обучения.');
    notify(changed);log(changed);
  }
  localStorage.trainingDevice=vm.trainingDevice;
  if(page==='settings')settings();
  updateTrainingPickers();
  window.ipc.postMessage('ready');
  if(window.previewMode){
    const {runPreview}=await import('./preview.js');
    const appearance=(locale,palette)=>{lang=locale;theme=palette;setTheme()};
    await runPreview({vm,view,dialog,$,act,go,save,mutate,playground,closeModal,appearance,currentPage:()=>page});
  }
}
boot().catch(err=>{
  report(err);view.textContent=err.message;
  if(window.previewMode)window.ipc.postMessage('report:'+JSON.stringify({error:err.message}));
});
