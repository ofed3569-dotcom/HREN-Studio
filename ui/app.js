// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

'use strict';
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
const kindName=k=>({word:t('Words','Слова'),char:t('Characters','Символы'),hybrid:t('Words + characters','Слова и символы')})[k];
const pageNames=()=>({home:t('Home','Главная'),experts:t('Experts','Эксперты'),builder:t('Builder','Конструктор'),playground:t('Playground','Тестирование'),settings:t('Settings','Настройки')});
let state={recent:[]},project=null,page='home',dirty=false,cleanup=null,active=[],hw={},worker={},logs=[],blocking=false;
let text='',target='graph',compare='',output=null,previous=null,chat=[],cuda=false,notifyTimer;
function notify(msg){
  clearTimeout(notifyTimer);$('toast').textContent=msg;$('toast').hidden=false;
  notifyTimer=setTimeout(()=>$('toast').hidden=true,3300);
}
function log(msg){logs.unshift([new Date().toLocaleTimeString(),msg]);logs.length=Math.min(100,logs.length)}
function message(code){
  const messages={
    busy:['Wait for the current task to finish.','Дождитесь окончания операции.'],
    input:['Enter a shorter, nonempty text.','Введите непустой текст меньшей длины.'],
    name:['Use a name between 1 and 64 characters.','Введите название длиной от 1 до 64 символов.'],
    duplicate_name:['An expert already has this name.','Эксперт с таким именем уже есть.'],
    open:['Could not open this file. Check its location and permissions.','Не удалось открыть файл. Проверьте путь и права доступа.'],
    extension:['Choose a file with the requested extension.','Выберите файл с указанным расширением.'],
    exists:['This file exists. Choose a new name.','Такой файл уже есть. Измените имя.'],
    write:['Could not save. Check the folder permissions and free space.','Не удалось сохранить файл. Проверьте права на запись и свободное место.'],
    corrupt:['Damaged or unsupported file. The current project is unchanged.','Файл повреждён или имеет другой формат. Текущий проект сохранён в памяти.'],
    version:['Unsupported project version.','Эта версия проекта не поддерживается.'],
    size:['File or training set exceeds the size limit.','Превышен допустимый размер файла или набора данных.'],
    memory:['Insufficient available RAM. Try a smaller dataset.','Недостаточно свободной памяти. Уменьшите объём данных.'],
    checkpoint:['Could not write a checkpoint. Check free disk space.','Не удалось записать контрольную точку. Проверьте место на диске.'],
    csv:['Use UTF-8 CSV with a text,label header and at least two classes.','Нужен CSV в UTF-8 с заголовком text,label и минимум двумя классами.'],
    config:['Check the training settings and their ranges.','Проверьте параметры обучения и их диапазоны.'],
    train:['Training failed. Check the dataset and reduce the learning rate.','Обучение прервано. Проверьте данные и уменьшите скорость обучения.'],
    dataset:['Select a valid labeled dataset.','Выберите набор текстов с метками.'],
    model:['This is not a valid Studio classifier.','Файл не содержит корректной модели Studio.'],
    limit:['This project supports up to 24 experts.','В проект можно добавить до 24 экспертов.'],
    node:['Invalid node or position.','Недопустимый узел или положение.'],
    edge:['Check for duplicate or invalid connections.','Проверьте связи и уберите дубликаты.'],
    graph_limit:['Use at most 96 nodes and 256 connections.','Допустимо до 96 узлов и 256 связей.'],
    terminals:['Add one input and one output.','Добавьте один вход и один выход.'],
    missing_expert:['Use each available expert at most once.','Каждого эксперта можно добавить только один раз.'],
    incompatible:['Check that the class labels match.','Проверьте совпадение меток классов.'],
    ports:['Connect matching ports. Routers accept text, aggregators accept predictions.','Проверьте порты. Маршрутизатор принимает текст, агрегатор принимает прогнозы.'],
    dangling:['Connect every node to the output.','Для каждого узла нужен путь к выходу.'],
    one_input:['Connect one input to each expert and to the output.','У каждого эксперта и выхода должна быть одна входящая связь.'],
    aggregate:['An aggregator needs at least two incoming predictions.','Подключите к агрегатору как минимум два прогноза.'],
    keyword:['Set a keyword for each router.','Задайте ключевое слово для каждого маршрутизатора.'],
    route:['Connect the router input and both branches.','Подключите вход и обе ветви маршрутизатора.'],
    cycle:['Remove loops before running.','Удалите циклы перед запуском.'],
    no_expert:['Add at least one expert.','Добавьте хотя бы одного эксперта.'],
    untrained:['Train this expert first.','Сначала обучите эксперта.'],
    no_result:['No prediction reached the output.','На выход не поступил прогноз.'],
    graph:['Check the graph in Builder.','Проверьте граф в конструкторе.'],
    runtime:['The operation failed. Check the model, available memory and local runtime.','Операция не выполнена. Проверьте модель, свободную память и локальную среду.']
  };
  return t(...(messages[code]||messages.runtime));
}
async function rpc(name,data={}){
  const r=await fetch('/api/'+name,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(data)});
  const res=await r.json();
  if(res.error){throw new Error(message(res.error))}
  return res.ok;
}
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
function ask(msg,yes=t('Continue','Продолжить'),danger=false){
  return new Promise(resolve=>{
    modal(msg,'',cancel()+button('approve',yes,'',danger?'danger':'primary'));
    dialog.addEventListener('close',()=>resolve(dialog.returnValue==='yes'),{once:true});
    dialog.returnValue='';
  });
}
dialog.addEventListener('cancel',e=>{if(blocking)e.preventDefault()});
function closeModal(){if(dialog.open)dialog.close('')}
const discard=async()=>!dirty||await ask(t('Discard unsaved changes?','Закрыть проект без сохранения?'),t('Discard','Не сохранять'),true);
window.requestExit=async()=>{
  if(blocking){report(new Error(message('busy')));return}
  if(dialog.open){closeModal();return}
  if(await discard())window.ipc.postMessage('exit');
};
function accept(s,changed=true){
  if(!s)return;
  state=s;project=s.project;dirty=changed;
  if(s.recent_ok===false)notify(t('Recent list could not be updated.','Не удалось обновить список недавних проектов.'));
}
function setTheme(){
  document.documentElement.lang=lang;
  document.documentElement.dataset.theme=theme;
  window.ipc.postMessage(theme);
}
function header(){
  $('head').innerHTML=`${project?`<span class="crumb truncate" title="${esc(project.name)}">${esc(project.name)}</span><span class="muted">/</span>`:''}<span>${pageNames()[page]}</span><span class="spacer"></span>${project?`${dirty?`<span class="dot" title="${t('Unsaved','Не сохранено')}"></span>`:''}${button('save',t('Save','Сохранить'),'save','ghost','title="Ctrl+S"')}${mini('saveAs','more',t('Save as…','Сохранить как…'))}`:''}`;
}
function go(next){
  if(blocking)return;
  if(cleanup){cleanup();cleanup=null}
  page=next;view.className='';view.innerHTML='';view.scrollTop=0;
  const nav=k=>`<button data-action="go-${k}" class="ghost ${page===k?'current':''}" title="${pageNames()[k]}" aria-label="${pageNames()[k]}" ${page===k?'aria-current="page"':''}>${icon(k)}<span>${pageNames()[k]}</span></button>`;
  $('rail').innerHTML=`<div class="brand row"><img src="/mark.svg" alt=""><span>HREN Studio</span></div><nav>${['home','experts','builder','playground'].map(nav).join('')}</nav><div class="spacer"></div>${nav('settings')}`;
  header();
  if(!project && !['home','settings'].includes(page) && !(page==='playground'&&worker.ready)){
    view.innerHTML=`<div class="center">${icon(next)}<h2>${t('Start with a project','Начните с проекта')}</h2><p>${t('Create a workspace for your experts or try the help desk demo.','Создайте проект для экспертов или запустите демо службы поддержки.')}</p><div class="row">${button('create',t('Create Project','Создать проект'),'plus','primary')}${button('demo',t('Try Demo','Запустить демо'),'play')}</div></div>`;return;
  }
  ({home,experts,builder,playground,settings})[page]();
}
function home(){
  view.innerHTML=`<section class="page home"><h1>HREN Studio</h1>
   <p class="lead">${t('Train small neural networks and connect them in a visual editor.','Обучайте небольшие нейросети и связывайте их в редакторе графов.')}</p>
   <div class="row actions wrap">${button('create',t('Create Project','Создать проект'),'plus','primary')}${button('open',t('Open Project','Открыть проект'),'open')}${button('demo',t('Try Demo','Запустить демо'),'play')}</div>
   <div class="row between"><h2>${t('Recent projects','Недавние проекты')}</h2>${state.recovery?button('recover',t('Open last checkpoint','Открыть контрольную точку'),'clock','ghost'):''}</div>
   <div class="list">${state.recent.length?state.recent.map((f,i)=>button('recent-'+i,f,'file','ghost break')).join(''):`<p>${t('Projects you save or open will appear here.','Здесь появятся сохранённые и открытые проекты.')}</p>`}</div>
  </section>`;
}
async function loadProject(cmd,args={}){
  if(cmd!=='new' && !(await discard()))return;
  const s=await rpc(cmd,{...args,ru:lang==='ru'});if(!s)return;
  accept(s,['demo','new','recover'].includes(cmd));
  closeModal();output=previous=null;target='graph';compare='';active=[];chat=[];
  text=cmd==='demo'?t('My package is late. Where is my order?','Где мой заказ? Доставка задерживается.'):'';
  go(cmd==='demo'?'builder':'experts');
  log(t('Project opened','Проект открыт')+' · '+project.name);
}
async function save(copy=false){
  if(!project||blocking)return;
  const draft=JSON.stringify(project.graph);
  let saved;
  try {
    blocking=true;view.inert=true;
    saved=await rpc('save',{graph:project.graph,copy});
  }finally{blocking=false;view.inert=false}
  if(saved){
    state=saved;dirty=JSON.stringify(project.graph)!==draft;header();
    if(page==='home')home();
    notify(saved.recent_ok?t('Project saved','Проект сохранён'):t('Saved. Recent list unavailable.','Проект сохранён. Список недавних проектов недоступен.'));
    log(t('Saved','Сохранено')+' · '+project.name)
  }
}
function experts(){
  const rows=project.experts.map(e=>`<div class="expert-row">
    <div class="row"><span class="type">${icon(e.kind)}</span><div class="details"><strong class="truncate" title="${esc(e.name)}">${esc(e.name)}</strong><small>${kindName(e.kind)}</small></div></div>
    <div title="${t('Weights and optimizer buffers','Веса и память оптимизатора')}">${num(e.params)} <small>${t('params','парам.')}</small><br><small>${bytes(e.bytes)} RAM</small></div>
    <div><span class="${e.remaining?'accent':'good'}">${e.remaining?t('Paused','Пауза'):t('Trained','Обучен')}</span><br><small>${t('Epochs','Эпохи')} · ${num(e.epochs)}</small></div>
    <div class="row actions">${button((e.remaining?'resume-':'train-')+e.id,e.remaining?t('Resume','Продолжить'):t('Train','Обучить'))}${button('test-'+e.id,t('Test','Тест'))}${mini('menu-'+e.id,'more',t('More actions','Другие действия'))}</div>
  </div>`).join('');
  view.innerHTML=`<section class="page"><div class="row wrap between"><h1>${t('Experts','Эксперты')}</h1><div class="row">${button('import',t('Import Model','Импорт модели'),'down','ghost','title=".expert"')}${button('add',t('Add Expert','Добавить эксперта'),'plus','primary')}</div></div>
    ${rows?`<div class="expert-list">${rows}</div><div class="next">${button('go-builder',t('Open Builder','К конструктору'),'builder')}<small>${t('Connect trained experts or start from a template.','Соедините экспертов или выберите шаблон.')}</small></div>`:`<div class="center">${icon('experts')}<h2>${t('Train your first classifier','Обучите первый классификатор')}</h2><p>${t('Choose Add Expert to start with example messages or a CSV file with text and labels.','Нажмите «Добавить эксперта». Для начала подойдут готовые сообщения или CSV с текстами и метками.')}</p></div>`}
  </section>`;
}
function builder(){
  view.className='canvas';
  cleanup=window.mountBuilder(view,{tr:t,escape:esc,icon,project,active,kindName,
    onMount:window.previewMode?(api=>window.canvasTest=api):null,
    change:g=>{if(output)previous=output;output=null;project.graph=g;active=[];dirty=true;header()},
    validate:async graph=>{try{await rpc('validate',{graph});return null}catch(e){return e.message}},
    run:()=>{target='graph';if(output?.target!=='graph')output=null;go('playground')},
    add:()=>{go('experts');wizard()},notify,confirm:ask});
}
let edit,step;
function wizard(expert){
  edit={id:expert?.id,kind:expert?.kind||'hybrid',name:expert?.name||'',source:expert?.samples?'current':'example',
    profile:expert?'custom':'balanced',config:expert?.config||preset('balanced'),csv:null};
  wizardView(expert?2:1);
}
function preset(profile){
  return {epochs:({fast:5,balanced:12,quality:32})[profile],batch:16,optimizer:'adam',rate:.01,checkpoint:0,accumulation:1};
}
function wizardView(n){
  step=n;
  let html='',title='';
  if(step===1){
    title=t('Create a classifier','Создание классификатора');
    const choices=[['hybrid',t('A good starting point for mixed text.','Подходит для текстов разного типа.')],['word',t('Recognizes common words.','Учитывает знакомые слова.')],['char',t('Uses short letter patterns.','Ищет повторяющиеся сочетания букв.')]];
    html=field(t('Expert name','Имя эксперта'),`<input id="expertName" maxlength="64" value="${esc(edit.name)}" placeholder="${t('e.g. Order support','Например, Поддержка')}">`)+
      `<div class="wizard-types">${choices.map(([k,d])=>`<button data-action="kind-${k}" class="${k===edit.kind?'selected':''}">${icon(k)}<span>${kindName(k)}<small>${d}</small></span></button>`).join('')}</div>`;
  }else if(step===2){
    title=t('Choose training data','Данные для обучения');
    const current=project.experts.find(e=>e.id===edit.id);
    html=`<div class="wizard-types">${current?.samples?`<button data-action="source-current" class="${edit.source==='current'?'selected':''}">${icon('file')}<span>${t('Current data','Текущие данные')}<small>${current.samples} ${t('examples','примеров')}</small></span></button>`:''}
      <button data-action="source-example" class="${edit.source==='example'?'selected':''}">${icon('play')}<span>${t('Help desk example','Сообщения в поддержку')}<small>${t('60 messages about billing, delivery and returns.','60 обращений об оплате, доставке и возврате.')}</small></span></button>
      <button data-action="csv" class="${edit.source==='csv'?'selected':''}">${icon('open')}<span class="break">${edit.csv?esc(edit.csv.name)+' · '+edit.csv.rows:t('Choose CSV file','Выбрать CSV')}<small>${t('UTF-8, text,label header, at least two classes.','UTF-8, заголовок text,label, от двух классов.')}</small></span></button></div>
      <p class="small">${t('The project will include a copy of the training data.','Копия обучающих данных войдёт в файл проекта.')}</p>`;
  }else{
    title=t('Training profile','Режим обучения');
    const c=edit.config;
    const input=(key,label,min,max,inc=1)=>field(label,`<input type="number" id="cfg-${key}" min="${min}" max="${max}" step="${inc}" value="${c[key]}" required>`);
    html=`<div class="segments">${Object.entries({fast:t('Fast','Быстро'),balanced:t('Balanced','Баланс'),quality:t('Quality','Качество'),custom:t('Custom','Вручную')}).map(([k,v])=>button('profile-'+k,v,'',edit.profile===k?'selected':'')).join('')}</div>
      ${edit.profile==='custom'?`<div class="two">${input('epochs',t('Epochs','Эпохи'),1,1000)}${input('rate',t('Learning rate','Скорость обучения'),0.0000001,1,'any')}
      ${input('batch',t('Batch size','Размер пакета'),1,1024)}${field(t('Optimizer','Оптимизатор'),`<select id="cfg-optimizer">${opt('adam','Adam',c.optimizer==='adam')}${opt('sgd','SGD',c.optimizer==='sgd')}</select>`)}</div>
      <details><summary>${t('Advanced','Дополнительно')}</summary><div class="two">${input('accumulation',t('Batches per update','Пакетов на шаг'),1,1024)}${input('checkpoint',t('Save every N epochs','Сохранять через N эпох'),0,1000)}</div>
      <small>${t('0 disables periodic saves. A checkpoint replaces the previous local snapshot.','0 отключает периодическую запись. Новая контрольная точка заменяет предыдущую.')}</small></details>`:
      `<p>${t('Training epochs','Число эпох')} · ${c.epochs}</p>`}
      <p class="small break">${esc(edit.name)} · CPU · FP32</p>`;
  }
  const back=step>(edit.id?2:1)?button('back',t('Back','Назад'),'','ghost'):cancel();
  const next=step===3?button('start',t('Start training','Начать обучение'),'play','primary'):button('next',t('Continue','Далее'),'next','primary');
  modal(title,html,back+next,t('Step','Шаг')+' '+(edit.id?step-1:step)+' / '+(edit.id?3:4));
  $('expertName')?.focus();
}
function readConfig(){
  if(edit.profile!=='custom')return true;
  for(const key of Object.keys(edit.config)){
    const el=$('cfg-'+key);
    if(!el.checkValidity()){if(el.closest('details'))el.closest('details').open=true;el.reportValidity();return false}
    edit.config[key]=key==='optimizer'?el.value:Number(el.value);
  }
  return true;
}
async function mutate(cmd,params){
  const next=await rpc(cmd,{...params,graph:project.graph});if(!next)return;
  accept(next);active=[];output=previous=null;compare='';target='graph';
  closeModal();go('experts');return next;
}
async function training(cmd,args){
  if(blocking)return;
  const title=args.name||project.experts.find(e=>e.id===args.id)?.name;
  blocking=true;
  modal(t('Training','Обучение')+' · '+title,`<progress id="progress"></progress><p id="stat">${t('Preparing data…','Подготовка данных…')}</p><div class="metrics" id="meters"></div>`,button('stop',t('Stop and save checkpoint','Остановить и сохранить')),t('Final step','Последний шаг'));
  let running=true;
  const clock=x=>x==null?'—':x.toFixed(2)+t(' s',' с');
  async function poll(){
    if(!running)return;
    try{
      const p=await rpc('progress');
      if(p&&running){
        $('progress').max=p.total;$('progress').value=p.done;
        $('stat').textContent=`${p.done} / ${p.total} · ${t('Loss','Потери')} ${p.loss?.toFixed(6)??'—'}`;
        $('meters').innerHTML=`<span>${t('Elapsed','Прошло')} <b>${clock(p.elapsed)}</b></span><span>${t('Remaining','Осталось')} <b>${clock(p.eta)}</b></span><span>RAM <b>${bytes(p.rss)}</b></span><span>VRAM <b>${t('CPU only','только CPU')}</b></span>`;
      }
    }finally{if(running)setTimeout(poll,130)}
  }
  setTimeout(()=>poll().catch(report),80);
  try{
    const s=await rpc(cmd,{...args,graph:project.graph});
    accept(s);active=[];output=previous=null;compare='';target='graph';
    const e=cmd==='add'?project.experts.at(-1):project.experts.find(e=>e.id===args.id);
    const msg=s.stopped?t('Paused at a checkpoint','Остановлено с сохранением'):t('Training complete','Обучение завершено');
    log(msg+' · '+e.name+' · '+t('Loss','Потери')+' '+(e.loss?.toFixed(6)??'—'));
    notify(msg+' · '+e.name);closeModal();
  }catch(e){
    if(edit&&cmd!=='resume'){blocking=false;wizardView(3)}else closeModal();
    report(e)
  }finally{blocking=false;running=false;go('experts')}
}
function expertMenu(e){
  modal(e.name,`<p class="break">${kindName(e.kind)} · ${num(e.params)} ${t('parameters','параметров')}<br>${t('Training examples','Примеры обучения')} · ${num(e.samples)}<br>${t('Loss','Потери')} · ${e.loss?.toFixed(6)??'—'}</p><small class="break">${e.labels.map(esc).join(' · ')}</small>
    <div class="menuList">${button('rename-'+e.id,t('Rename','Переименовать'),'edit','ghost')}${button('duplicate-'+e.id,t('Duplicate','Дублировать'),'copy','ghost')}
    ${button('export-'+e.id,t('Export model','Экспорт модели'),'up','ghost')}${button('remove-'+e.id,t('Remove','Удалить'),'trash','ghost danger')}</div>`);
}
function settings(){
  const item=(title,desc,html)=>`<section class="row between"><div><h3>${title}</h3><p>${desc}</p></div>${html}</section>`;
  view.innerHTML=`<section class="page settings"><h1>${t('Settings','Настройки')}</h1>
    ${item(t('Language','Язык'),t('Interface language','Язык интерфейса'),`<select id="lang" aria-label="Language">${opt('en','English',lang==='en')}${opt('ru','Русский',lang==='ru')}</select>`)}
    ${item(t('Appearance','Оформление'),t('Window and canvas theme','Окно и рабочее поле'),`<select id="theme" aria-label="${t('Theme','Тема')}">${opt('dark',t('Dark','Тёмная'),theme==='dark')}${opt('light',t('Light','Светлая'),theme==='light')}</select>`)}
    ${item(t('Local training','Локальное обучение'),t('Text classifiers run on the CPU.','Классификаторы текста работают на процессоре.'),'<strong>CPU · FP32</strong>')}
    <details><summary>${t('Advanced','Дополнительно')}</summary><div class="stack">
    <p>RAM · ${bytes(hw.ram)}<br>${(hw.gpus||[]).map(g=>esc(g.name)+' · '+bytes(g.bytes)).join('<br>')||t('No dedicated GPU detected','Дискретная видеокарта не обнаружена')}</p>
    ${worker.ready?`<div class="row wrap"><span>${t('Local text worker','Локальная генерация')}</span>${worker.cuda?`<label class="row"><input type="checkbox" id="cuda" ${cuda?'checked':''}>CUDA</label>`:'CPU'}${button('release',t('Unload models','Выгрузить модели'),'','',worker.loaded?'':'disabled')}</div>`:''}
    <div class="row">${button('logs',t('View session log','Открыть журнал сеанса'),'clock')}</div></div></details>
    <div class="row wrap about-row">${button('about',t('About HREN Studio','О HREN Studio'),'','ghost')}<small>0.1.0 · Public Alpha</small></div></section>`;
}
function scores(labels,values){
  const top=Math.max(...values);
  return labels.map((name,i)=>`<div><div class="row between"><span class="break">${esc(name)}</span><b>${pct(values[i])}</b></div><div class="bar ${values[i]===top?'':'secondary'}"><div style="width:${Math.min(values[i]*100,100)}%"></div></div></div>`).join('');
}
const winners=(labels,values)=>{
  const maximum=Math.max(...values);
  return labels.filter((_,i)=>values[i]===maximum).join(' / ');
};
const best=pred=>winners(pred.labels,pred.probabilities);
const nameOf=id=>project?.experts.find(e=>e.id===id)?.name||'';
function summaryRow(title,pred){
  return `<div class="row between"><span class="break">${esc(title)}</span><b class="break">${esc(best(pred))} · ${pct(Math.max(...pred.probabilities))}</b></div>`;
}
function resultPanel(){
  if(!output)return `<h2>${t('Prediction','Прогноз')}</h2><p class="lead">${t('Run a test to see scores and active experts.','Запустите тест, чтобы увидеть оценки и активных экспертов.')}</p>`;
  const {result:r,baseline,rss}=output;
  const expertSteps=r.trace.filter(s=>s.expert);
  const routes=r.trace.filter(s=>s.kind==='router');
  const mechanics=[...new Set(r.trace.filter(s=>s.kind==='aggregate'||s.mode==='refine').map(s=>s.mode==='vote'?t('Vote share','Доля голосов'):s.mode==='refine'?t('Sequential averaging','Последовательное усреднение'):t('Mean probability','Средняя вероятность')))];
  const distribution=(s,raw)=>`<details><summary>${esc(nameOf(s.expert))}</summary><div class="stack">${scores(r.labels,raw)}</div></details>`;
  return `<div class="stack"><div class="small">${mechanics.join(' · ')||t('Class probability','Вероятность класса')}</div>
    <h2 class="break">${esc(best(r))}</h2>${scores(r.labels,r.probabilities)}</div>
    <div class="group"><div class="row between"><h3>${t('Active experts','Активные эксперты')}</h3><small>${expertSteps.length}</small></div>
    ${routes.map(s=>`<small>${s.port?t('Router · fallback branch','Маршрутизатор · иначе'):t('Router · keyword match','Маршрутизатор · совпадение')}</small>`).join('')}
    ${expertSteps.map(s=>`<div class="contribution"><span class="truncate" title="${esc(nameOf(s.expert))}"><i class="dot"></i>${esc(nameOf(s.expert))}</span><span class="truncate">${esc(winners(r.labels,s.raw))}</span><b>${pct(Math.max(...s.raw))}</b></div>`).join('')}</div>
    ${baseline||previous?.text===output.text?`<div class="group stack">${baseline?summaryRow(t('Alone · ','Отдельно · ')+nameOf(output.compare),baseline):''}${previous?.text===output.text?summaryRow(t('Previous run','Предыдущий запуск'),previous.result):''}</div>`:''}
    <div class="metrics"><span><b>${r.elapsed_ms.toFixed(3)} ${t('ms','мс')}</b></span><span title="${t('Rust process working set, excluding the renderer','Рабочий набор Rust-процесса без окна WebView2')}">RAM <b>${bytes(rss)}</b></span><span title="${t('Active / total parameters in the selected system','Активные параметры / все параметры выбранной системы')}">${t('Active params','Активных параметров')} <b>${num(r.active)} / ${num(r.total)}</b></span></div>
    <details class="group"><summary>${t('Individual probabilities','Вероятности по экспертам')}</summary><div class="stack">${expertSteps.map(s=>distribution(s,s.raw)).join('')}</div></details>`;
}
function playground(){
  if(!project)target='chat';
  const chatMode=target==='chat';
  const list=project?.experts.filter(e=>e.epochs>0)||[];
  const systems=(project?opt('graph',t('Current graph','Текущий граф'),target==='graph'):'')+list.map(e=>opt(e.id,e.name,String(e.id)===target)).join('')+(worker.ready?opt('chat',t('Local chat','Локальный чат'),chatMode):'');
  view.innerHTML=`<div class="page play"><section class="stack">
    ${field(t('System','Система'),`<select id="system">${systems}</select>`)}
    ${chatMode?`<p>${t('Generation uses one local language model. Multiple choice uses the fixed six-model worker.','Текст генерирует одна локальная языковая модель. Для выбора ответа используется отдельная группа из шести моделей.')}</p>`:''}
    ${field(chatMode?t('Message','Сообщение'):t('Text to classify','Текст для классификации'),`<textarea id="query" rows="4" maxlength="${chatMode?4000:8192}" placeholder="${t('Type a message…','Введите сообщение…')}">${esc(chatMode?'':text)}</textarea>`)}
    ${chatMode?`<details><summary>${t('Multiple choice','Варианты ответа')}</summary>${field(t('One option per line (2–5)','По одному варианту в строке (2–5)'),'<textarea id="choices"></textarea>')}</details>`:target==='graph'&&list.length?field(t('Compare with','Сравнить с'),`<select id="compare">${opt('',t('No comparison','Без сравнения'),!compare)}${list.map(e=>opt(e.id,e.name,compare===String(e.id))).join('')}</select>`):''}
    <div class="row between">${button('run',chatMode?t('Send','Отправить'):t('Run test','Запустить тест'),'play','primary','title="Ctrl+Enter"')}${chatMode?button('clearChat',t('Clear','Очистить'),'','ghost'):button('go-builder',t('View graph','К графу'),'builder','ghost')}</div>
    <p class="error" id="playError" role="alert"></p></section>
    <section class="result" id="results">${chatMode?`<h2>${t('Conversation','Диалог')}</h2><div class="chatlog group" id="chatlog">${chat.map(c=>`<div>${esc(c.q)}</div><p>${esc(c.a)}<br><small>${esc(c.meta)}</small></p>`).join('')}</div>`:resultPanel()}</section>
    </div>`;
  if(chatMode)$('chatlog').scrollTop=$('chatlog').scrollHeight;
}
async function run(){
  if(blocking)return;
  const q=$('query').value.trim();
  if(!q){$('query').focus();return}
  $('playError').textContent='';
  const b=view.querySelector('[data-action=run]');
  const controls=[...view.querySelectorAll('input,textarea,select,button')];
  controls.forEach(el=>el.disabled=true);
  b.textContent=t('Running…','Выполняется…');
  blocking=true;
  try{
    if(target==='chat'){
      const options=$('choices').value.split('\n').map(s=>s.trim()).filter(Boolean);
      if(options.length===1||options.length>5||options.some(s=>[...s].length>1000))throw Error(t('Enter two to five options.','Введите от двух до пяти вариантов.'));
      const context=Array.from(chat.map(c=>c.q+'\n'+c.a).join('\n')).slice(-7500).join('');
      const r=await rpc('chat',{question:q,context,options,tokens:options.length?0:96,cuda});
      const a=options.length?options[r.answer.selected]+' · '+pct(r.answer.probabilities[r.answer.selected]):r.text;
      chat.push({q,a,meta:`${cuda?'CUDA':'CPU'} · ${r.seconds.toFixed(2)} ${t('s','с')} · ${t('Active models','Активные модели')} ${r.active_models}`});
      worker.loaded=true;playground();
    }else{
      text=q;
      const data=await rpc('predict',{text,graph:project.graph,single:target==='graph'?null:Number(target),compare:target==='graph'&&compare?Number(compare):null});
      if(output)previous=output;
      output={...data,text,target,compare:Number(compare)};
      active=target==='graph'?data.result.trace.map(s=>s.id):[];
      $('results').innerHTML=resultPanel();log(t('Test completed','Тест выполнен')+' · '+data.result.elapsed_ms.toFixed(3)+t(' ms',' мс'));
    }
  }catch(e){$('playError').textContent=e.message;log(e.message)}
  finally{blocking=false;controls.forEach(el=>el.disabled=false);b.innerHTML=icon('play')+esc(target==='chat'?t('Send','Отправить'):t('Run test','Запустить тест'))}
}
let renaming;
async function about(){
  const content = async url=>{
    const response=await fetch(url);
    if(!response.ok)throw new Error(t('Cannot load license text.','Не удалось открыть текст лицензии.'));
    return response.text();
  };
  const [rights,license,notices]=await Promise.all(['/copyright.txt','/license.txt','/notices.txt'].map(content));
  if(page!=='settings'||dialog.open)return;
  modal(t('About HREN Studio','О HREN Studio'),`<div class="about stack">
    <p>Hierarchical Recurrent Expert Network<br>0.1.0 · Public Alpha</p>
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
async function act(action){
  if(blocking&&action!=='stop')return;
  const [cmd,arg]=action.split('-'),id=Number(arg),e=project?.experts.find(e=>e.id===id);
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
    case 'open':case 'recover':case 'demo':await loadProject(cmd);break;
    case 'save':case 'saveAs':await save(cmd==='saveAs');break;
    case 'add':wizard();break;
    case 'kind':edit.name=$('expertName').value;edit.kind=arg;wizardView(1);break;
    case 'source':edit.source=arg;wizardView(2);break;
    case 'csv':{
      const meta=await rpc('csv');
      if(meta&&dialog.open){edit.source='csv';edit.csv=meta;wizardView(2)}
      break;
    }
    case 'profile':edit.profile=arg;if(arg!=='custom')edit.config=preset(arg);wizardView(3);break;
    case 'next':
      if(step===1){
        edit.name=$('expertName').value.trim();
        if(!edit.name)throw Error(message('name'));
        if(project.experts.some(x=>x.name.toLowerCase()===edit.name.toLowerCase()))throw Error(message('duplicate_name'));
      }
      wizardView(step+1);break;
    case 'back':wizardView(step-1);break;
    case 'start':if(readConfig())await training(edit.id?'train':'add',edit);break;
    case 'stop':await rpc('stop');if(dialog.open){const b=dialog.querySelector('[data-action=stop]');if(b){b.disabled=true;b.textContent=t('Finishing epoch…','Завершение эпохи…')}}break;
    case 'train':wizard(e);break;
    case 'resume':await training('resume',{id});break;
    case 'test':target=String(id);output=null;go('playground');break;
    case 'menu':expertMenu(e);break;
    case 'rename':renaming=id;modal(t('Rename expert','Переименовать эксперта'),field(t('Name','Имя'),`<input id="rename" maxlength="64" value="${esc(e.name)}">`),cancel()+button('renamed',t('Rename','Переименовать'),'','primary'));$('rename').select();break;
    case 'renamed':await mutate('rename',{id:renaming,name:$('rename').value});break;
    case 'duplicate':await mutate('duplicate',{id});break;
    case 'import':await mutate('import',{});break;
    case 'export':if(await rpc('export',{id})){closeModal();notify(t('Model exported without training data','Модель экспортирована без обучающих текстов'))}break;
    case 'remove':if(await ask(t('Remove this expert and its connections?','Удалить эксперта и его связи?'),t('Remove','Удалить'),true))await mutate('remove',{id});break;
    case 'run':await run();break;
    case 'about':await about();break;
    case 'logs':modal(t('Session log','Журнал сеанса'),`<div class="logs">${logs.map(([time,msg])=>`<p>${time} · ${esc(msg)}</p>`).join('')||t('No entries yet.','Пока нет записей.')}</div>`);break;
    case 'clearChat':chat=[];playground();break;
    case 'release':worker=await rpc('release');settings();notify(t('Models unloaded','Модели выгружены'));break;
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
  if(id==='cuda')cuda=ev.target.checked;
  if(id==='system'){
    if(blocking){ev.target.value=target;return}
    if(output)previous=output;
    target=value;output=null;playground();
  }
  if(id==='compare'){compare=value;if(output){previous=output;output=null;$('results').innerHTML=resultPanel()}}
});
document.addEventListener('input',ev=>{
  if(ev.target.id==='query'&&target!=='chat'){
    text=ev.target.value;
    if(output&&text!==output.text){previous=output;output=null;$('results').innerHTML=resultPanel()}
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
  accept(await rpc('state'),false);
  go('home');
  const h=await rpc('hardware');
  hw=h.hardware;worker=h.worker;
  if(page==='settings')settings();
  window.ipc.postMessage('ready');
  if(window.previewMode){const script=document.createElement('script');script.src='/preview.js';document.head.appendChild(script)}
}
boot().catch(err=>{
  report(err);view.textContent=err.message;
  if(window.previewMode)window.ipc.postMessage('report:'+JSON.stringify({error:err.message}));
});
