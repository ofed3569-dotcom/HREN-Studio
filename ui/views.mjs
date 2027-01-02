// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

import {expertArchitecture, validateArchitecture, hasVisionFields, isVisionField, isImageSource, isVisionSource} from './view-model.mjs';
import {errorMessage} from './messages.mjs';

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
     <div class="row wrap demo-more">${button('demo-network',t('HREN network demo','Демо сети HREN'),'builder','ghost')}${button('demo-text',t('Text flow demo','Демо текстовой цепочки'),'reply','ghost')}</div>
     <div class="row between"><h2>${t('Recent projects','Недавние проекты')}</h2>${state.recovery&&!slots.length?button('recover',t('Open last checkpoint','Открыть контрольную точку'),'clock','ghost'):''}</div>
     <div class="list">${state.recent.length?state.recent.map((f,i)=>button('recent-'+i,f,'file','ghost break')).join(''):`<p>${t('Projects you save or open will appear here.','Здесь появятся сохранённые и открытые проекты.')}</p>`}</div>${recovery}
    </section>`;
  }
  function architectureFamily(value) {
    return value==='residual' ? t('Residual MLP','Остаточная MLP') : t('Dense MLP','Полносвязная MLP');
  }
  function activationName(value) {
    return {tanh:'tanh',relu:'ReLU',leaky_relu:'Leaky ReLU'}[value]||value;
  }
  function architectureDescription(expert,compact=false) {
    const {family,activation,layers}=expertArchitecture(expert);
    const sizes=compact&&layers.length>3 ? layers[0]+' → … → '+layers.at(-1)+' ('+layers.length+')' : layers.join(' → ');
    return `${architectureFamily(family)} · ${activationName(activation)} · ${sizes}`;
  }
  function architectureLayers(expert,compact=false) {
    const {layers}=expertArchitecture(expert);
    return compact&&layers.length>3 ? layers[0]+' → … → '+layers.at(-1)+' ('+layers.length+')' : layers.join(' → ');
  }
  function experts({project}){
    const rows=project.experts.map(e=>{
      const validation=e.learning?.history?.at(-1)?.validation;
      const quality=Number.isFinite(validation?.accuracy)?t('Val. accuracy','Точность вал.')+' '+pct(validation.accuracy):
        Number.isFinite(validation?.mae)?'MAE '+t('val.','вал.')+' '+numeric(validation.mae):
        Number.isFinite(validation?.loss)?t('Val. loss','Потери вал.')+' '+numeric(validation.loss):'';
      return `<div class="expert-row">
      <div class="row"><span class="type">${icon(e.kind)}</span><div class="details"><strong class="truncate" title="${esc(e.name)}">${esc(e.name)}</strong><small class="truncate" title="${esc(kindName(e.kind))}">${esc(kindName(e.kind))}</small></div></div>
      <div title="${t('Weights and optimizer buffers','Веса и память оптимизатора')}">${num(e.params)} <small>${t('params','парам.')}</small><br><small class="break" title="${esc(architectureDescription(e))}">${esc(architectureLayers(e,true))} · ${bytes(e.bytes)} RAM</small></div>
      <div><span class="${e.remaining?'accent':e.epochs?'good':''}">${e.remaining?t('Paused','Пауза'):e.epochs?t('Trained','Обучен'):t('Untrained','Не обучен')}</span><br><small>${t('Epochs','Эпохи')} · ${num(e.epochs)}${e.remaining?' · '+num(e.remaining)+' '+t('left','ост.') : ''}</small>${quality?`<br><small class="break">${esc(quality)}</small>`:''}</div>
      <div class="row actions">${button((e.remaining?'resume-':'train-')+e.id,e.remaining?t('Resume','Продолжить'):t('Train','Обучить'))}${button('test-'+e.id,t('Test','Тест'),'','',e.epochs?'':'disabled')}${mini('menu-'+e.id,'more',t('More actions','Другие действия'))}</div>
    </div>`}).join('');
    return `<section class="page"><div class="row wrap between"><h1>${t('Experts','Эксперты')}</h1><div class="row">${button('import',t('Import Model','Импорт модели'),'down','ghost','title=".expert"')}${button('add',t('Add Expert','Добавить эксперта'),'plus','primary')}</div></div>
      ${rows?`<div class="expert-list">${rows}</div><div class="next">${button('go-builder',t('Open Builder','К конструктору'),'builder')}<small>${t('Connect trained experts or start from a template.','Соедините экспертов или выберите шаблон.')}</small></div>`:`<div class="center">${icon('experts')}<h2>${t('Train your first expert','Обучите первого эксперта')}</h2><p>${t('Use example data or a CSV of labeled text, numerical signals, or response pairs.','Выберите готовый пример или CSV с текстами и метками, числовыми сигналами либо парами ответов.')}</p></div>`}
    </section>`;
  }
  function resourceEstimate(vm,valid,architecture) {
    const retry=button('estimateNow',t('Recalculate','Пересчитать'),'','ghost');
    if(!valid)return `<div class="resource-state">${architecture?.family==='residual' ? t('Use equal hidden widths for residual layers and check training settings.','Для остаточной сети задайте одинаковые ширины слоёв и проверьте параметры обучения.') : t('Check layer widths and training settings.','Проверьте размеры слоёв и параметры обучения.')}</div>`;
    if(vm.estimateStatus==='pending'||vm.estimateStatus==='idle')return `<div class="resource-state" role="status">${t('Estimating resource needs…','Оценка потребности в ресурсах…')}</div>`;
    if(vm.estimateStatus==='error'||!vm.estimate)return `<div class="resource-state"><p class="error">${esc(vm.estimateError||t('Could not estimate resources.','Не удалось оценить ресурсы.'))}</p>${retry}</div>`;
    const e=vm.estimate, g=e.gpu||{};
    const budget=(required,available)=>`${bytes(required)} / ${bytes(available)}`;
    const suggested=validateArchitecture(e.suggested)&&JSON.stringify(e.suggested)!==JSON.stringify(architecture);
    return `<div class="row between resource-heading"><strong>${t('Resource estimate','Оценка ресурсов')}</strong><span class="${e.fits?'good':'error'}">${e.fits?t('Fits','Достаточно'):t('Does not fit','Недостаточно')}</span></div>
      <small class="resource-spec break">${esc(architectureDescription({architecture:e.architecture||architecture},true))}${['cpu','gpu'].includes(e.estimatedDevice)?` · ${t('Estimated device','Расчётное устройство')} ${trainingDeviceName(e.estimatedDevice)}`:''}</small>
      ${e.trainingConfig?`<div class="resource-metrics training-plan">
        <div><small>${t('Epochs','Эпохи')}</small><b>${num(e.trainingConfig.epochs)}</b></div>
        <div><small>${t('Optimizer updates','Шаги оптимизатора')}</small><b>${num(e.optimizerSteps)}</b></div>
        <div><small>${t('Training / validation samples','Обучение / валидация')}</small><b>${num(e.trainingSamples)} / ${num(e.validationSamples)}</b></div>
        <div><small>${t('Learning rate','Скорость обучения')}</small><b>${numeric(e.effectiveRate??e.trainingConfig.rate)}</b></div>
      </div>`:''}
      <div class="resource-metrics">
        <div><small>${t('Parameters','Параметры')}</small><b>${num(e.params)}</b></div>
        <div><small>${t('Training rows','Строки выборки')}</small><b>${num(e.rows)}</b></div>
        <div><small>${t('Inputs / outputs','Входы / выходы')}</small><b>${num(e.inputs)} / ${num(e.outputs)}</b></div>
        <div><small>${t('Model memory','Память модели')}</small><b>${bytes(e.modelBytes)}</b></div>
        <div class="resource-wide ${e.fitsProject===false?'resource-warning':''}"><small>${t('Expert file estimate / limit','Файл эксперта / предел')}</small><b>${budget(e.storageBytes,e.limits?.modelBytes)}</b></div>
        <div class="${e.fitsRam===false?'resource-warning':''}"><small>${t('Training RAM / available','ОЗУ обучения / доступно')}</small><b>${budget(e.trainingRamBytes,e.ramAvailableBytes)}</b></div>
        <div class="${e.fitsProject===false?'resource-warning':''}"><small>${t('Project size / limit','Размер проекта / предел')}</small><b>${budget(e.projectBytes,e.projectLimitBytes)}</b></div>
        ${Number.isFinite(e.work)?`<div class="resource-wide"><small>${t('Work per epoch (parameters × rows)','Нагрузка за эпоху (параметры × строки)')}</small><b>${num(e.work)}</b></div>`:''}
      </div>
      ${g.available?`<div class="resource-gpu ${vm.trainingDevice==='gpu'&&!g.fits?'resource-warning':''}"><strong class="break">GPU · ${esc(g.adapter||'')}</strong>
        <small>${t('Required / free memory','Требуется / свободно')} · ${budget(g.requiredBytes,g.freeBytes)}${Number.isFinite(g.batchRows)?` · ${num(g.batchRows)} ${t('rows per batch','строк в пакете')}`:''}</small>
        ${!g.fits&&vm.trainingDevice==='auto'?`<small>${t('Auto can use CPU for this configuration.','Авто может использовать CPU для этой конфигурации.')}</small>`:''}
        </div>`:`<small>${t('Compatible training GPU unavailable.','Совместимый GPU для обучения недоступен.')}</small>`}
      ${suggested?`<div class="row wrap resource-suggested"><small>${t('Fitting suggestion','Вариант по ресурсам')} · ${esc(architectureDescription({architecture:e.suggested},true))}</small>${button('architecture-suggested',t('Apply suggested','Применить'),'','ghost')}</div>`:''}`;
  }
  function trainingDeviceName(device) {
    return device === 'auto' ? t('Auto', 'Авто') : device === 'cpu' ? 'CPU' : device === 'gpu' ? 'GPU' : '—';
  }
  function trainingHint({trainingDevice, hw, trainingGpuAvailable}) {
    if (trainingDevice === 'cpu') return t('Always use the CPU.', 'Всегда использовать CPU.');
    if (trainingDevice === 'gpu' && trainingGpuAvailable) return hw.trainingGpu;
    return trainingGpuAvailable ?
      t('Chooses CPU or GPU by data and model size','Выбирает CPU или GPU по объёму данных и размеру модели')+' · '+hw.trainingGpu :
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
    const fallback=summary.fallback ? t('Auto switched to CPU','Авто: переход на CPU')+' · '+errorMessage(summary.fallback,t) : '';
    return {backend, memory, fallback};
  }
  function trainingSummary(summary) {
    const info = trainingInfo(summary);
    return info ? [info.backend, ...info.memory.map(({label,value})=>label+' '+value),info.fallback].filter(Boolean).join(' · ') : '';
  }
  function settings(vm, lang, theme){
    const {hw,worker,cuda}=vm;
    const item=(title,desc,html)=>`<section class="row between"><div><h3>${title}</h3><p>${desc}</p></div>${html}</section>`;
    return `<section class="page settings"><h1>${t('Settings','Настройки')}</h1>
      ${item(t('Language','Язык'),t('Interface language','Язык интерфейса'),`<select id="lang" aria-label="Language">${opt('en','English',lang==='en')}${opt('ru','Русский',lang==='ru')}</select>`)}
      ${item(t('Appearance','Оформление'),t('Window and canvas theme','Окно и рабочее поле'),`<select id="theme" aria-label="${t('Theme','Тема')}">${opt('dark',t('Dark','Тёмная'),theme==='dark')}${opt('light',t('Light','Светлая'),theme==='light')}</select>`)}
      ${item(t('Training device','Устройство обучения'),t('For independent experts and joint mixture training.','Для обучения отдельных экспертов и смеси.'),trainingPicker(vm))}
      <details><summary>${t('Advanced','Дополнительно')}</summary><div class="stack">
      <p>RAM · ${bytes(hw.ram)}<br>${(hw.gpus||[]).map(g=>esc(g.name)+' · '+bytes(g.bytes)).join('<br>')||t('No graphics adapter reported','Сведения о графическом адаптере отсутствуют')}</p>
      ${worker.ready?`<div class="row wrap"><span>${t('Local text worker','Локальная генерация')}</span>${worker.cuda?`<label class="row"><input type="checkbox" id="cuda" ${cuda?'checked':''}>CUDA</label>`:'CPU'}${button('release',t('Unload models','Выгрузить модели'),'','',worker.loaded?'':'disabled')}</div>`:''}
      <div class="row">${button('logs',t('View session log','Открыть журнал сеанса'),'clock')}</div></div></details>
      <div class="row wrap about-row">${button('about',t('About HREN Studio','О HREN Studio'),'','ghost')}<small>0.5.0 · Public Alpha</small></div></section>`;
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
  function flowEvaluation({task,systems,labels,unknown,skipped,skippedNames},title){
    const signal=task==='signal';
    const metric=value=>Number.isFinite(value)?value.toFixed(5):'—';
    return `<h2>${t('Test set','Проверочная выборка')}</h2><p>${signal?t('Numerical predictions','Числовые прогнозы'):t('Exact text response match','Точное совпадение текстовых ответов')}</p>
      ${(systems||[]).map(system=>`<div class="group stack"><strong class="break">${esc(system.name||title)}</strong>
        <div class="metrics">${signal?`<span>MAE <b>${metric(system.mae)}</b></span><span>RMSE <b>${metric(system.rmse)}</b></span>`:
          `<span>${t('Exact match','Точное совпадение')} <b>${pct(system.accuracy)}</b></span><span>${num(system.correct)} / ${num(system.total)}</span>`}
          <span>${num(system.total)} ${t('examples','примеров')}</span><span>${Number(system.elapsed_ms).toFixed(1)} ${t('ms','мс')}</span></div>
        ${signal&&system.fields?.length?`<details ${system.fields.length<=12?'open':''}><summary>${t('Metrics by output field','Метрики по выходным полям')} · ${num(system.fields.length)}</summary><div class="scrollTable"><table><thead><tr><th>${t('Output field','Выходное поле')}</th><th>MAE</th><th>RMSE</th></tr></thead><tbody>${system.fields.map((field,i)=>`<tr><th scope="row">${esc(labels?.[i]||field.name||String(i+1))}</th><td>${metric(field.mae)}</td><td>${metric(field.rmse)}</td></tr>`).join('')}</tbody></table></div></details>`:''}</div>`).join('')}
      ${unknown?`<p>${t('Training history is incomplete for some experts. Test independence cannot be guaranteed.','История обучения части экспертов неполна. Независимость тестовых данных не гарантируется.')}</p>`:''}
      ${skipped?`<small class="break">${t('Incompatible variants skipped','Несовместимые варианты пропущены')} · ${num(skipped)}${skippedNames?.length?' · '+esc(skippedNames.join(', ')):''}</small>`:''}`;
  }
  function evaluationPanel(data,title=t('Current graph','Текущий граф')){
    if(['signal','reply'].includes(data.task))return flowEvaluation(data,title);
    const {systems,labels,unknown,skipped,skippedNames}=data;
    const cells=values=>values.map(v=>`<td>${esc(v)}</td>`).join('');
    const row=(name,values)=>`<tr><th scope="row">${esc(name)}</th>${cells(values)}</tr>`;
    const table=(title,headers,rows)=>`<div class="scrollTable"><table><caption>${title}</caption><thead><tr>${headers.map(h=>`<th scope="col">${esc(h)}</th>`).join('')}</tr></thead><tbody>${rows}</tbody></table></div>`;
    return `<h2>${t('Test set','Проверочная выборка')}</h2><p>${num(systems[0].total)} ${t('labeled examples','примеров с метками')}</p>
      ${systems.map((s,i)=>`<div class="group stack"><strong class="break">${esc(s.name||title)}</strong>
      <div class="metrics"><span>${t('Accuracy','Доля верных')} <b>${pct(s.accuracy)}</b></span><span>Macro F1 <b>${s.macroF1.toFixed(3)}</b></span><span>${s.correct} / ${s.total} · ${s.elapsed_ms.toFixed(1)} ${t('ms','мс')}</span></div>
      ${s.ties?`<small>${t('Ties resolved by label order','Равные оценки, выбор по порядку меток')} · ${s.ties}</small>`:''}
      <details><summary>${t('Per-class scores and errors','Метрики по классам и ошибки')}</summary>
      ${table(t('Scores by class','Метрики по классам'),[t('Class','Класс'),t('Precision','Точность'),t('Recall','Полнота'),'F1','N'],s.classes.map((c,j)=>row(labels[j],[c.precision.toFixed(3),c.recall.toFixed(3),c.f1.toFixed(3),c.n])).join(''))}
      ${table(t('Confusion matrix · actual rows, predicted columns','Матрица ошибок · строки факта, столбцы прогноза'),['↓ / →',...labels],s.matrix.map((line,j)=>row(labels[j],line)).join(''))}</details></div>`).join('')}
      ${unknown?`<p>${t('Training history is incomplete for some experts. Test independence cannot be guaranteed.','История обучения части экспертов неполна. Независимость тестовых данных не гарантируется.')}</p>`:''}
      ${skipped?`<small class="break">${t('Incompatible variants skipped','Несовместимые варианты пропущены')} · ${num(skipped)}${skippedNames?.length?' · '+esc(skippedNames.join(', ')):''}</small>`:''}
      <p>${t('Overlap was checked against the available training history.','Совпадения проверены по доступной истории обучения.')}</p>`;
  }
  const numeric=value=>Number.isFinite(value)?Number(value.toPrecision(6)).toString():'—';
  function learningMetrics(m) {
    if(!m)return '';
    const fields=[
      [t('Loss','Потери'),m.loss,numeric],
      [t('Accuracy','Доля верных'),m.accuracy,pct],
      ['MAE',m.mae,numeric],['RMSE',m.rmse,numeric]
    ];
    return fields.filter(([,value])=>Number.isFinite(value)).map(([label,value,format])=>
      `<span>${label} <b>${format(value)}</b></span>`).join('');
  }
  function learningHistory(expert) {
    const learning=expert?.learning, history=learning?.history||[], latest=history.at(-1);
    if(!learning)return '';
    const sources={csv:t('CSV dataset','Выборка CSV'),example:t('Example data','Данные примера'),
      current:t('Existing data','Текущие данные'),feedback:t('User feedback','Обратная связь'),
      'self-text':t('Text corpus','Текстовый корпус'),'self-signal':t('Signal sequence','Последовательность сигналов'),
      'self-vtt':t('VTT captions','Субтитры VTT'),'self-srt':t('SRT captions','Субтитры SRT'),
      'self-url':t('Web text / captions','Веб-текст / субтитры'),
      'self-images':t('Image patches','Фрагменты изображений'),
      'self-frames':t('Frame pairs','Пары кадров'),'self-video':t('Decoded video frames','Декодированные кадры видео'),'image-classes':t('Image classes','Классы изображений'),
      'deit-classes':t('DeiT · Image classes','DeiT · Классы изображений'),
      'deit-images':t('DeiT · Image reconstruction target','DeiT · Восстановление признаков'),
      'deit-frames':t('DeiT · Frame pairs','DeiT · Пары кадров'),
      'deit-video':t('DeiT · Decoded video frames','DeiT · Декодированные кадры видео')};
    return `<div class="group stack learning-history"><strong>${t('Training quality','Качество обучения')}</strong>
      <small>${sources[learning.source]||t('Stored training data','Сохранённые данные')}${Number.isFinite(learning.validationSamples)?' · '+num(learning.validationSamples)+' '+t('validation examples','примеров валидации'):''}${Number.isFinite(learning.seed)?' · '+t('Seed','Начальное число')+' '+String(learning.seed):''}</small>
      ${latest?`<small>${t('Epoch','Эпоха')} ${num(latest.epoch)}</small>
      ${latest.validation?`<div class="quality-set validation-metrics"><small>${t('Validation','Валидация')}</small><div class="metrics">${learningMetrics(latest.validation)}</div></div>`:''}
      <div class="quality-set"><small>${t('Training','Обучение')}</small><div class="metrics">${learningMetrics(latest.train)}</div></div>`:''}
      ${learning.exposureComplete===false?`<small>${t('Earlier training history is incomplete. Independent test data cannot be guaranteed.','История прежнего обучения неполна. Независимость тестовых данных не гарантируется.')}</small>`:''}
      ${history.length>1?`<details><summary>${t('Epoch history','История эпох')} · ${num(history.length)}</summary><div class="epoch-history">${history.slice().reverse().map(e=>
        `<div><small>${t('Epoch','Эпоха')} ${num(e.epoch)}</small><div class="metrics">${learningMetrics(e.train)}</div>${e.validation?`<small>${t('Validation','Валидация')}</small><div class="metrics">${learningMetrics(e.validation)}</div>`:''}</div>`).join('')}</div></details>`:''}
    </div>`;
  }
  function channelValues(values){
    const records=Object.entries(values||{});
    if(!records.length)return '';
    const render=entries=>`<div class="signal-values">${entries.map(([name,value])=>`<div><span class="break">${esc(name)}</span><strong>${esc(numeric(value))}</strong></div>`).join('')}</div>`;
    const visual=records.filter(([name])=>isVisionField(name));
    if(hasVisionFields(visual.map(([name])=>name))){
      const other=records.filter(([name])=>!isVisionField(name));
      return (other.length?channelValues(Object.fromEntries(other)):'')+
        `<details><summary>${t('CLS embedding · 192 dimensions','Вектор CLS · 192 компоненты')}</summary>${render(visual)}</details>`;
    }
    return records.length<=12?render(records):`<details><summary>${t('Numerical values','Числовые значения')} · ${num(records.length)}</summary>${render(records)}</details>`;
  }
  function circuitMetrics(result,rss){
    return `<div class="metrics"><span><b>${Number(result.elapsed_ms).toFixed(3)} ${t('ms','мс')}</b></span><span title="${t('Rust process working set, excluding the renderer','Рабочий набор Rust-процесса без окна WebView2')}">RAM <b>${bytes(rss)}</b></span><span title="${t('Active / total parameters in the selected system','Активные параметры / все параметры выбранной системы')}">${t('Active params','Активных параметров')} <b>${num(result.active)} / ${num(result.total)}</b></span></div>`;
  }
  function flowResultPanel(project,output){
    const r=output.result,trace=r.trace||[];
    const categorical=r.labels?.length>0 && r.probabilities?.length===r.labels.length;
    const groups=new Map();
    for(const step of trace){
      const round=step.round??1;
      if(!groups.has(round))groups.set(round,[]);
      groups.get(round).push(step);
    }
    const rounds=[...groups.entries()];
    const nodeKind=kind=>({input:t('Input','Вход'),output:t('Output','Выход'),memory:t('Memory','Память'),
      aggregate:t('Aggregate','Агрегатор'),router:t('Router','Маршрутизатор'),expert:t('Expert','Эксперт')})[kind]||kind;
    const renderStep=step=>{
      const expert=project?.experts.find(e=>e.id===step.expert);
      const values=step.values || (expert?.labels?.length===step.raw?.length && step.raw?.length?
        Object.fromEntries(expert.labels.map((name,i)=>[name,step.raw[i]])):null);
      return `<div class="trace-step"><div class="row between"><strong class="break">${esc(expert?.name||nodeKind(step.kind))}</strong>${step.kind==='memory'?`<small>${t('Previous round','Предыдущий раунд')}</small>`:''}</div>
        ${step.text!=null?`<p class="trace-text break">${esc(step.text)}${step.text_truncated?` <small>${t('… (preview)','… (фрагмент)')}</small>`:''}</p>`:''}${channelValues(values)}</div>`;
    };
    return `<div class="stack"><div class="small">${t('Directed HREN flow','Направленный поток HREN')}${r.rounds!=null?` · ${t('Rounds','Раунды')} ${num(r.rounds)}`:''}</div>
      ${r.text!=null?`<div class="generated-output"><h2>${t('Generated text','Сгенерированный текст')}</h2><p class="break">${esc(r.text)}</p></div>`:''}
      ${categorical?`<h2 class="break">${esc(best(r))}</h2>${scores(r.labels,r.probabilities)}`:Object.keys(r.values||{}).length?`<h2>${t('Output signals','Выходные сигналы')}</h2>${channelValues(r.values)}`:''}
      </div>${circuitMetrics(r,output.rss)}
      ${rounds.length?`<div class="group"><div class="row between"><h3>${t('Execution trace','Трасса выполнения')}</h3><small>${num(trace.length)} ${t('steps','шагов')}</small></div>
        ${rounds.map(([round,steps],i)=>`<details class="trace-round" ${i===rounds.length-1?'open':''}><summary>${t('Round','Раунд')} ${num(round)} · ${num(steps.length)} ${t('steps','шагов')}</summary><div>${steps.map(renderStep).join('')}</div></details>`).join('')}</div>`:''}`;
  }
  function resultPanel({project,output,previous,evaluation,target}){
    if(evaluation)return evaluationPanel(evaluation,project?.experts.find(e=>String(e.id)===target)?.name);
    const nameOf=id=>project?.experts.find(e=>e.id===id)?.name||'';
    if(!output)return `<h2>${t('Prediction','Прогноз')}</h2><p class="lead">${t('Run a test to see the outputs and active experts.','Запустите тест, чтобы увидеть результаты и активных экспертов.')}</p>`;
    const {result:r,baseline,rss}=output;
    const expert=project?.experts.find(e=>String(e.id)===output.target&&e.epochs>0);
    const feedback=expert?`<div class="group stack"><small>${t('Use a verified target to teach this expert.','Обучите эксперта по проверенному целевому результату.')}</small>${button('feedback-'+expert.id,t('Teach from this test','Обучить на этом примере'),'','ghost')}</div>`:'';
    const rgb=['r','g','b'].map(key=>r.values?.[key]);
    const pixel=['self-images','self-frames','self-video'].includes(expert?.learning?.source)&&rgb.every(value=>Number.isFinite(value)&&Math.abs(value)<=1)?
      rgb.map(value=>Math.round((value+1)*127.5)):null;
    const color=pixel?`<div class="row group"><span class="pixel-color" style="background:rgb(${pixel.join(',')})"></span><div><strong>${t('Predicted center pixel','Прогноз центрального пикселя')}</strong><br><small>RGB ${pixel.join(', ')}</small></div></div>`:'';
    if(r.rounds!=null || r.values!=null || r.text!=null || r.trace?.some(s=>s.values!=null||s.text!=null||s.round!=null))
      return flowResultPanel(project,output)+color+feedback;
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
      ${baseline?.probabilities?.length||previous?.text===output.text&&previous.result?.probabilities?.length?`<div class="group stack">${baseline?.probabilities?.length?summaryRow(t('Alone · ','Отдельно · ')+nameOf(output.compare),baseline):''}${previous?.text===output.text&&previous.result?.probabilities?.length?summaryRow(t('Previous run','Предыдущий запуск'),previous.result):''}</div>`:''}
      ${circuitMetrics(r,rss)}
      <details class="group"><summary>${t('Individual probabilities','Вероятности по экспертам')}</summary><div class="stack">${expertSteps.map(s=>distribution(s,s.raw)).join('')}</div></details>${feedback}`;
  }
  function visionControls(model){
    const ready=model.state?.visionReady===true;
    const actions=`<small class="break">timm/deit_tiny_patch16_224.fb_in1k · ${t('Apache-2.0 license','лицензия Apache-2.0')}</small>
      <div class="row wrap">${button('installVision-download',t('Download 22.9 MB from Hugging Face','Скачать 22,9 МБ с Hugging Face'),'down','ghost')}${button('installVision-local',t('Choose model.safetensors','Выбрать model.safetensors'),'open','ghost')}</div>`;
    return `<div class="stack"><small class="${ready?'good':''}">${ready?t('Weights installed','Веса установлены'):t('Install the weights to use this encoder.','Для работы энкодера установите веса.')}</small>
      ${ready?`<details><summary>${t('Replace weights','Заменить веса')}</summary>${actions}</details>`:actions}</div>`;
  }
  function visionStatus(model){
    const data=model.visionInput;
    if(data){
      const measures=[data.name];
      if(Number.isFinite(data.tokensPerImage)&&Number.isFinite(data.dimensions))measures.push(`${num(data.tokensPerImage)} × ${num(data.dimensions)}`);
      if(Number.isFinite(data.elapsedMs))measures.push(`${num(Math.round(data.elapsedMs))} ${t('ms','мс')}`);
      return measures.filter(Boolean).join(' · ');
    }
    const fields=model.inputFields().filter(isVisionField);
    const values=model.namedQuery();
    const filled=fields.filter(name=>Number.isFinite(values?.[name])&&Math.abs(values[name])<=1).length;
    return `${t('CLS input fields','Входные поля CLS')} · ${filled} / ${fields.length}`;
  }
  function namedInputs(model,fields,example,vision=false){
    const values=model.namedQuery?.()??null;
    const extra=Object.keys(values||{}).filter(name=>name!=='text'&&!fields.includes(name)).length;
    const grid=names=>`<div class="named-input-grid" role="group" aria-label="${t('Named numerical inputs','Именованные числовые входы')}">
        ${names.map(name=>field(name,`<input type="number" min="-1" max="1" step="any" required data-named-input="${esc(name)}" value="${Number.isFinite(values?.[name])?esc(values[name]):''}" ${values?'':'disabled'}/>`)).join('')}
      </div>`;
    const visualFields=vision?fields.filter(isVisionField):[];
    const ordinaryFields=vision?fields.filter(name=>!isVisionField(name)):fields;
    return `<div class="named-inputs">
      <div class="row between"><strong>${t('Numerical inputs','Числовые входы')}</strong><small>${t('Range −1 to 1','Диапазон от −1 до 1')}</small></div>
      ${ordinaryFields.length?grid(ordinaryFields):''}
      ${visualFields.length?`<details id="visualFeatures"><summary>${t('CLS input details','Компоненты входного вектора CLS')} · ${num(visualFields.length)}</summary>${grid(visualFields)}</details>`:''}
      ${vision?field(t('Optional text','Необязательный текст'),`<input type="text" data-named-text value="${typeof values?.text==='string'?esc(values.text):''}" ${values?'':'disabled'}/>`):''}
      <small class="named-warning" data-named-warning ${values?'hidden':''} role="status">${t('Correct the advanced JSON or use the example.','Исправьте JSON в дополнительных настройках или подставьте пример.')}</small>
      ${example?button('inputExample',t('Use example input','Подставить пример'),'','ghost'):''}
      <details id="queryAdvanced" ${values?'':'open'}><summary>${t('Advanced input · JSON','Дополнительный ввод · JSON')}</summary>
        <div class="named-advanced">
          ${vision?'':field(t('Optional text','Необязательный текст'),`<input type="text" data-named-text value="${typeof values?.text==='string'?esc(values.text):''}" ${values?'':'disabled'}/>`)}
          ${field(t('Raw JSON','Исходный JSON'),`<textarea id="query" rows="4" maxlength="16384" spellcheck="false">${esc(model.text)}</textarea>`)}
          <small data-named-extra ${extra?'':'hidden'}>${t('Additional fields are preserved in JSON.','Дополнительные поля сохраняются в JSON.')}</small>
        </div></details>
    </div>`;
  }
  function playground(model){
    const {project,target,worker,text,compare,chat}=model;
    const replyMode=target==='reply',chatMode=target==='chat'||replyMode;
    const list=project?.experts.filter(e=>e.epochs>0)||[];
    const flow=!chatMode&&Boolean(model.isFlowTarget?.());
    const graphFlow=Boolean(model.isFlowTarget?.('graph'));
    const fields=model.inputFields?.()||[];
    const vision=!chatMode&&Boolean(model.visionExpert?.());
    const rawExample=flow?model.inputExample?.():'';
    const example=vision&&rawExample==='{}'?'':rawExample;
    const classic=list.filter(e=>!['signal','signal-classifier','reply'].includes(e.kind));
    const legacyDemo=!graphFlow&&classic.some(e=>e.labels?.join(',')==='Billing,Delivery,Returns');
    const flowDemo=graphFlow&&['network','text-flow'].includes(project?.demoScenario);
    const single=list.find(e=>String(e.id)===target);
    const visual=single&&!vision&&!isVisionSource(single.learning?.source)&&isImageSource(single.learning?.source);
    const visionReady=model.state?.visionReady===true;
    const systems=(project?opt('graph',t('Current graph','Текущий граф'),target==='graph'):'')+list.map(e=>opt(e.id,e.name,String(e.id)===target)).join('')+(legacyDemo?opt('reply',t('Help desk chat · demo','Чат поддержки · демо'),replyMode):'')+(worker.ready?opt('chat',t('Local chat','Локальный чат'),target==='chat'):'');
    return `<div class="page play"><section class="stack">
      ${field(t('System','Система'),`<select id="system">${systems}</select>`)}
      ${replyMode?`<p>${t('The graph chooses the topic. A small offline model generates one support tip per message. It has no access to orders.','Граф выбирает тему. Небольшая локальная сеть формирует одну подсказку на каждое сообщение. Доступа к заказам нет.')}</p>`:chatMode?`<p>${t('Generation uses one local language model. Multiple choice uses the fixed six-model worker.','Текст генерирует одна локальная языковая модель. Для выбора ответа используется отдельная группа из шести моделей.')}</p>`:''}
      ${!chatMode?`<details class="group stack" ${vision?'open':''}><summary>${t('DeiT Tiny visual encoder','Визуальный энкодер DeiT Tiny')}</summary>${visionControls(model)}
        <small>${t('Local CPU encoder · 196 patch tokens and a 192-dimensional CLS embedding.','Локальный энкодер на CPU · 196 токенов фрагментов и 192 компоненты вектора CLS.')}</small>
        <div class="row wrap">${vision?button('imageInput',t('Load image','Загрузить изображение'),'open','ghost',visionReady?'':'disabled'):''}${button('exportVisionTokens',t('Export all visual tokens','Экспортировать все визуальные токены'),'up','ghost',visionReady?'':'disabled')}</div>
        ${vision?`<small data-vision-status class="break">${esc(visionStatus(model))}</small>`:''}</details>`:''}
      ${visual?`<div class="row wrap">${button('imageInput',t('Load image','Загрузить изображение'),'open','ghost')}<small>${single.learning.source==='image-classes'?t('4×4 RGB averages','Средние RGB в сетке 4×4'):t('Center RGB neighborhood','Окрестность центрального пикселя')}</small></div>`:''}
      ${flow&&fields.length?(visual?`<details id="visualFeatures"><summary>${t('Numerical image features','Числовые признаки изображения')} · ${fields.length}</summary>${namedInputs(model,fields,example)}</details>`:namedInputs(model,fields,example,vision)):field(chatMode?t('Message','Сообщение'):flow?t('Text or named JSON input','Текст или именованный JSON-ввод'):t('Text to classify','Текст для классификации'),`<textarea id="query" rows="4" maxlength="${chatMode?4000:flow?16384:8192}" placeholder="${t('Type a message…','Введите сообщение…')}">${esc(chatMode?'':text)}</textarea>`)}
      ${flow&&!fields.length?`<div class="flow-input-help"><small>${t('Enter text or a JSON object with text and numerical fields.','Введите текст или объект JSON с текстом и числовыми полями.')}</small>${example?button('inputExample',t('Use example input','Подставить пример'),'','ghost'):''}</div>`:''}
      ${replyMode?'':chatMode?`<details><summary>${t('Multiple choice','Варианты ответа')}</summary>${field(t('One option per line (2–5)','По одному варианту в строке (2–5)'),'<textarea id="choices"></textarea>')}</details>`:target==='graph'&&!flow&&classic.length?field(t('Compare with','Сравнить с'),`<select id="compare">${opt('',t('No comparison','Без сравнения'),!compare)}${classic.map(e=>opt(e.id,e.name,compare===String(e.id))).join('')}</select>`):''}
      <div class="row between">${button('run',chatMode?t('Send','Отправить'):t('Run test','Запустить тест'),'play','primary','title="Ctrl+Enter"')}${chatMode?button('clearChat',t('Clear','Очистить'),'','ghost'):button('go-builder',t('View graph','К графу'),'builder','ghost')}</div>
      ${(target==='graph'&&list.length||single)?`<details><summary>${t('Evaluate a test set','Проверить на выборке')}</summary>
        <p>${single?t('Use independent labeled examples to evaluate this expert.','Проверьте эксперта на независимых примерах с целевыми значениями.'):flow?t('Compare compatible graph variants on new numerical targets or text responses.','Сравните совместимые варианты графа по новым числовым целям или текстовым ответам.'):t('Compare the current graph with saved variants. Use new examples for every class.','Сравните граф с сохранёнными вариантами. Используйте новые примеры для всех классов.')}</p>
        <div class="row wrap">${button('evaluate',t('Open CSV','Открыть CSV'),'open')}${!single?(legacyDemo?button('evaluate-demo',t('24 demo examples','24 примера демо'),'','ghost'):flowDemo?button('evaluate-demo',t('Demo test set','Демо-выборка'),'','ghost'):''):''}</div></details>`:''}
      ${target==='graph'&&list.length?button('goal',t('Train toward a graph goal','Обучить по цели графа'),'','ghost'):''}
      <p class="error" id="playError" role="alert"></p></section>
      <section class="result" id="results">${chatMode?`<h2>${t('Conversation','Диалог')}</h2><div class="chatlog group" id="chatlog">${replyMode?model.replies.map(c=>`<div>${esc(c.q)}</div><p>${esc(c.text)}<br><small>${esc(c.class)} · ${c.elapsed_ms.toFixed(2)} ${t('ms','мс')} · ${num(c.result.active)} + ${num(c.generator_params)} ${t('active parameters','активных параметров')} · RAM ${bytes(c.rss)}</small></p>`).join(''):chat.map(c=>`<div>${esc(c.q)}</div><p>${esc(c.a)}<br><small>${esc(c.meta)}</small></p>`).join('')}</div>`:resultPanel(model)}</section>
      </div>`;
  }

  return {home, experts, settings, resultPanel, playground, architectureFamily, activationName, architectureDescription, architectureLayers, resourceEstimate, trainingDeviceName, trainingHint, trainingPicker, trainingInfo, trainingSummary, learningMetrics, learningHistory, visionControls, visionStatus};
}
