// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

// Renderers are pure functions. The window adapter binds actions and owns focus.
export function createViews({t, icon, button, mini, opt, field, num, bytes, pct, esc, kindName}) {
  function home({state}){
    const slots=state.checkpoints||[];
    const recovery=slots.length?`<details class="group"><summary>${t('Checkpoints','Контрольные точки')} · ${num(slots.length)}</summary>
      <p>${t('Restored projects open as unsaved copies.','Восстановленные проекты открываются как несохранённые копии.')}</p>
      ${slots.map(c=>`<div class="row between restore"><button class="ghost" data-action="recover-${esc(c.id)}">${icon('clock')}<span class="break">${esc(c.name||t('Earlier checkpoint','Прежняя контрольная точка'))}<small>${esc(new Date(c.time).toLocaleString(t('en-US','ru-RU')))} · ${bytes(c.bytes)}</small></span></button>${c.id!=='legacy'?mini('forget-'+c.id,'trash',t('Delete checkpoint','Удалить контрольную точку')):''}</div>`).join('')}</details>`:'';
    return `<section class="page home"><h1>HREN Studio</h1>
     <p class="lead">${t('Train small neural networks and connect them in a visual editor.','Обучайте небольшие нейросети и связывайте их в редакторе графов.')}</p>
     <div class="row actions wrap">${button('create',t('Create Project','Создать проект'),'plus','primary')}${button('open',t('Open Project','Открыть проект'),'open')}${button('demo',t('Try Demo','Запустить демо'),'play')}</div>
     <div class="row between"><h2>${t('Recent projects','Недавние проекты')}</h2>${state.recovery&&!slots.length?button('recover',t('Open last checkpoint','Открыть контрольную точку'),'clock','ghost'):''}</div>
     <div class="list">${state.recent.length?state.recent.map((f,i)=>button('recent-'+i,f,'file','ghost break')).join(''):`<p>${t('Projects you save or open will appear here.','Здесь появятся сохранённые и открытые проекты.')}</p>`}</div>${recovery}
    </section>`;
  }
  function experts({project}){
    const rows=project.experts.map(e=>`<div class="expert-row">
      <div class="row"><span class="type">${icon(e.kind)}</span><div class="details"><strong class="truncate" title="${esc(e.name)}">${esc(e.name)}</strong><small>${kindName(e.kind)}</small></div></div>
      <div title="${t('Weights and optimizer buffers','Веса и память оптимизатора')}">${num(e.params)} <small>${t('params','парам.')}</small><br><small>${bytes(e.bytes)} RAM</small></div>
      <div><span class="${e.remaining?'accent':'good'}">${e.remaining?t('Paused','Пауза'):t('Trained','Обучен')}</span><br><small>${t('Epochs','Эпохи')} · ${num(e.epochs)}</small></div>
      <div class="row actions">${button((e.remaining?'resume-':'train-')+e.id,e.remaining?t('Resume','Продолжить'):t('Train','Обучить'))}${button('test-'+e.id,t('Test','Тест'))}${mini('menu-'+e.id,'more',t('More actions','Другие действия'))}</div>
    </div>`).join('');
    return `<section class="page"><div class="row wrap between"><h1>${t('Experts','Эксперты')}</h1><div class="row">${button('import',t('Import Model','Импорт модели'),'down','ghost','title=".expert"')}${button('add',t('Add Expert','Добавить эксперта'),'plus','primary')}</div></div>
      ${rows?`<div class="expert-list">${rows}</div><div class="next">${button('go-builder',t('Open Builder','К конструктору'),'builder')}<small>${t('Connect trained experts or start from a template.','Соедините экспертов или выберите шаблон.')}</small></div>`:`<div class="center">${icon('experts')}<h2>${t('Train your first classifier','Обучите первый классификатор')}</h2><p>${t('Choose Add Expert to start with example messages or a CSV file with text and labels.','Нажмите «Добавить эксперта». Для начала подойдут готовые сообщения или CSV с текстами и метками.')}</p></div>`}
    </section>`;
  }
  function trainingDeviceName(device) {
    return device === 'auto' ? t('Auto', 'Авто') : device === 'cpu' ? 'CPU' : device === 'gpu' ? 'GPU' : '—';
  }
  function trainingHint({trainingDevice, hw, trainingGpuAvailable}) {
    if (trainingDevice === 'cpu') return t('Always use the CPU.', 'Всегда использовать CPU.');
    if (trainingDevice === 'gpu' && trainingGpuAvailable) return hw.trainingGpu;
    return trainingGpuAvailable ?
      t('GPU from 1,024 rows, CPU below','GPU от 1 024 строк, иначе CPU')+' · '+hw.trainingGpu :
      t('No compatible training GPU detected. Auto uses CPU.','Совместимый GPU не обнаружен. Авто использует CPU.');
  }
  function trainingPicker(vm) {
    return `<div class="device-picker" data-training-picker><div class="segments" role="group" aria-label="${t('Training device', 'Устройство обучения')}">
      ${['auto','cpu','gpu'].map(device=>button('device-'+device,trainingDeviceName(device),'',vm.trainingDevice===device?'selected':'',
        `aria-pressed="${vm.trainingDevice===device}" ${device==='gpu'&&!vm.trainingGpuAvailable?'disabled':''}`)).join('')}
      </div><small data-device-hint>${esc(trainingHint(vm))}</small></div>`;
  }
  function trainingInfo(summary) {
    if (!['cpu','gpu'].includes(summary?.device)) return null;
    const backend = trainingDeviceName(summary.device) +
      (summary.device==='gpu' && typeof summary.adapter==='string' && summary.adapter ? ' · '+summary.adapter : '');
    const memory = [];
    if (Number.isFinite(summary.vram) && summary.vram >= 0) memory.push({label:'VRAM', value:bytes(summary.vram)});
    if (Number.isFinite(summary.bufferBytes) && summary.bufferBytes > 0)
      memory.push({label:t('Compute buffers','Вычислительные буферы'), value:bytes(summary.bufferBytes)});
    return {backend, memory};
  }
  function trainingSummary(summary) {
    const info = trainingInfo(summary);
    return info ? [info.backend, ...info.memory.map(({label,value})=>label+' '+value)].join(' · ') : '';
  }
  function settings(vm, lang, theme){
    const {hw,worker,cuda}=vm;
    const item=(title,desc,html)=>`<section class="row between"><div><h3>${title}</h3><p>${desc}</p></div>${html}</section>`;
    return `<section class="page settings"><h1>${t('Settings','Настройки')}</h1>
      ${item(t('Language','Язык'),t('Interface language','Язык интерфейса'),`<select id="lang" aria-label="Language">${opt('en','English',lang==='en')}${opt('ru','Русский',lang==='ru')}</select>`)}
      ${item(t('Appearance','Оформление'),t('Window and canvas theme','Окно и рабочее поле'),`<select id="theme" aria-label="${t('Theme','Тема')}">${opt('dark',t('Dark','Тёмная'),theme==='dark')}${opt('light',t('Light','Светлая'),theme==='light')}</select>`)}
      ${item(t('Training device','Устройство обучения'),t('For classifiers and joint mixture training.','Для обучения классификаторов и смеси.'),trainingPicker(vm))}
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
  function summaryRow(title,pred){
    return `<div class="row between"><span class="break">${esc(title)}</span><b class="break">${esc(best(pred))} · ${pct(Math.max(...pred.probabilities))}</b></div>`;
  }
  function evaluationPanel({systems,labels,unknown,skipped}){
    const cells=values=>values.map(v=>`<td>${esc(v)}</td>`).join('');
    const row=(name,values)=>`<tr><th scope="row">${esc(name)}</th>${cells(values)}</tr>`;
    const table=(title,headers,rows)=>`<div class="scrollTable"><table><caption>${title}</caption><thead><tr>${headers.map(h=>`<th scope="col">${esc(h)}</th>`).join('')}</tr></thead><tbody>${rows}</tbody></table></div>`;
    return `<h2>${t('Test set','Проверочная выборка')}</h2><p>${num(systems[0].total)} ${t('labeled examples','примеров с метками')}</p>
      ${systems.map((s,i)=>`<div class="group stack"><strong class="break">${esc(s.name||t('Current graph','Текущий граф'))}</strong>
      <div class="metrics"><span>${t('Accuracy','Доля верных')} <b>${pct(s.accuracy)}</b></span><span>Macro F1 <b>${s.macroF1.toFixed(3)}</b></span><span>${s.correct} / ${s.total} · ${s.elapsed_ms.toFixed(1)} ${t('ms','мс')}</span></div>
      ${s.ties?`<small>${t('Ties resolved by label order','Равные оценки, выбор по порядку меток')} · ${s.ties}</small>`:''}
      <details><summary>${t('Per-class scores and errors','Метрики по классам и ошибки')}</summary>
      ${table(t('Scores by class','Метрики по классам'),[t('Class','Класс'),t('Precision','Точность'),t('Recall','Полнота'),'F1','N'],s.classes.map((c,j)=>row(labels[j],[c.precision.toFixed(3),c.recall.toFixed(3),c.f1.toFixed(3),c.n])).join(''))}
      ${table(t('Confusion matrix · actual rows, predicted columns','Матрица ошибок · строки факта, столбцы прогноза'),['↓ / →',...labels],s.matrix.map((line,j)=>row(labels[j],line)).join(''))}</details></div>`).join('')}
      ${unknown?`<p>${t('Original training rows are unavailable for some experts.','Для части экспертов исходная выборка недоступна.')}</p>`:''}
      ${skipped?`<small>${t('Variants skipped due to different labels','Варианты с другими метками пропущены')} · ${skipped}</small>`:''}
      <p>${t('Overlap was checked against training rows currently stored in this project.','Совпадения проверены по обучающим строкам, сохранённым в проекте.')}</p>`;
  }
  function resultPanel({project,output,previous,evaluation}){
    if(evaluation)return evaluationPanel(evaluation);
    const nameOf=id=>project?.experts.find(e=>e.id===id)?.name||'';
    if(!output)return `<h2>${t('Prediction','Прогноз')}</h2><p class="lead">${t('Run a test to see scores and active experts.','Запустите тест, чтобы увидеть оценки и активных экспертов.')}</p>`;
    const {result:r,baseline,rss}=output;
    const expertSteps=r.trace.filter(s=>s.expert);
    const routes=r.trace.filter(s=>s.kind==='router');
    const mechanics=[...new Set(r.trace.filter(s=>s.kind==='aggregate'||s.mode==='refine').map(s=>s.mode==='mixture'?t('Neural mixture','Нейросетевая смесь'):s.mode==='vote'?t('Vote share','Доля голосов'):s.mode==='refine'?t('Sequential averaging','Последовательное усреднение'):t('Mean probability','Средняя вероятность')))];
    const distribution=(s,raw)=>`<details><summary>${esc(nameOf(s.expert))}</summary><div class="stack">${scores(r.labels,raw)}</div></details>`;
    return `<div class="stack"><div class="small">${mechanics.join(' · ')||t('Class probability','Вероятность класса')}</div>
      <h2 class="break">${esc(best(r))}</h2>${scores(r.labels,r.probabilities)}</div>
      <div class="group"><div class="row between"><h3>${t('Active experts','Активные эксперты')}</h3><small>${expertSteps.length}</small></div>
      ${routes.map(s=>`<small>${s.port?t('Router · fallback branch','Маршрутизатор · иначе'):t('Router · keyword match','Маршрутизатор · совпадение')}</small>`).join('')}
      ${expertSteps.map(s=>`<div class="contribution"><span class="truncate" title="${esc(nameOf(s.expert))}"><i class="dot"></i>${esc(nameOf(s.expert))}</span><span class="truncate">${esc(winners(r.labels,s.raw))}</span><b>${pct(Math.max(...s.raw))}</b></div>`).join('')}</div>
      ${expertSteps.some(s=>s.weight!=null)?`<div class="group stack"><h3>${t('Gate weights','Веса шлюза')}</h3>${scores(expertSteps.map(s=>nameOf(s.expert)),expertSteps.map(s=>s.weight))}</div>`:''}
      ${baseline||previous?.text===output.text?`<div class="group stack">${baseline?summaryRow(t('Alone · ','Отдельно · ')+nameOf(output.compare),baseline):''}${previous?.text===output.text?summaryRow(t('Previous run','Предыдущий запуск'),previous.result):''}</div>`:''}
      <div class="metrics"><span><b>${r.elapsed_ms.toFixed(3)} ${t('ms','мс')}</b></span><span title="${t('Rust process working set, excluding the renderer','Рабочий набор Rust-процесса без окна WebView2')}">RAM <b>${bytes(rss)}</b></span><span title="${t('Active / total parameters in the selected system','Активные параметры / все параметры выбранной системы')}">${t('Active params','Активных параметров')} <b>${num(r.active)} / ${num(r.total)}</b></span></div>
      <details class="group"><summary>${t('Individual probabilities','Вероятности по экспертам')}</summary><div class="stack">${expertSteps.map(s=>distribution(s,s.raw)).join('')}</div></details>`;
  }
  function playground(model){
    const {project,target,worker,text,compare,chat}=model;
    const replyMode=target==='reply',chatMode=target==='chat'||replyMode;
    const list=project?.experts.filter(e=>e.epochs>0)||[];
    const systems=(project?opt('graph',t('Current graph','Текущий граф'),target==='graph'):'')+list.map(e=>opt(e.id,e.name,String(e.id)===target)).join('')+(list.some(e=>e.labels?.join(',')==='Billing,Delivery,Returns')?opt('reply',t('Help desk chat · demo','Чат поддержки · демо'),replyMode):'')+(worker.ready?opt('chat',t('Local chat','Локальный чат'),target==='chat'):'');
    return `<div class="page play"><section class="stack">
      ${field(t('System','Система'),`<select id="system">${systems}</select>`)}
      ${replyMode?`<p>${t('The graph chooses the topic. A small offline model generates one support tip per message. It has no access to orders.','Граф выбирает тему. Небольшая локальная сеть формирует одну подсказку на каждое сообщение. Доступа к заказам нет.')}</p>`:chatMode?`<p>${t('Generation uses one local language model. Multiple choice uses the fixed six-model worker.','Текст генерирует одна локальная языковая модель. Для выбора ответа используется отдельная группа из шести моделей.')}</p>`:''}
      ${field(chatMode?t('Message','Сообщение'):t('Text to classify','Текст для классификации'),`<textarea id="query" rows="4" maxlength="${chatMode?4000:8192}" placeholder="${t('Type a message…','Введите сообщение…')}">${esc(chatMode?'':text)}</textarea>`)}
      ${replyMode?'':chatMode?`<details><summary>${t('Multiple choice','Варианты ответа')}</summary>${field(t('One option per line (2–5)','По одному варианту в строке (2–5)'),'<textarea id="choices"></textarea>')}</details>`:target==='graph'&&list.length?field(t('Compare with','Сравнить с'),`<select id="compare">${opt('',t('No comparison','Без сравнения'),!compare)}${list.map(e=>opt(e.id,e.name,compare===String(e.id))).join('')}</select>`):''}
      <div class="row between">${button('run',chatMode?t('Send','Отправить'):t('Run test','Запустить тест'),'play','primary','title="Ctrl+Enter"')}${chatMode?button('clearChat',t('Clear','Очистить'),'','ghost'):button('go-builder',t('View graph','К графу'),'builder','ghost')}</div>
      ${target==='graph'&&list.length?`<details><summary>${t('Evaluate a test set','Проверить на выборке')}</summary>
        <p>${t('Compare the current graph with saved variants. Use new examples for every class.','Сравните граф с сохранёнными вариантами. Используйте новые примеры для всех классов.')}</p>
        <div class="row wrap">${button('evaluate',t('Open CSV','Открыть CSV'),'open')}${list.some(e=>e.labels?.join(',')==='Billing,Delivery,Returns')?button('evaluate-demo',t('24 demo examples','24 примера демо'),'','ghost'):''}</div></details>`:''}
      <p class="error" id="playError" role="alert"></p></section>
      <section class="result" id="results">${chatMode?`<h2>${t('Conversation','Диалог')}</h2><div class="chatlog group" id="chatlog">${replyMode?model.replies.map(c=>`<div>${esc(c.q)}</div><p>${esc(c.text)}<br><small>${esc(c.class)} · ${c.elapsed_ms.toFixed(2)} ${t('ms','мс')} · ${num(c.result.active)} + ${num(c.generator_params)} ${t('active parameters','активных параметров')} · RAM ${bytes(c.rss)}</small></p>`).join(''):chat.map(c=>`<div>${esc(c.q)}</div><p>${esc(c.a)}<br><small>${esc(c.meta)}</small></p>`).join('')}</div>`:resultPanel(model)}</section>
      </div>`;
  }

  return {home, experts, settings, resultPanel, playground, trainingDeviceName, trainingHint, trainingPicker, trainingInfo, trainingSummary};
}
