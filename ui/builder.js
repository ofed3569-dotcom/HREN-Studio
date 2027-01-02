// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

(() => {
  'use strict';
  const graphModel = typeof module !== 'undefined' && module.exports
    ? require('./graph-model.js')
    : window.HrenGraphModel;
  const { W, H, clamp, port, edgeKey, TEMPLATE_MINIMUMS, VARIANT_LIMIT, GraphModel, TopologyVariants, isNumericExpert } = graphModel;

  const glyphs = {
    input: '<path d="M4 12h14m-5-5 5 5-5 5M5 5H3v14h2"/>',
    output: '<path d="M3 12h13m-5-5 5 5-5 5M19 5h2v14h-2"/>',
    expert: '<rect x="6" y="6" width="12" height="12" rx="2"/><path d="M9 3v3m6-3v3m-6 12v3m6-3v3M3 9h3m-3 6h3m12-6h3m-3 6h3M10 10h4v4h-4z"/>',
    router: '<path d="M3 12h6m0 0 7-7m-7 7 7 7m-5-14h5v5m-5 9h5v-5"/>',
    memory: '<rect x="4" y="4" width="16" height="16" rx="3"/><path d="M12 8v4l3 2M8 4V2m8 2V2M8 22v-2m8 2v-2"/>',
    aggregate: '<path d="M3 5h3l8 7m-11 0h11m-11 7h3l8-7m0 0h7m-4-4 4 4-4 4"/>',
    plus: '<path d="M12 5v14M5 12h14"/>',
    minus: '<path d="M5 12h14"/>',
    chevron: '<path d="m7 10 5 5 5-5"/>',
    layers: '<path d="m3 8 9-5 9 5-9 5zM3 12l9 5 9-5M3 16l9 5 9-5"/>',
    templates: '<rect x="3" y="3" width="7" height="7" rx="1"/><rect x="14" y="3" width="7" height="7" rx="1"/><rect x="3" y="14" width="7" height="7" rx="1"/><rect x="14" y="14" width="7" height="7" rx="1"/>',
    connect: '<path d="m10 13 4-4m-6-2 2-2a4 4 0 0 1 6 6l-2 2m2 4-2 2a4 4 0 0 1-6-6l2-2"/>',
    arrange: '<rect x="3" y="9" width="5" height="6" rx="1"/><rect x="16" y="3" width="5" height="6" rx="1"/><rect x="16" y="15" width="5" height="6" rx="1"/><path d="M8 12h4V6h4m-4 6v6h4"/>',
    undo: '<path d="M9 5 4 10l5 5M4 10h10a5 5 0 0 1 0 10h-3"/>',
    redo: '<path d="m15 5 5 5-5 5m5-5H10a5 5 0 0 0 0 10h3"/>',
    fit: '<path d="M9 3H3v6m12-6h6v6M3 15v6h6m12-6v6h-6"/><rect x="8" y="8" width="8" height="8" rx="1"/>',
    play: '<path d="m9 5 11 7-11 7z" fill="currentColor" stroke="none"/>',
    trash: '<path d="M4 7h16M9 7V4h6v3m-9 0 1 14h10l1-14M10 11v6m4-6v6"/>',
    check: '<path d="m5 12 4 4L19 6"/>',
    info: '<circle cx="12" cy="12" r="9"/><path d="M12 11v5m0-8v.3"/>',
    close: '<path d="m6 6 12 12M18 6 6 18"/>',
    panel: '<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M14 4v16"/>',
    alert: '<path d="m12 4 9 16H3zM12 10v4m0 3v.2"/>',
    graph: '<rect x="2" y="9" width="5" height="6" rx="1"/><rect x="10" y="2" width="5" height="6" rx="1"/><rect x="10" y="16" width="5" height="6" rx="1"/><rect x="18" y="9" width="5" height="6" rx="1"/><path d="M7 12h1V5h2m-2 7v7h2M15 5h1v7h2m-2 0v7h-1"/>'
  };
  const icon = name => `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${glyphs[name] || ''}</svg>`;

  function mountBuilder(root, api) {
    const { tr, escape: esc, project } = api;
    const experts = project.experts || [];
    const model = new GraphModel(project.graph || { nodes: [], edges: [] }, experts, project.mixture ?? null);
    const variants = new TopologyVariants(project.variants || [], api.saveVariant, api.removeVariant);
    let mixtureBusy = false;
    let active = new Set(api.active || []);
    let selected = null, edgeSelected = null, drag = null, openMenu = null;
    let camera = { x: 0, y: 0, scale: 1 };
    let disposed = false, checkVersion = 0, checkTimer, status = 'checking', validationMessage = '';
    const findNode = id => model.findNode(id);
    const findExpert = id => experts.find(e => e.id === id);
    const t = (en, ru) => esc(tr(en, ru));
    const kindNames = {
      input: tr('Input', 'Вход'), expert: tr('Expert', 'Эксперт'), router: tr('Router', 'Маршрутизатор'),
      aggregate: tr('Aggregate', 'Агрегатор'), output: tr('Output', 'Выход'), memory: tr('Memory', 'Память')
    };
    const templates = [
      ['single', tr('Single expert', 'Один эксперт'), tr('Input → expert → output', 'Вход → эксперт → выход')],
      ['sequential', tr('Sequential', 'Последовательно'), tr('Refine previous predictions', 'Уточнение предыдущих прогнозов')],
      ['parallel', tr('Parallel ensemble', 'Параллельный ансамбль'), tr('Combine independent predictions', 'Объединение независимых прогнозов')],
      ['routed', tr('Routed', 'С маршрутизацией'), tr('Choose between two experts by keyword', 'Выбор из двух экспертов по ключевому слову')],
      ['hierarchical', tr('Hierarchical', 'Иерархический'), tr('Combine through nested aggregates', 'Объединение через вложенные агрегаторы')],
      ['flow', tr('HREN flow', 'Поток HREN'), tr('Compose text and named signals', 'Свяжите текст и именованные сигналы')]
    ].map(([name, title, description]) => [name, title, description, TEMPLATE_MINIMUMS[name]]);
    function tool(action, glyph, en, ru, label = false) {
      const title = t(en, ru);
      return `<button type="button" class="ghost hb-tool ${label ? 'hb-labeled' : 'hb-icon-only'}" data-hb-action="${action}" title="${title}" aria-label="${title}">${icon(glyph)}${label ? `<span>${title}</span>` : ''}</button>`;
    }
    root.innerHTML = `<section class="hb hb-inspector-hidden" aria-label="${t('Graph editor', 'Редактор графа')}">
      <div class="hb-toolbar"><div class="hb-tools">
        <button type="button" class="ghost hb-tool hb-add" data-hb-action="add-menu" aria-expanded="false">${icon('plus')}<span>${t('Add node', 'Добавить узел')}</span>${icon('chevron')}</button>
        <button type="button" class="ghost hb-tool hb-labeled" data-hb-action="templates" aria-expanded="false" title="${t('Templates', 'Шаблоны')}">${icon('templates')}<span>${t('Templates', 'Шаблоны')}</span>${icon('chevron')}</button>
        <button type="button" class="ghost hb-tool hb-labeled" data-hb-action="variants" aria-expanded="false" title="${t('Topology variants', 'Варианты топологии')}" aria-label="${t('Topology variants', 'Варианты топологии')}">${icon('layers')}<span>${t('Variants', 'Варианты')}</span>${icon('chevron')}</button>
        <span class="hb-divider"></span>
        ${tool('auto', 'connect', 'Auto Connect', 'Автосвязи', true)}
        ${tool('arrange', 'arrange', 'Auto arrange', 'Выровнять', true)}
        <span class="hb-divider"></span>
        ${tool('undo', 'undo', 'Undo (Ctrl+Z)', 'Отменить (Ctrl+Z)')}
        ${tool('redo', 'redo', 'Redo (Ctrl+Y)', 'Повторить (Ctrl+Y)')}
      </div><div class="hb-tools hb-end">
        ${tool('inspector', 'panel', 'Toggle properties', 'Панель свойств')}
        <button type="button" class="primary hb-tool hb-run" data-hb-action="run">${icon('play')}<span>${t('Test graph', 'Проверить граф')}</span></button>
      </div><div class="hb-menu-layer"></div></div>
      <div class="hb-workspace">
        <div class="hb-stage" tabindex="0" aria-label="${t('Graph canvas', 'Полотно графа')}">
          <div class="hb-world"><svg class="hb-wires" aria-label="${t('Connections', 'Связи')}"></svg><div class="hb-nodes"></div></div>
          <div class="hb-empty"></div>
          <div class="hb-canvas-top"><span class="hb-canvas-tag"><i></i><span class="hb-graph-type"></span></span><span class="hb-count"></span><label class="hb-rounds-control" hidden>${t('Rounds', 'Раунды')}<select data-hb-rounds aria-label="${t('Execution rounds', 'Число раундов')}">${Array.from({length:16},(_,i)=>`<option value="${i+1}">${i+1}</option>`).join('')}</select></label><label class="hb-reply-control" hidden title="${t('Limit per reply expert, from 1 to 64 tokens','Предел для каждого эксперта-генератора: от 1 до 64 токенов')}">${t('Reply tokens','Токены ответа')}<input type="number" min="1" max="64" step="1" data-hb-reply-tokens aria-label="${t('Maximum reply tokens','Предел токенов ответа')}"></label></div>
          <div class="hb-zoom">${tool('zoom-out', 'minus', 'Zoom out', 'Уменьшить')}<button type="button" class="ghost hb-zoom-value" data-hb-action="zoom-reset" title="${t('Reset zoom', 'Сбросить масштаб')}">100%</button>${tool('zoom-in', 'plus', 'Zoom in', 'Увеличить')}<span class="hb-divider"></span>${tool('fit', 'fit', 'Fit to view', 'Вписать граф')}</div>
          <div class="hb-pan-hint">${t('Drag to pan · Wheel to zoom', 'Перетаскивание · Масштаб колёсиком')}</div>
        </div><aside class="hb-inspector" aria-label="${t('Node properties', 'Свойства узлов')}"><div class="hb-inspector-content"></div></aside>
      </div><div class="hb-footer"><div class="hb-validation" role="status" aria-live="polite"></div><span class="hb-footer-count"></span></div>
    </section>`;
    const app = root.querySelector('.hb'), stage = app.querySelector('.hb-stage'), world = app.querySelector('.hb-world');
    const wires = app.querySelector('.hb-wires'), nodes = app.querySelector('.hb-nodes');
    const inspector = app.querySelector('.hb-inspector-content'), menuLayer = app.querySelector('.hb-menu-layer');
    const empty = app.querySelector('.hb-empty');
    const button = action => app.querySelector(`button[data-hb-action="${action}"]`);

    function updateCamera() {
      world.style.transform = `translate(${camera.x}px,${camera.y}px) scale(${camera.scale})`;
      stage.style.setProperty('--hb-grid', `${Math.max(20 * camera.scale, 8)}px`);
      stage.style.setProperty('--hb-grid-x', `${camera.x}px`);
      stage.style.setProperty('--hb-grid-y', `${camera.y}px`);
      button('zoom-reset').textContent = `${Math.round(camera.scale * 100)}%`;
    }
    function fit() {
      const width = stage.clientWidth, height = stage.clientHeight;
      if (!width || !height) return;
      const bounds = model.bounds();
      if (!bounds) camera = { x: width / 2, y: height / 2, scale: 1 };
      else {
        const { left, right, top, bottom } = bounds;
        const scale = clamp(Math.min((width - 72) / (right - left), (height - 92) / (bottom - top), 1.32), 0.1, 2.5);
        camera = { scale, x: (width - (left + right) * scale) / 2, y: (height - (top + bottom) * scale) / 2 };
      }
      updateCamera();
    }
    function zoom(factor, x = stage.clientWidth / 2, y = stage.clientHeight / 2) {
      const scale = clamp(camera.scale * factor, 0.1, 2.5), ratio = scale / camera.scale;
      camera = { scale, x: x - (x - camera.x) * ratio, y: y - (y - camera.y) * ratio };
      updateCamera();
    }
    function at(clientX, clientY) {
      const r = stage.getBoundingClientRect();
      return { x: (clientX - r.left - camera.x) / camera.scale, y: (clientY - r.top - camera.y) / camera.scale };
    }
    function anchor(node, dir, p = 0) {
      return { x: node.x + (dir === 'out' ? W : 0), y: node.y + (node.kind === 'router' && dir === 'out' ? (p === 0 ? 27 : 57) : H / 2) };
    }
    function pathBetween(a, b) {
      const bend = Math.max(38, Math.min(150, Math.abs(b.x - a.x) * 0.48 + Math.abs(b.y - a.y) * 0.12));
      return `M ${a.x} ${a.y} C ${a.x + bend} ${a.y}, ${b.x - bend} ${b.y}, ${b.x} ${b.y}`;
    }
    function renderEdges() {
      wires.innerHTML = (model.flow ? '<defs><marker id="hb-arrow" viewBox="0 0 10 10" refX="10" refY="5" markerWidth="5" markerHeight="5" orient="auto"><path d="M0 0L10 5 0 10z" class="hb-arrow-tip"/></marker></defs>' : '') + model.graph.edges.map(e => {
        const from = findNode(e.from), to = findNode(e.to);
        if (!from || !to) return '';
        const d = pathBetween(anchor(from, 'out', port(e)), anchor(to, 'in'));
        const classes = ['hb-wire', edgeKey(e) === edgeSelected ? 'hb-wire-selected' : '', active.has(e.from) && active.has(e.to) ? 'hb-wire-active' : '', from.kind === 'router' && port(e) === 1 ? 'hb-wire-else' : '', to.kind === 'memory' ? 'hb-wire-delay' : '', model.flow ? 'hb-wire-flow' : ''].join(' ');
        return `<g class="${classes}" data-hb-edge="${edgeKey(e)}"><path class="hb-wire-line" d="${d}"/><path class="hb-wire-hit" d="${d}"/></g>`;
      }).join('');
      if (drag?.type === 'link') {
        const start = anchor(findNode(drag.id), drag.dir, drag.port);
        const d = drag.dir === 'out' ? pathBetween(start, drag.point) : pathBetween(drag.point, start);
        wires.insertAdjacentHTML('beforeend', `<path class="hb-wire-preview" d="${d}"/>`);
      }
    }
    function revealProperties() {
      if (app.classList.contains('hb-inspector-hidden')) {
        app.classList.remove('hb-inspector-hidden');
        requestAnimationFrame(() => { if (!disposed) fit(); });
      }
    }
    function nodeSub(node) {
      if (node.kind === 'expert') {
        const expert = findExpert(node.expert);
        return Number(expert?.params || 0).toLocaleString() + tr(' params',' парам.');
      }
      if (node.kind === 'input') return model.flow ? tr('Text / signals', 'Текст / сигналы') : tr('Text input', 'Входной текст');
      if (node.kind === 'output') return model.flow ? tr('Output channels', 'Выходные каналы') : tr('Prediction', 'Прогноз');
      if (node.kind === 'memory') return tr('Previous round', 'Предыдущий раунд');
      if (node.mode === 'merge') return tr('Merge channels', 'Слияние каналов');
      if (node.kind === 'router') return node.keyword || tr('Set keyword', 'Задайте слово');
      if (node.mode === 'mixture') return tr('Dense mixture', 'Плотная смесь');
      return node.mode === 'vote' ? tr('Majority vote', 'Голосование') : tr('Mean score', 'Усреднение');
    }
    function nodeName(node) {
      return node.kind === 'expert' ? findExpert(node.expert)?.name || tr('Missing expert', 'Эксперт не найден') : kindNames[node.kind] || node.kind;
    }
    function portMarkup(node, dir, p = 0) {
      const connected = model.graph.edges.some(e => dir === 'in' ? e.to === node.id : e.from === node.id && port(e) === p);
      const name = dir === 'in' ? tr('Input port', 'Входной порт') : node.kind === 'router' ? (p === 0 ? tr('Match', 'Совпадение') : tr('Otherwise', 'Иначе')) : tr('Output port', 'Выходной порт');
      return `<button type="button" tabindex="-1" data-hb-port="${dir}" data-hb-p="${p}" data-hb-id="${node.id}" class="hb-port hb-port-${dir} ${connected ? 'hb-port-connected' : ''} ${node.kind === 'router' && dir === 'out' ? `hb-port-branch-${p}` : ''}" title="${esc(name)}" aria-label="${esc(name)}"></button>`;
    }
    function renderNodes() {
      nodes.innerHTML = model.graph.nodes.map(node => {
        const isSelected = selected === node.id, isActive = active.has(node.id);
        const title = esc(nodeName(node)), subtitle = esc(nodeSub(node));
        return `<article data-hb-node="${node.id}" class="hb-node hb-node-${node.kind} ${isSelected ? 'hb-node-selected' : ''} ${isActive ? 'hb-node-active' : ''}" style="left:${node.x}px;top:${node.y}px" role="button" tabindex="0" aria-label="${title}" aria-pressed="${isSelected}">
          <div class="hb-node-main"><div class="hb-node-icon">${icon(node.kind)}</div><div class="hb-node-text"><div class="hb-node-name" title="${title}">${title}</div><div class="hb-node-sub" title="${subtitle}">${subtitle}</div></div></div>
          <div class="hb-node-foot"><span>${node.kind==='expert'? (findExpert(node.expert)?.remaining ? t('Paused','Пауза') : t('Trained','Обучен')) : (model.graph.edges.some(e=>e.from===node.id||e.to===node.id)?t('Connected','Подключён'):t('Unconnected','Нет связи'))}</span>${isActive ? `<span class="hb-node-ran">${icon('check')}${t('Active', 'Активен')}</span>` : ''}</div>
          ${node.kind === 'input' ? '' : portMarkup(node, 'in')}${node.kind === 'output' ? '' : portMarkup(node, 'out')}
          ${node.kind === 'router' ? `${portMarkup(node, 'out', 1)}<span class="hb-branch-label hb-branch-match">${t('Yes', 'Да')}</span><span class="hb-branch-label hb-branch-else">${t('No', 'Нет')}</span>` : ''}
        </article>`;
      }).join('');
    }
    function renderEmpty() {
      empty.hidden = model.graph.nodes.length > 0;
      if (!empty.hidden) empty.innerHTML = `<div class="hb-empty-icon">${icon('graph')}</div><h2>${t('Build your first graph', 'Соберите первый граф')}</h2><p>${t('Connect the input, expert models and output. Start from a template or add nodes yourself.', 'Соедините вход, модели экспертов и выход. Выберите шаблон или добавьте узлы вручную.')}</p><button type="button" class="ghost hb-tool hb-empty-action" data-hb-action="templates">${icon('templates')}${t('Choose template', 'Выбрать шаблон')}</button>`;
    }
    function propertyHeading(glyph, name, sub) {
      return `<div class="hb-inspect-hero"><div class="hb-prop-icon hb-kind-${glyph}">${icon(glyph)}</div><div><h3 title="${esc(name)}">${esc(name)}</h3><span>${esc(sub)}</span></div></div>`;
    }
    function propertyRow(name, value) { return `<div class="hb-detail"><span>${esc(name)}</span><strong>${esc(String(value))}</strong></div>`; }
    function propertyFields(name, values, fallback='—') {
      if(values.length<=12)return propertyRow(name,values.join(', ')||fallback);
      return `<details class="hb-field-list"><summary>${esc(name)} · ${values.length}</summary><small>${esc(values.join(', '))}</small></details>`;
    }
    function renderInspector() {
      const node = findNode(selected), edge = model.findEdge(edgeSelected);
      const heading = `<div class="hb-inspector-head"><strong>${t('Properties', 'Свойства')}</strong>${tool('inspector', 'close', 'Hide properties', 'Скрыть свойства')}</div>`;
      if (edge) {
        const from = findNode(edge.from), to = findNode(edge.to);
        inspector.innerHTML = `${heading}${propertyHeading('connect', tr('Connection', 'Связь'), tr('Graph edge', 'Ребро графа'))}<div class="hb-field-area">${propertyRow(tr('From', 'Из'), from ? nodeName(from) : edge.from)}${propertyRow(tr('To', 'В'), to ? nodeName(to) : edge.to)}${from?.kind === 'router' ? propertyRow(tr('Branch', 'Ветвь'), port(edge) === 0 ? tr('Match', 'Совпадение') : tr('Otherwise', 'Иначе')) : ''}<button class="ghost hb-delete" type="button" data-hb-action="delete">${icon('trash')}${t('Remove connection', 'Удалить связь')}</button></div>`;
        return;
      }
      if (!node) {
        inspector.innerHTML = `${heading}<div class="hb-inspector-overview"><div class="hb-overview-icon">${icon('graph')}</div><h3>${t('Graph overview', 'Обзор графа')}</h3><p>${t('Select a node or connection to edit its properties.', 'Выберите узел или связь, чтобы изменить свойства.')}</p><div class="hb-summary">${propertyRow(tr('Nodes', 'Узлы'), model.graph.nodes.length)}${propertyRow(tr('Experts', 'Эксперты'), model.graph.nodes.filter(n => n.kind === 'expert').length)}${propertyRow(tr('Connections', 'Связи'), model.graph.edges.length)}</div><div class="hb-help"><strong>${t('Editing the graph', 'Редактирование графа')}</strong><p>${t('Drag an output port to an input port to connect nodes. Select a connection and press Delete to remove it.', 'Перетащите выходной порт к входному, чтобы соединить узлы. Для удаления выберите связь и нажмите Delete.')}</p></div></div>`;
        return;
      }
      const descriptions = {
        input: model.flow ? tr('Receives text and named numerical inputs.', 'Принимает текст и именованные числовые входы.') : tr('Receives the text passed to the graph.', 'Принимает текст, поступающий на вход графа.'),
        expert: model.flow ? tr('Processes values received through its incoming connections.', 'Обрабатывает данные, полученные по входящим связям.') : tr('Produces a prediction from text or refines an upstream prediction.', 'Формирует прогноз по тексту или уточняет прогноз предыдущего узла.'),
        router: tr('Sends text to one of two branches depending on keyword match.', 'Направляет текст в одну из двух ветвей по совпадению с ключевым словом.'),
        aggregate: model.flow ? tr('Combines named channels from active incoming branches.', 'Объединяет именованные каналы активных входящих ветвей.') : tr('Combines predictions from active incoming branches.', 'Объединяет прогнозы активных входящих ветвей.'),
        output: model.flow ? tr('Returns the connected values and any generated text.', 'Возвращает подключённые значения и сгенерированный текст.') : tr('Returns the final prediction.', 'Возвращает итоговый прогноз.'),
        memory: tr('Stores its numerical input for the next round. The first round starts from zero.', 'Хранит числовой вход для следующего раунда. Первый раунд начинается с нулевых значений.')
      };
      let fields = '';
      if (node.kind === 'expert') {
        const expert = findExpert(node.expert);
        fields = `<label class="hb-field">${t('Expert model', 'Модель эксперта')}<select data-hb-field="expert">${!expert ? `<option value="" disabled selected>${t('Choose expert', 'Выберите эксперта')}</option>` : ''}${experts.map(e => `<option value="${e.id}" ${node.expert === e.id ? 'selected' : ''} ${!model.expertAvailable(e.id, node.id) ? 'disabled' : ''}>${esc(e.name)}</option>`).join('')}</select></label>`;
        if (expert) {
          const inputs = isNumericExpert(expert) ? propertyFields(tr('Input fields', 'Входные поля'),expert.inputs||[]) : propertyRow(tr('Input fields', 'Входные поля'),tr('Text', 'Текст'));
          const outputs = expert.kind === 'reply' ? propertyRow(tr('Outputs', 'Выходные поля'),tr('Generated text', 'Сгенерированный текст')) : propertyFields(tr('Outputs', 'Выходные поля'),expert.labels||[]);
          fields += `<div class="hb-summary">${propertyRow(tr('Type', 'Тип'), api.kindName(expert.kind))}${propertyRow(tr('Architecture', 'Архитектура'), api.architectureDescription ? api.architectureDescription(expert) : (expert.architecture?.layers || [expert.width || 32]).join(' → '))}${propertyRow(tr('Parameters', 'Параметры'), Number(expert.params || 0).toLocaleString())}${inputs}${outputs}${expert.kind === 'reply' ? propertyRow(tr('Vocabulary','Словарь'), (expert.labels || []).length) : ''}</div>`;
        }
      } else if (node.kind === 'router') {
        fields = `<label class="hb-field">${t('Keyword', 'Ключевое слово')}<input data-hb-field="keyword" value="${esc(node.keyword || '')}" placeholder="${t('Enter keyword', 'Введите слово')}"/></label><p class="hb-field-note">${t('Matches a substring without regard to case.', 'Ищет подстроку без учёта регистра.')}</p><div class="hb-branches"><div><i></i>${t('Keyword found', 'Есть совпадение')}</div><div><i></i>${t('Otherwise', 'Иначе')}</div></div>`;
      } else if (node.kind === 'aggregate') {
        const mixture = model.mixtureInfo(node.id);
        fields = `<label class="hb-field">${t('Aggregation mode', 'Режим агрегации')}<select data-hb-field="mode">
          <option value="mean" ${!['vote', 'mixture', 'merge'].includes(node.mode) ? 'selected' : ''}>${t('Mean score', 'Усреднение')}</option>
          <option value="vote" ${node.mode === 'vote' ? 'selected' : ''}>${t('Majority vote', 'Голосование')}</option>
          <option value="merge" ${node.mode === 'merge' ? 'selected' : ''}>${t('Merge named channels', 'Слияние каналов')}</option>
          ${mixture || node.mode === 'mixture' ? `<option value="mixture" ${node.mode === 'mixture' ? 'selected' : ''} ${!mixture?.trained ? 'disabled' : ''}>${t('Dense mixture', 'Плотная смесь')}</option>` : ''}
        </select></label>`;
        if (mixture) {
          fields += `<div class="hb-mixture-panel"><strong>${t('Joint training', 'Совместное обучение')}</strong>
            <p>${t('Train the experts and their gate jointly.', 'Обучите экспертов и их шлюз совместно.')}</p>
            ${mixture.trained ? `<div class="hb-mixture-metrics">${propertyRow(tr('Gate parameters', 'Параметры шлюза'), Number(mixture.params).toLocaleString())}${propertyRow(tr('Loss', 'Потери'), Number.isFinite(mixture.loss) ? mixture.loss.toPrecision(4) : '—')}</div>` : ''}
            <button type="button" class="ghost hb-mixture-train" data-hb-action="train-mixture" ${mixtureButtonDisabled() ? 'disabled' : ''}>${icon('expert')}<span>${mixtureBusy ? t('Training…', 'Обучение…') : mixture.trained ? t('Train again', 'Обучить повторно') : t('Train mixture', 'Обучить смесь')}</span></button>
          </div>`;
        }
        if (node.mode === 'mixture' && !mixture?.trained) {
          fields += `<p class="hb-mixture-warning">${t('No trained mixture matches this graph.', 'Для этого графа нет подходящей обученной смеси.')}</p>`;
        }
        if (model.flow) fields += `<div class="hb-summary">${propertyFields(tr('Output channels', 'Выходные каналы'), model.fieldsAt(node.id))}</div>`;
      } else if (node.kind === 'input' && model.flow) {
        fields = `<div class="hb-summary">${propertyFields(tr('Named inputs','Именованные входы'), model.inputFields())}</div>`;
      } else if (node.kind === 'memory' || (node.kind === 'output' && model.flow)) {
        fields = `<div class="hb-summary">${propertyFields(tr('Numerical channels','Числовые каналы'), model.fieldsAt(node.id))}${node.kind === 'memory' ? propertyRow(tr('Delay','Задержка'), tr('1 round','1 раунд')) : ''}</div>`;
      }
      if(node.kind==='output'&&typeof api.trainGoal==='function')
        fields+=`<button type="button" class="ghost" data-hb-action="train-goal">${t('Train toward a goal','Обучить по цели')}</button>`;
      inspector.innerHTML = `${heading}${propertyHeading(node.kind, nodeName(node), node.kind === 'expert' ? kindNames[node.kind] : '')}<div class="hb-field-area"><p class="hb-node-description">${esc(descriptions[node.kind] || '')}</p>${fields}<div class="hb-inspect-links">${propertyRow(tr('Inputs', 'Входы'), model.graph.edges.filter(e => e.to === node.id).length)}${propertyRow(tr('Outputs', 'Выходы'), model.graph.edges.filter(e => e.from === node.id).length)}</div><button class="ghost hb-delete" type="button" data-hb-action="delete">${icon('trash')}${t('Remove node', 'Удалить узел')}</button></div>`;
    }
    function updateCounts() {
      app.querySelector('.hb-graph-type').textContent = model.flow ? tr('HREN flow', 'Поток HREN') : tr('Graph', 'Граф');
      const rounds = app.querySelector('.hb-rounds-control');
      rounds.hidden = !model.hasMemory;
      rounds.querySelector('select').value = String(model.rounds);
      const reply = app.querySelector('.hb-reply-control');
      reply.hidden = !model.hasReply;
      reply.querySelector('input').value = String(model.replyTokens);
      app.querySelector('.hb-count').textContent = `${model.graph.nodes.length} ${tr('nodes', 'узл.')} · ${model.graph.edges.length} ${tr('links', 'св.')}`;
      app.querySelector('.hb-footer-count').textContent = `${experts.length} ${tr('experts available', 'доступных экспертов')}`;
      button('undo').disabled = !model.canUndo; button('redo').disabled = !model.canRedo;
      button('arrange').disabled = model.graph.nodes.length < 2; button('auto').disabled = experts.length === 0;
    }
    function mixtureButtonDisabled() {
      return mixtureBusy || status !== 'ready' || typeof api.trainMixture !== 'function';
    }
    function updateMixtureButton() {
      const control = button('train-mixture');
      if (!control) return;
      control.disabled = mixtureButtonDisabled();
      control.querySelector('span').textContent = mixtureBusy ? tr('Training…', 'Обучение…') :
        model.mixtureInfo(selected)?.trained ? tr('Train again', 'Обучить повторно') : tr('Train mixture', 'Обучить смесь');
    }
    async function trainMixture() {
      if (!model.mixtureInfo(selected) || mixtureButtonDisabled()) return false;
      mixtureBusy = true; updateMixtureButton();
      try {
        await api.trainMixture();
        return true;
      } catch (error) {
        if (!disposed) api.notify(error?.message || String(error));
        return false;
      } finally {
        mixtureBusy = false;
        if (!disposed) updateMixtureButton();
      }
    }
    function updateStatus() {
      const el = app.querySelector('.hb-validation');
      const message = status === 'ready' ? tr('Graph ready to test', 'Граф готов к проверке') : status === 'checking' ? tr('Checking graph…', 'Проверка графа…') : validationMessage;
      el.className = `hb-validation hb-${status}`;
      el.innerHTML = `${icon(status === 'ready' ? 'check' : status === 'checking' ? 'info' : 'alert')}<span>${esc(message)}</span>`;
      el.title = message; const run = button('run');
      run.disabled = status !== 'ready'; run.title = status === 'ready' ? tr('Open Playground with this graph', 'Открыть граф для тестирования') : message;
      updateMixtureButton();
      updateVariantControls();
    }
    function refresh() { renderNodes(); renderEdges(); renderInspector(); renderEmpty(); updateCounts(); updateStatus(); }
    function scheduleValidation() {
      clearTimeout(checkTimer);
      const version = ++checkVersion;
      status = 'checking'; updateStatus();
      checkTimer = setTimeout(async () => {
        try {
          const issue = await api.validate(model.snapshot());
          if (disposed || version !== checkVersion) return;
          validationMessage = issue || '';
        } catch (error) {
          if (disposed || version !== checkVersion) return;
          validationMessage = error?.message || tr('Could not validate graph', 'Не удалось проверить граф');
        }
        status = validationMessage ? 'invalid' : 'ready'; updateStatus();
      }, 120);
    }
    function publish(keepInspector = false) {
      active = new Set();
      api.change(model.snapshot());
      if (keepInspector) { renderNodes(); renderEdges(); updateCounts(); }
      else refresh();
      scheduleValidation();
    }
    function chooseNode(id) { selected = id; edgeSelected = null; syncSelection(); }
    function chooseEdge(key) { revealProperties(); edgeSelected = key; selected = null; syncSelection(); }
    function syncSelection() {
      for (const el of nodes.querySelectorAll('.hb-node')) {
        const chosen = +el.dataset.hbNode === selected;
        el.classList.toggle('hb-node-selected', chosen); el.setAttribute('aria-pressed', String(chosen));
      }
      renderEdges(); renderInspector();
    }
    function closeMenu() {
      if (openMenu) button(openMenu)?.setAttribute('aria-expanded', 'false');
      openMenu = null; menuLayer.replaceChildren();
    }
    function menuPosition(menu, anchorButton) {
      const toolbar = app.querySelector('.hb-toolbar').getBoundingClientRect(), anchor = anchorButton.getBoundingClientRect();
      menu.style.left = `${Math.max(4, Math.min(toolbar.width - menu.offsetWidth - 4, anchor.left - toolbar.left))}px`;
      menu.style.top = `${anchor.bottom - toolbar.top + 6}px`;
      menu.style.maxHeight = `${Math.max(120, app.clientHeight - (anchor.bottom - toolbar.top) - 48)}px`;
    }
    function openPopover(type) {
      if (openMenu === type) { closeMenu(); return; }
      closeMenu(); openMenu = type;
      const trigger = button(type);
      trigger.setAttribute('aria-expanded', 'true');
      let items = '';
      if (type === 'templates') {
        items = `<div class="hb-menu-title">${t('Graph templates', 'Шаблоны графа')}</div>${templates.map(([name, title, description, min]) => `<button type="button" class="hb-menu-item" data-hb-template="${name}" ${!model.template(name) ? 'disabled' : ''}><div class="hb-menu-icon">${icon(name === 'routed' ? 'router' : name === 'parallel' ? 'aggregate' : name === 'hierarchical' || name === 'flow' ? 'arrange' : 'connect')}</div><span><strong>${esc(title)}</strong><small>${esc(description)}${experts.length < min ? ` · ${t('Requires', 'Нужно экспертов')} ${min}` : ''}</small></span></button>`).join('')}`;
      } else if (type === 'variants') {
        items = `<div class="hb-menu-title hb-variant-title"><span>${t('Topology variants', 'Варианты топологии')}</span><span class="hb-variant-count"></span></div>
          <p class="hb-variant-note">${t('Variants share the same expert weights.', 'Варианты используют общие веса экспертов.')}</p>
          <form class="hb-variant-form" data-hb-variant-form>
            <label for="hb-variant-name">${t('Variant name', 'Название варианта')}</label>
            <div class="hb-variant-form-row"><input id="hb-variant-name" data-hb-variant-name autocomplete="off" placeholder="${t('e.g. Parallel', 'Например, Ансамбль')}"/><button class="ghost hb-variant-save" type="submit">${t('Save', 'Сохранить')}</button></div>
            <div class="hb-variant-hint" aria-live="polite"></div>
          </form><div class="hb-variant-list"></div>`;
      } else {
        items = `<div class="hb-menu-title">${t('Structure', 'Структура')}</div><div class="hb-menu-grid">${['input', 'output', 'router', 'aggregate', 'memory'].map(kind => `<button type="button" class="hb-menu-item" data-hb-kind="${kind}" ${model.addNodeIssue(kind) ? 'disabled' : ''}><div class="hb-menu-icon">${icon(kind)}</div><strong>${esc(kindNames[kind])}</strong></button>`).join('')}</div><div class="hb-menu-title">${t('Expert models', 'Модели экспертов')}</div>${experts.map(expert => `<button type="button" class="hb-menu-item" data-hb-expert="${expert.id}" ${model.addNodeIssue('expert', expert.id) ? 'disabled' : ''}><div class="hb-menu-icon">${icon('expert')}</div><span><strong>${esc(expert.name)}</strong><small>${esc(api.kindName(expert.kind))}${!model.expertAvailable(expert.id) ? ` · ${t('on canvas', 'на графе')}` : ''}</small></span></button>`).join('')}<button class="hb-menu-item hb-create-expert" type="button" data-hb-action="new-expert">${icon('plus')}<strong>${t('Create expert', 'Создать эксперта')}</strong></button>`;
      }
      menuLayer.innerHTML = `<div class="hb-menu" ${type === 'variants' ? `role="dialog" aria-label="${t('Topology variants', 'Варианты топологии')}"` : 'role="menu"'}>${items}</div>`;
      menuPosition(menuLayer.firstElementChild, trigger);
      if (type === 'variants') {
        renderVariantList();
        updateVariantControls();
        menuLayer.querySelector('[data-hb-variant-name]').focus({ preventScroll: true });
      }
    }
    function renderVariantList() {
      const list = menuLayer.querySelector('.hb-variant-list');
      if (!list) return;
      const focused = document.activeElement;
      const focusInList = list.contains(focused);
      const oldName = focusInList ? focused.dataset.hbRemoveVariant ?? focused.dataset.hbLoadVariant : null;
      const removeFocus = focusInList && focused.hasAttribute('data-hb-remove-variant');
      list.innerHTML = variants.entries.map(({ name, graph }) => `<div class="hb-variant-row">
        <button type="button" class="hb-menu-item" data-hb-load-variant="${esc(name)}" title="${t('Load variant', 'Загрузить вариант')}"><div class="hb-menu-icon">${icon('graph')}</div><span><strong>${esc(name)}</strong><small>${graph.nodes.filter(n => n.kind === 'expert').length} ${t('experts', 'эксперт(а)')} · ${graph.edges.length} ${t('links', 'св.')}</small></span></button>
        <button type="button" class="ghost hb-variant-remove" data-hb-remove-variant="${esc(name)}" title="${t('Remove variant', 'Удалить вариант')}" aria-label="${t('Remove variant', 'Удалить вариант')}: ${esc(name)}">${icon('trash')}</button>
      </div>`).join('') || `<div class="hb-variant-empty">${t('No saved variants yet.', 'Сохранённых вариантов пока нет.')}</div>`;
      menuLayer.querySelector('.hb-variant-count').textContent = `${variants.entries.length}/${VARIANT_LIMIT}`;
      if (focusInList) {
        const selector = removeFocus ? '[data-hb-remove-variant]' : '[data-hb-load-variant]';
        const matching = [...list.querySelectorAll(selector)].find(el => (el.dataset.hbRemoveVariant ?? el.dataset.hbLoadVariant) === oldName);
        if (matching) matching.focus({ preventScroll: true });
        else (list.querySelector(selector) || menuLayer.querySelector('[data-hb-variant-name]')).focus();
      }
    }
    function updateVariantControls() {
      const input = menuLayer.querySelector('[data-hb-variant-name]');
      if (!input) return;
      const save = menuLayer.querySelector('.hb-variant-save');
      const issue = variants.saveIssue(input.value);
      save.disabled = Boolean(issue) || status !== 'ready';
      save.setAttribute('aria-disabled', String(variants.busy || save.disabled));
      save.textContent = variants.find(input.value.trim()) ? tr('Update', 'Обновить') : tr('Save', 'Сохранить');
      for (const control of menuLayer.querySelectorAll('[data-hb-load-variant],[data-hb-remove-variant]'))
        control.setAttribute('aria-disabled', String(variants.busy));
      const hint = menuLayer.querySelector('.hb-variant-hint');
      hint.textContent = ['variantLimit', 'variantUnavailable', 'variantNameInvalid'].includes(issue) ? issues[issue] :
        status === 'invalid' ? tr('Complete the graph before saving a variant.', 'Завершите граф перед сохранением варианта.') : '';
    }
    async function editVariants(operation, successMessage) {
      updateVariantControls();
      try {
        const { issue } = await operation;
        if (disposed) return false;
        if (issue) { api.notify(issues[issue]); return false; }
        renderVariantList();
        api.notify(successMessage);
        return true;
      } catch (error) {
        if (!disposed) api.notify(error?.message || String(error));
        return false;
      } finally {
        if (!disposed) updateVariantControls();
      }
    }
    function saveVariant(name) {
      return editVariants(variants.save(name, model.snapshot()), tr('Topology variant saved', 'Вариант топологии сохранён'));
    }
    function removeVariant(name) {
      return editVariants(variants.remove(name), tr('Topology variant removed', 'Вариант топологии удалён'));
    }
    function replaceTopology(graph) {
      selected = null; edgeSelected = null;
      if (model.replace(graph)) publish();
      else refresh();
      fit();
    }
    function loadVariant(name) {
      if (variants.busy) return false;
      const item = variants.find(name);
      if (!item) { api.notify(issues.variantMissing); return false; }
      closeMenu();
      replaceTopology(item.graph);
      stage.focus({ preventScroll: true });
      return true;
    }
    async function applyTemplate(name) {
      const replacement = model.template(name, tr('urgent', 'срочно'));
      closeMenu();
      if (!replacement) { api.notify(tr('Add more expert models first.', 'Сначала добавьте модели экспертов.')); return; }
      if (model.graph.nodes.length && !(await api.confirm(tr('Replace the current graph with this template?', 'Заменить текущий граф выбранным шаблоном?')))) return;
      if (disposed) return;
      replaceTopology(replacement);
    }
    function autoConnect() {
      if (!experts.length) return;
      selected = null; edgeSelected = null;
      if (model.autoConnect()) publish();
      else refresh();
      fit();
      api.notify(tr('Expert models connected', 'Модели экспертов соединены'));
    }
    function addNode(kind, expertId) {
      const rect = stage.getBoundingClientRect();
      const center = at(rect.left + stage.clientWidth / 2, rect.top + stage.clientHeight / 2);
      const result = model.addNode(kind, expertId, center, tr('urgent', 'срочно'));
      if (result.issue) { api.notify(issues[result.issue]); return; }
      if (!result.node) return;
      selected = result.node.id; edgeSelected = null;
      publish();
      const { x, y } = result.node;
      if (camera.x + (x + W) * camera.scale + 20 > stage.clientWidth ||
          camera.y + (y + H) * camera.scale + 20 > stage.clientHeight) fit();
    }
    function removeSelection() {
      if (selected !== null && model.removeNode(selected)) {
        selected = null; publish();
      } else if (edgeSelected !== null && model.removeEdge(edgeSelected)) {
        edgeSelected = null; publish();
      }
    }
    function stepHistory(backwards) {
      if (!model.stepHistory(backwards)) return;
      selected = findNode(selected)?.id ?? null;
      if (!model.findEdge(edgeSelected)) edgeSelected = null;
      publish();
    }
    function action(name) {
      switch (name) {
        case 'templates': case 'variants': case 'add-menu': openPopover(name); break;
        case 'train-mixture': void trainMixture(); break;
        case 'train-goal': if(status==='ready')api.trainGoal?.(); else api.notify?.(validationMessage||tr('Check the graph first.','Сначала проверьте граф.')); break;
        case 'new-expert': closeMenu(); api.add(); break;
        case 'auto': autoConnect(); break;
        case 'arrange': if (model.arrange()) publish(); fit(); break;
        case 'undo': stepHistory(true); break;
        case 'redo': stepHistory(false); break;
        case 'delete': removeSelection(); break;
        case 'fit': fit(); break;
        case 'zoom-out': zoom(1 / 1.2); break;
        case 'zoom-in': zoom(1.2); break;
        case 'zoom-reset': zoom(1 / camera.scale); break;
        case 'inspector': app.classList.toggle('hb-inspector-hidden'); requestAnimationFrame(() => { if (!disposed) fit(); }); break;
        case 'run': if (status === 'ready') api.run(); break;
      }
    }
    function onClick(event) {
      const target = event.target.closest('button');
      if (target?.disabled || target?.getAttribute('aria-disabled') === 'true') return;
      if (target?.dataset.hbAction) action(target.dataset.hbAction);
      else if (target?.dataset.hbTemplate) void applyTemplate(target.dataset.hbTemplate);
      else if (target?.dataset.hbLoadVariant !== undefined) loadVariant(target.dataset.hbLoadVariant);
      else if (target?.dataset.hbRemoveVariant !== undefined) void removeVariant(target.dataset.hbRemoveVariant);
      else if (target?.dataset.hbKind) { closeMenu(); addNode(target.dataset.hbKind); }
      else if (target?.dataset.hbExpert) { closeMenu(); addNode('expert', Number(target.dataset.hbExpert)); }
    }
    function onVariantInput(event) {
      if (event.target.matches('[data-hb-variant-name]')) updateVariantControls();
    }
    function onVariantSubmit(event) {
      if (!event.target.matches('[data-hb-variant-form]')) return;
      event.preventDefault();
      const input = event.target.querySelector('[data-hb-variant-name]');
      if (status === 'ready' && !variants.busy && !variants.saveIssue(input.value)) void saveVariant(input.value);
    }
    function outside(event) {
      if (openMenu && !menuLayer.contains(event.target) && !event.target.closest('[data-hb-action="templates"], [data-hb-action="variants"], [data-hb-action="add-menu"]')) closeMenu();
    }
    function onFieldChange(event) {
      if (event.target.hasAttribute('data-hb-reply-tokens')) {
        const { changed, issue } = model.setReplyTokens(Number(event.target.value));
        if (issue) { api.notify(issues[issue]); event.target.value = String(model.replyTokens); }
        else if (changed) publish();
        return;
      }
      if (event.target.hasAttribute('data-hb-rounds')) {
        const { changed, issue } = model.setRounds(Number(event.target.value));
        if (issue) { api.notify(issues[issue]); event.target.value = String(model.rounds); }
        else if (changed) publish();
        return;
      }
      const field = event.target.dataset.hbField, node = findNode(selected);
      if (!field || !node) return;
      const value = field === 'expert' ? Number(event.target.value) : event.target.value;
      const { changed, issue } = model.setNodeField(node.id, field, value);
      if (issue) {
        api.notify(issues[issue]);
        event.target.value = node[field] ?? '';
        return;
      }
      if (changed) publish(field === 'keyword');
    }
    function pointerDown(event) {
      if (drag || (event.button !== 0 && event.button !== 1)) return;
      if (event.target.closest('.hb-zoom, .hb-empty-action, .hb-rounds-control, .hb-reply-control')) return;
      closeMenu();
      if (document.activeElement?.matches('[data-hb-field="keyword"]')) document.activeElement.blur();
      const p = event.target.closest('[data-hb-port]'), node = event.target.closest('[data-hb-node]'), edge = event.target.closest('[data-hb-edge]');
      if (event.button === 0 && p) {
        const id = +p.dataset.hbId; chooseNode(id);
        drag = { type: 'link', id, dir: p.dataset.hbPort, port: +p.dataset.hbP, point: at(event.clientX, event.clientY), pointer: event.pointerId };
        stage.classList.add('hb-linking'); renderEdges();
      } else if (event.button === 0 && node) {
        const id = +node.dataset.hbNode; chooseNode(id);
        const n = findNode(id);
        if (!model.beginMove(id)) return;
        drag = { type: 'node', id, x: n.x, y: n.y, screenX: event.clientX, screenY: event.clientY, pointer: event.pointerId };
      } else if (event.button === 0 && edge) {
        chooseEdge(edge.dataset.hbEdge); stage.focus({ preventScroll: true }); event.preventDefault(); return;
      } else {
        chooseNode(null);
        drag = { type: 'pan', x: camera.x, y: camera.y, screenX: event.clientX, screenY: event.clientY, pointer: event.pointerId };
        stage.classList.add('hb-panning');
      }
      stage.focus({ preventScroll: true }); stage.setPointerCapture(event.pointerId); event.preventDefault();
    }
    function pointerMove(event) {
      if (!drag || drag.pointer !== event.pointerId) return;
      if (drag.type === 'pan') {
        camera.x = drag.x + event.clientX - drag.screenX; camera.y = drag.y + event.clientY - drag.screenY; updateCamera();
      } else if (drag.type === 'node') {
        const dx = event.clientX - drag.screenX, dy = event.clientY - drag.screenY;
        if (!drag.moved && Math.abs(dx) + Math.abs(dy) < 3) return;
        drag.moved = true;
        const n = model.previewMove(drag.x + dx / camera.scale, drag.y + dy / camera.scale);
        if (!n) return;
        const el = nodes.querySelector(`[data-hb-node="${n.id}"]`);
        el.style.left = `${n.x}px`; el.style.top = `${n.y}px`; renderEdges();
      } else if (drag.type === 'link') {
        drag.point = at(event.clientX, event.clientY); renderEdges();
        const target = document.elementFromPoint(event.clientX, event.clientY)?.closest('[data-hb-port]');
        for (const el of nodes.querySelectorAll('.hb-port-candidate')) el.classList.remove('hb-port-candidate');
        if (target && target.dataset.hbPort !== drag.dir) target.classList.add('hb-port-candidate');
      }
    }
    const issues = {
      self: tr('Connect two different nodes.', 'Соедините разные узлы.'),
      types: tr('These ports carry incompatible data.', 'Порты передают несовместимые данные.'),
      duplicate: tr('This connection already exists.', 'Такая связь уже существует.'),
      incoming: tr('This node already has an incoming connection.', 'У этого узла уже есть входящая связь.'),
      branch: tr('This router branch already has a connection.', 'Эта ветвь маршрутизатора уже соединена.'),
      limit: tr('The graph can contain up to 256 connections.', 'В графе может быть до 256 связей.'),
      cycle: tr('A cycle must pass through a memory node.', 'Цикл должен проходить через узел памяти.'),
      memory: tr('Connect a numeric expert directly to memory.', 'Подключите числового эксперта непосредственно к памяти.'),
      rounds: tr('Choose between 1 and 16 rounds.', 'Выберите от 1 до 16 раундов.'),
      replyTokens: tr('Choose a reply limit from 1 to 64 tokens.', 'Выберите предел ответа от 1 до 64 токенов.'),
      nodeLimit: tr('The graph can contain up to 96 nodes.', 'В графе может быть до 96 узлов.'),
      terminal: tr('This terminal is already on the canvas.', 'Такой узел уже есть на графе.'),
      expert: tr('The expert is unavailable or already on the canvas.', 'Эксперт недоступен или уже есть на графе.'),
      keyword: tr('The keyword is too long.', 'Слишком длинное ключевое слово.'),
      field: tr('Invalid property value.', 'Недопустимое значение свойства.'),
      position: tr('Invalid node position.', 'Недопустимое положение узла.'),
      mixture: tr('Train a matching mixture before selecting this mode.', 'Сначала обучите смесь для этого графа.'),
      variantName: tr('Enter a variant name.', 'Введите название варианта.'),
      variantNameInvalid: tr('Use up to 64 characters without control characters.', 'Название до 64 символов без управляющих знаков.'),
      variantLimit: tr('Six variants saved. Use an existing name to update.', 'Сохранено шесть вариантов. Введите существующее название для обновления.'),
      variantUnavailable: tr('Saving variants is unavailable.', 'Сохранение вариантов недоступно.'),
      variantBusy: tr('A variant operation is in progress.', 'Выполняется операция с вариантом.'),
      variantMissing: tr('This variant is no longer available.', 'Этот вариант больше недоступен.')
    };
    function finishLink(current, event) {
      const target = document.elementFromPoint(event.clientX, event.clientY)?.closest('[data-hb-port]');
      if (!target || target.dataset.hbPort === current.dir) return;
      const out = current.dir === 'out', from = out ? current.id : +target.dataset.hbId, to = out ? +target.dataset.hbId : current.id;
      const p = out ? current.port : +target.dataset.hbP;
      const { edge, issue } = model.connect(from, to, p);
      if (issue) { api.notify(issues[issue]); return; }
      if (!edge) return;
      selected = null; edgeSelected = edgeKey(edge);
      publish();
    }
    function pointerEnd(event) {
      if (!drag || drag.pointer !== event.pointerId) return;
      const current = drag; drag = null;
      stage.classList.remove('hb-panning', 'hb-linking');
      if (stage.hasPointerCapture(event.pointerId)) stage.releasePointerCapture(event.pointerId);
      for (const el of nodes.querySelectorAll('.hb-port-candidate')) el.classList.remove('hb-port-candidate');
      if (current.type === 'node' && !current.moved && event.type !== 'pointercancel') revealProperties();
      if (current.type === 'node') {
        if (event.type === 'pointercancel') {
          model.cancelMove();
          if (current.moved) refresh();
        } else if (model.finishMove()) publish();
      } else if (current.type === 'link') {
        if (event.type !== 'pointercancel') finishLink(current, event);
        renderEdges();
      }
    }
    function onWheel(event) {
      if (event.target.closest('.hb-rounds-control, .hb-reply-control')) return;
      event.preventDefault();
      const rect = stage.getBoundingClientRect();
      zoom(Math.exp(-clamp(event.deltaY, -150, 150) * 0.0025), event.clientX - rect.left, event.clientY - rect.top);
    }
    function onKey(event) {
      if (drag || document.querySelector('dialog[open]')) return;
      if (openMenu && event.key === 'Escape') {
        event.preventDefault();
        const trigger = button(openMenu);
        closeMenu(); trigger?.focus(); return;
      }
      if (openMenu === 'variants' && menuLayer.contains(event.target)) return;
      if (event.key === 'Enter' && event.target.matches?.('[data-hb-field="keyword"]')) {
        event.preventDefault(); event.target.blur(); return;
      }
      if (disposed || !root.isConnected || event.defaultPrevented || event.target.closest?.('input,textarea,select,[contenteditable="true"]')) return;
      if (event.key === 'Escape') { closeMenu(); chooseNode(null); return; }
      if (event.key === 'Delete' || event.key === 'Backspace') {
        if (selected !== null || edgeSelected !== null) { event.preventDefault(); removeSelection(); }
        return;
      }
      const key = event.code === 'KeyZ' ? 'z' : event.code === 'KeyY' ? 'y' : event.key.toLowerCase();
      if ((event.ctrlKey || event.metaKey) && key === 'z') { event.preventDefault(); stepHistory(!event.shiftKey); }
      else if ((event.ctrlKey || event.metaKey) && key === 'y') { event.preventDefault(); stepHistory(false); }
      else if ((key === 'enter' || key === ' ') && event.target.closest?.('[data-hb-node]')) { event.preventDefault(); chooseNode(+event.target.closest('[data-hb-node]').dataset.hbNode); revealProperties(); }
    }
    app.addEventListener('click', onClick); app.addEventListener('change', onFieldChange);
    app.addEventListener('input', onVariantInput); app.addEventListener('submit', onVariantSubmit);
    document.addEventListener('pointerdown', outside); document.addEventListener('keydown', onKey);
    stage.addEventListener('pointerdown', pointerDown); stage.addEventListener('pointermove', pointerMove);
    stage.addEventListener('pointerup', pointerEnd); stage.addEventListener('pointercancel', pointerEnd);
    stage.addEventListener('wheel', onWheel, { passive: false });
    let lastSize;
    const observer = new ResizeObserver(() => {
      if (disposed) return;
      const size = [stage.clientWidth, stage.clientHeight];
      if (lastSize?.[0] && lastSize[1] && Math.abs(lastSize[0]-size[0])<100 && Math.abs(lastSize[1]-size[1])<100) {
        camera.x += (size[0] - lastSize[0]) / 2; camera.y += (size[1] - lastSize[1]) / 2; updateCamera();
      } else fit();
      lastSize = size;
      if (openMenu) menuPosition(menuLayer.firstElementChild, button(openMenu));
    });
    observer.observe(stage); refresh(); fit(); scheduleValidation();
    api.onMount?.({action,addNode,chooseNode,chooseEdge,revealProperties,applyTemplate,saveVariant,removeVariant,loadVariant,trainMixture});
    return () => {
      disposed = true; clearTimeout(checkTimer); observer.disconnect();
      document.removeEventListener('pointerdown', outside); document.removeEventListener('keydown', onKey);
      app.removeEventListener('click', onClick); app.removeEventListener('change', onFieldChange);
      app.removeEventListener('input', onVariantInput); app.removeEventListener('submit', onVariantSubmit);
      stage.removeEventListener('pointerdown', pointerDown); stage.removeEventListener('pointermove', pointerMove);
      stage.removeEventListener('pointerup', pointerEnd); stage.removeEventListener('pointercancel', pointerEnd);
      stage.removeEventListener('wheel', onWheel);
    };
  }
  if (typeof window !== 'undefined') window.mountBuilder = mountBuilder;
  if (typeof module !== 'undefined') module.exports = graphModel;
})();
