// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

(() => {
  'use strict';
  const W = 170, H = 84, DX = 240, DY = 145;
  const copy = value => JSON.parse(JSON.stringify(value));
  const clamp = (n, min, max) => Math.min(max, Math.max(min, n));
  const port = e => e.port ?? 0;
  const edgeKey = e => `${e.from}-${e.to}-${port(e)}`;
  const nextId = graph => {
    const ids = new Set(graph.nodes.map(n => n.id));
    const next = Math.max(0, ...ids) + 1;
    if (next <= 0xffffffff) return next;
    let id = 1;
    while (ids.has(id)) id++;
    return id;
  };

  function buildTemplate(type, experts) {
    const graph = { nodes: [], edges: [] };
    const minimum = { single: 1, sequential: 2, parallel: 2, routed: 2, hierarchical: 3 }[type];
    if (!minimum || experts.length < minimum) return null;
    function add(kind, col, y, extra = {}) {
      const id = nextId(graph);
      graph.nodes.push({ id, kind, x: col * DX, y, ...extra });
      return id;
    }
    function link(from, to, p) { graph.edges.push(p === undefined ? { from, to } : { from, to, port: p }); }
    if (type === 'single' || type === 'sequential') {
      const chosen = type === 'single' ? experts.slice(0, 1) : experts;
      let prev = add('input', 0, 0);
      chosen.forEach((expert, i) => {
        const node = add('expert', i + 1, 0, { expert: expert.id });
        link(prev, node); prev = node;
      });
      link(prev, add('output', chosen.length + 1, 0));
    } else if (type === 'routed') {
      const input = add('input', 0, DY / 2);
      const router = add('router', 1, DY / 2, { keyword: 'urgent' });
      link(input, router);
      const first = add('expert', 2, 0, { expert: experts[0].id });
      const second = add('expert', 2, DY, { expert: experts[1].id });
      link(router, first, 0); link(router, second, 1);
      const combine = add('aggregate', 3, DY / 2, { mode: 'mean' });
      link(first, combine); link(second, combine);
      link(combine, add('output', 4, DY / 2));
    } else {
      const mid = (experts.length - 1) * DY / 2;
      const input = add('input', 0, mid);
      const leaves = experts.map((expert, i) => {
        const id = add('expert', 1, i * DY, { expert: expert.id });
        link(input, id); return id;
      });
      if (type === 'hierarchical') {
        const split = Math.max(2, Math.ceil(leaves.length / 2));
        const group = add('aggregate', 2, (split - 1) * DY / 2, { mode: 'mean' });
        leaves.slice(0, split).forEach(id => link(id, group));
        const final = add('aggregate', 3, mid, { mode: 'mean' });
        link(group, final); leaves.slice(split).forEach(id => link(id, final));
        link(final, add('output', 4, mid));
      } else {
        const combine = add('aggregate', 2, mid, { mode: 'mean' });
        leaves.forEach(id => link(id, combine));
        link(combine, add('output', 3, mid));
      }
    }
    return graph;
  }
  function arrangeGraph(graph) {
    const result = copy(graph);
    const depth = new Map(), degree = new Map(result.nodes.map(n => [n.id, 0]));
    const children = new Map(result.nodes.map(n => [n.id, []]));
    for (const e of result.edges) {
      if (!degree.has(e.from) || !degree.has(e.to)) continue;
      degree.set(e.to, degree.get(e.to) + 1); children.get(e.from).push(e.to);
    }
    const queue = result.nodes.filter(n => degree.get(n.id) === 0).map(n => n.id);
    for (const id of queue) {
      const level = depth.get(id) ?? 0;
      depth.set(id, level);
      for (const child of children.get(id)) {
        depth.set(child, Math.max(depth.get(child) ?? 0, level + 1));
        degree.set(child, degree.get(child) - 1);
        if (degree.get(child) === 0) queue.push(child);
      }
    }
    const columns = new Map();
    for (const n of result.nodes) {
      const level = depth.get(n.id) ?? 0;
      if (!columns.has(level)) columns.set(level, []);
      columns.get(level).push(n);
    }
    const maxRows = Math.max(1, ...[...columns.values()].map(col => col.length));
    for (const [level, nodes] of columns) {
      nodes.sort((a, b) => a.y - b.y || a.id - b.id);
      nodes.forEach((n, i) => { n.x = level * DX; n.y = (i + (maxRows - nodes.length) / 2) * DY; });
    }
    return result;
  }
  function connectionIssue(graph, fromId, toId, p = 0) {
    const from = graph.nodes.find(n => n.id === fromId), to = graph.nodes.find(n => n.id === toId);
    if (!from || !to || fromId === toId) return 'self';
    const raw = from.kind === 'input' || from.kind === 'router';
    const prediction = from.kind === 'expert' || from.kind === 'aggregate';
    if (!(raw && ['expert', 'router'].includes(to.kind)) &&
        !(prediction && ['expert', 'aggregate', 'output'].includes(to.kind))) return 'types';
    if (graph.edges.some(e => e.from === fromId && e.to === toId && port(e) === p)) return 'duplicate';
    if (to.kind !== 'aggregate' && graph.edges.some(e => e.to === toId)) return 'incoming';
    if (from.kind === 'router' && graph.edges.some(e => e.from === fromId && port(e) === p)) return 'branch';
    if (graph.edges.length >= 256) return 'limit';
    const seen = new Set([toId]), queue = [toId];
    for (const id of queue) {
      for (const e of graph.edges.filter(e => e.from === id)) {
        if (e.to === fromId) return 'cycle';
        if (!seen.has(e.to)) { seen.add(e.to); queue.push(e.to); }
      }
    }
    return null;
  }
  const glyphs = {
    input: '<path d="M4 12h14m-5-5 5 5-5 5M5 5H3v14h2"/>',
    output: '<path d="M3 12h13m-5-5 5 5-5 5M19 5h2v14h-2"/>',
    expert: '<rect x="6" y="6" width="12" height="12" rx="2"/><path d="M9 3v3m6-3v3m-6 12v3m6-3v3M3 9h3m-3 6h3m12-6h3m-3 6h3M10 10h4v4h-4z"/>',
    router: '<path d="M3 12h6m0 0 7-7m-7 7 7 7m-5-14h5v5m-5 9h5v-5"/>',
    aggregate: '<path d="M3 5h3l8 7m-11 0h11m-11 7h3l8-7m0 0h7m-4-4 4 4-4 4"/>',
    plus: '<path d="M12 5v14M5 12h14"/>',
    minus: '<path d="M5 12h14"/>',
    chevron: '<path d="m7 10 5 5 5-5"/>',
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
    let graph = copy(project.graph || { nodes: [], edges: [] });
    const experts = project.experts || [];
    let active = new Set(api.active || []);
    let selected = null, edgeSelected = null, drag = null, openMenu = null;
    let camera = { x: 0, y: 0, scale: 1 };
    let disposed = false, checkVersion = 0, checkTimer, status = 'checking', validationMessage = '';
    const history = [], future = [];
    const findNode = id => graph.nodes.find(n => n.id === id);
    const findExpert = id => experts.find(e => e.id === id);
    const t = (en, ru) => esc(tr(en, ru));
    const kindNames = {
      input: tr('Input', 'Вход'), expert: tr('Expert', 'Эксперт'), router: tr('Router', 'Маршрутизатор'),
      aggregate: tr('Aggregate', 'Агрегатор'), output: tr('Output', 'Выход')
    };
    const templates = [
      ['single', tr('Single expert', 'Один эксперт'), tr('Input → expert → output', 'Вход → эксперт → выход'), 1],
      ['sequential', tr('Sequential', 'Последовательно'), tr('Refine previous predictions', 'Уточнение предыдущих прогнозов'), 2],
      ['parallel', tr('Parallel ensemble', 'Параллельный ансамбль'), tr('Combine independent predictions', 'Объединение независимых прогнозов'), 2],
      ['routed', tr('Routed', 'С маршрутизацией'), tr('Choose between two experts by keyword', 'Выбор из двух экспертов по ключевому слову'), 2],
      ['hierarchical', tr('Hierarchical', 'Иерархический'), tr('Combine through nested aggregates', 'Объединение через вложенные агрегаторы'), 3]
    ];
    function tool(action, glyph, en, ru, label = false) {
      const title = t(en, ru);
      return `<button type="button" class="ghost hb-tool ${label ? 'hb-labeled' : 'hb-icon-only'}" data-hb-action="${action}" title="${title}" aria-label="${title}">${icon(glyph)}${label ? `<span>${title}</span>` : ''}</button>`;
    }
    root.innerHTML = `<section class="hb hb-inspector-hidden" aria-label="${t('Graph editor', 'Редактор графа')}">
      <div class="hb-toolbar"><div class="hb-tools">
        <button type="button" class="ghost hb-tool hb-add" data-hb-action="add-menu" aria-expanded="false">${icon('plus')}<span>${t('Add node', 'Добавить узел')}</span>${icon('chevron')}</button>
        <button type="button" class="ghost hb-tool hb-labeled" data-hb-action="templates" aria-expanded="false" title="${t('Templates', 'Шаблоны')}">${icon('templates')}<span>${t('Templates', 'Шаблоны')}</span>${icon('chevron')}</button>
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
          <div class="hb-canvas-top"><span class="hb-canvas-tag"><i></i>${t('Graph', 'Граф')}</span><span class="hb-count"></span></div>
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
      if (!graph.nodes.length) camera = { x: width / 2, y: height / 2, scale: 1 };
      else {
        const left = Math.min(...graph.nodes.map(n => n.x)), right = Math.max(...graph.nodes.map(n => n.x + W));
        const top = Math.min(...graph.nodes.map(n => n.y)), bottom = Math.max(...graph.nodes.map(n => n.y + H));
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
      wires.innerHTML = graph.edges.map(e => {
        const from = findNode(e.from), to = findNode(e.to);
        if (!from || !to) return '';
        const d = pathBetween(anchor(from, 'out', port(e)), anchor(to, 'in'));
        const classes = ['hb-wire', edgeKey(e) === edgeSelected ? 'hb-wire-selected' : '', active.has(e.from) && active.has(e.to) ? 'hb-wire-active' : '', from.kind === 'router' && port(e) === 1 ? 'hb-wire-else' : ''].join(' ');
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
      if (node.kind === 'expert') return Number(findExpert(node.expert)?.params || 0).toLocaleString() + tr(' params',' парам.');
      if (node.kind === 'input') return tr('Text input', 'Входной текст');
      if (node.kind === 'output') return tr('Prediction', 'Прогноз');
      if (node.kind === 'router') return node.keyword || tr('Set keyword', 'Задайте слово');
      return node.mode === 'vote' ? tr('Majority vote', 'Голосование') : tr('Mean score', 'Усреднение');
    }
    function nodeName(node) {
      return node.kind === 'expert' ? findExpert(node.expert)?.name || tr('Missing expert', 'Эксперт не найден') : kindNames[node.kind] || node.kind;
    }
    function portMarkup(node, dir, p = 0) {
      const connected = graph.edges.some(e => dir === 'in' ? e.to === node.id : e.from === node.id && port(e) === p);
      const name = dir === 'in' ? tr('Input port', 'Входной порт') : node.kind === 'router' ? (p === 0 ? tr('Match', 'Совпадение') : tr('Otherwise', 'Иначе')) : tr('Output port', 'Выходной порт');
      return `<button type="button" tabindex="-1" data-hb-port="${dir}" data-hb-p="${p}" data-hb-id="${node.id}" class="hb-port hb-port-${dir} ${connected ? 'hb-port-connected' : ''} ${node.kind === 'router' && dir === 'out' ? `hb-port-branch-${p}` : ''}" title="${esc(name)}" aria-label="${esc(name)}"></button>`;
    }
    function renderNodes() {
      nodes.innerHTML = graph.nodes.map(node => {
        const isSelected = selected === node.id, isActive = active.has(node.id);
        const title = esc(nodeName(node)), subtitle = esc(nodeSub(node));
        return `<article data-hb-node="${node.id}" class="hb-node hb-node-${node.kind} ${isSelected ? 'hb-node-selected' : ''} ${isActive ? 'hb-node-active' : ''}" style="left:${node.x}px;top:${node.y}px" role="button" tabindex="0" aria-label="${title}" aria-pressed="${isSelected}">
          <div class="hb-node-main"><div class="hb-node-icon">${icon(node.kind)}</div><div class="hb-node-text"><div class="hb-node-name" title="${title}">${title}</div><div class="hb-node-sub" title="${subtitle}">${subtitle}</div></div></div>
          <div class="hb-node-foot"><span>${node.kind==='expert'? (findExpert(node.expert)?.remaining ? t('Paused','Пауза') : t('Trained','Обучен')) : (graph.edges.some(e=>e.from===node.id||e.to===node.id)?t('Connected','Подключён'):t('Unconnected','Нет связи'))}</span>${isActive ? `<span class="hb-node-ran">${icon('check')}${t('Active', 'Активен')}</span>` : ''}</div>
          ${node.kind === 'input' ? '' : portMarkup(node, 'in')}${node.kind === 'output' ? '' : portMarkup(node, 'out')}
          ${node.kind === 'router' ? `${portMarkup(node, 'out', 1)}<span class="hb-branch-label hb-branch-match">${t('Yes', 'Да')}</span><span class="hb-branch-label hb-branch-else">${t('No', 'Нет')}</span>` : ''}
        </article>`;
      }).join('');
    }
    function renderEmpty() {
      empty.hidden = graph.nodes.length > 0;
      if (!empty.hidden) empty.innerHTML = `<div class="hb-empty-icon">${icon('graph')}</div><h2>${t('Build your first graph', 'Соберите первый граф')}</h2><p>${t('Connect the input, expert models and output. Start from a template or add nodes yourself.', 'Соедините вход, модели экспертов и выход. Выберите шаблон или добавьте узлы вручную.')}</p><button type="button" class="ghost hb-tool hb-empty-action" data-hb-action="templates">${icon('templates')}${t('Choose template', 'Выбрать шаблон')}</button>`;
    }
    function propertyHeading(glyph, name, sub) {
      return `<div class="hb-inspect-hero"><div class="hb-prop-icon hb-kind-${glyph}">${icon(glyph)}</div><div><h3 title="${esc(name)}">${esc(name)}</h3><span>${esc(sub)}</span></div></div>`;
    }
    function propertyRow(name, value) { return `<div class="hb-detail"><span>${esc(name)}</span><strong>${esc(String(value))}</strong></div>`; }
    function renderInspector() {
      const node = findNode(selected), edge = graph.edges.find(e => edgeKey(e) === edgeSelected);
      const heading = `<div class="hb-inspector-head"><strong>${t('Properties', 'Свойства')}</strong>${tool('inspector', 'close', 'Hide properties', 'Скрыть свойства')}</div>`;
      if (edge) {
        const from = findNode(edge.from), to = findNode(edge.to);
        inspector.innerHTML = `${heading}${propertyHeading('connect', tr('Connection', 'Связь'), tr('Graph edge', 'Ребро графа'))}<div class="hb-field-area">${propertyRow(tr('From', 'Из'), from ? nodeName(from) : edge.from)}${propertyRow(tr('To', 'В'), to ? nodeName(to) : edge.to)}${from?.kind === 'router' ? propertyRow(tr('Branch', 'Ветвь'), port(edge) === 0 ? tr('Match', 'Совпадение') : tr('Otherwise', 'Иначе')) : ''}<button class="ghost hb-delete" type="button" data-hb-action="delete">${icon('trash')}${t('Remove connection', 'Удалить связь')}</button></div>`;
        return;
      }
      if (!node) {
        inspector.innerHTML = `${heading}<div class="hb-inspector-overview"><div class="hb-overview-icon">${icon('graph')}</div><h3>${t('Graph overview', 'Обзор графа')}</h3><p>${t('Select a node or connection to edit its properties.', 'Выберите узел или связь, чтобы изменить свойства.')}</p><div class="hb-summary">${propertyRow(tr('Nodes', 'Узлы'), graph.nodes.length)}${propertyRow(tr('Experts', 'Эксперты'), graph.nodes.filter(n => n.kind === 'expert').length)}${propertyRow(tr('Connections', 'Связи'), graph.edges.length)}</div><div class="hb-help"><strong>${t('Editing the graph', 'Редактирование графа')}</strong><p>${t('Drag an output port to an input port to connect nodes. Select a connection and press Delete to remove it.', 'Перетащите выходной порт к входному, чтобы соединить узлы. Для удаления выберите связь и нажмите Delete.')}</p></div></div>`;
        return;
      }
      const descriptions = {
        input: tr('Receives the text passed to the graph.', 'Принимает текст, поступающий на вход графа.'),
        expert: tr('Produces a prediction from text or refines an upstream prediction.', 'Формирует прогноз по тексту или уточняет прогноз предыдущего узла.'),
        router: tr('Sends text to one of two branches depending on keyword match.', 'Направляет текст в одну из двух ветвей по совпадению с ключевым словом.'),
        aggregate: tr('Combines predictions from active incoming branches.', 'Объединяет прогнозы активных входящих ветвей.'),
        output: tr('Returns the final prediction.', 'Возвращает итоговый прогноз.')
      };
      let fields = '';
      if (node.kind === 'expert') {
        const expert = findExpert(node.expert);
        const occupied = new Set(graph.nodes.filter(n => n.id !== node.id && n.kind === 'expert').map(n => n.expert));
        fields = `<label class="hb-field">${t('Expert model', 'Модель эксперта')}<select data-hb-field="expert">${!expert ? `<option value="" disabled selected>${t('Choose expert', 'Выберите эксперта')}</option>` : ''}${experts.map(e => `<option value="${e.id}" ${node.expert === e.id ? 'selected' : ''} ${occupied.has(e.id) ? 'disabled' : ''}>${esc(e.name)}</option>`).join('')}</select></label>`;
        if (expert) fields += `<div class="hb-summary">${propertyRow(tr('Features', 'Признаки'), api.kindName(expert.kind))}${propertyRow(tr('Parameters', 'Параметры'), Number(expert.params || 0).toLocaleString())}${propertyRow(tr('Classes', 'Классы'), (expert.labels || []).length)}</div>`;
      } else if (node.kind === 'router') {
        fields = `<label class="hb-field">${t('Keyword', 'Ключевое слово')}<input data-hb-field="keyword" value="${esc(node.keyword || '')}" placeholder="${t('Enter keyword', 'Введите слово')}"/></label><p class="hb-field-note">${t('Matches a substring without regard to case.', 'Ищет подстроку без учёта регистра.')}</p><div class="hb-branches"><div><i></i>${t('Keyword found', 'Есть совпадение')}</div><div><i></i>${t('Otherwise', 'Иначе')}</div></div>`;
      } else if (node.kind === 'aggregate') {
        fields = `<label class="hb-field">${t('Aggregation mode', 'Режим агрегации')}<select data-hb-field="mode"><option value="mean" ${node.mode !== 'vote' ? 'selected' : ''}>${t('Mean score', 'Усреднение')}</option><option value="vote" ${node.mode === 'vote' ? 'selected' : ''}>${t('Majority vote', 'Голосование')}</option></select></label>`;
      }
      inspector.innerHTML = `${heading}${propertyHeading(node.kind, nodeName(node), node.kind === 'expert' ? kindNames[node.kind] : '')}<div class="hb-field-area"><p class="hb-node-description">${esc(descriptions[node.kind] || '')}</p>${fields}<div class="hb-inspect-links">${propertyRow(tr('Inputs', 'Входы'), graph.edges.filter(e => e.to === node.id).length)}${propertyRow(tr('Outputs', 'Выходы'), graph.edges.filter(e => e.from === node.id).length)}</div><button class="ghost hb-delete" type="button" data-hb-action="delete">${icon('trash')}${t('Remove node', 'Удалить узел')}</button></div>`;
    }
    function updateCounts() {
      app.querySelector('.hb-count').textContent = `${graph.nodes.length} ${tr('nodes', 'узл.')} · ${graph.edges.length} ${tr('links', 'св.')}`;
      app.querySelector('.hb-footer-count').textContent = `${experts.length} ${tr('experts available', 'доступных экспертов')}`;
      button('undo').disabled = history.length === 0; button('redo').disabled = future.length === 0;
      button('arrange').disabled = graph.nodes.length < 2; button('auto').disabled = experts.length === 0;
    }
    function updateStatus() {
      const el = app.querySelector('.hb-validation');
      const message = status === 'ready' ? tr('Graph ready to test', 'Граф готов к проверке') : status === 'checking' ? tr('Checking graph…', 'Проверка графа…') : validationMessage;
      el.className = `hb-validation hb-${status}`;
      el.innerHTML = `${icon(status === 'ready' ? 'check' : status === 'checking' ? 'info' : 'alert')}<span>${esc(message)}</span>`;
      el.title = message; const run = button('run');
      run.disabled = status !== 'ready'; run.title = status === 'ready' ? tr('Open Playground with this graph', 'Открыть граф для тестирования') : message;
    }
    function refresh() { renderNodes(); renderEdges(); renderInspector(); renderEmpty(); updateCounts(); updateStatus(); }
    function scheduleValidation() {
      clearTimeout(checkTimer);
      const version = ++checkVersion;
      status = 'checking'; updateStatus();
      checkTimer = setTimeout(async () => {
        try {
          const issue = await api.validate(copy(graph));
          if (disposed || version !== checkVersion) return;
          validationMessage = issue || '';
        } catch (error) {
          if (disposed || version !== checkVersion) return;
          validationMessage = error?.message || tr('Could not validate graph', 'Не удалось проверить граф');
        }
        status = validationMessage ? 'invalid' : 'ready'; updateStatus();
      }, 120);
    }
    function commit(before = null, keepInspector = false) {
      if (before) {
        if (JSON.stringify(before) === JSON.stringify(graph)) return false;
        history.push(before);
        if (history.length > 60) history.shift();
        future.length = 0;
      }
      active = new Set();
      api.change(copy(graph));
      if (keepInspector) { renderNodes(); renderEdges(); updateCounts(); }
      else refresh();
      scheduleValidation();
      return true;
    }
    function mutate(fn) { const before = copy(graph); fn(); return commit(before); }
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
        items = `<div class="hb-menu-title">${t('Graph templates', 'Шаблоны графа')}</div>${templates.map(([name, title, description, min]) => `<button type="button" class="hb-menu-item" data-hb-template="${name}" ${experts.length < min ? 'disabled' : ''}><div class="hb-menu-icon">${icon(name === 'routed' ? 'router' : name === 'parallel' ? 'aggregate' : name === 'hierarchical' ? 'arrange' : 'connect')}</div><span><strong>${esc(title)}</strong><small>${esc(description)}${experts.length < min ? ` · ${t('Requires', 'Нужно экспертов')} ${min}` : ''}</small></span></button>`).join('')}`;
      } else {
        const has = kind => graph.nodes.some(n => n.kind === kind);
        const used = new Set(graph.nodes.filter(n => n.kind === 'expert').map(n => n.expert));
        items = `<div class="hb-menu-title">${t('Structure', 'Структура')}</div><div class="hb-menu-grid">${['input', 'output', 'router', 'aggregate'].map(kind => `<button type="button" class="hb-menu-item" data-hb-kind="${kind}" ${['input', 'output'].includes(kind) && has(kind) ? 'disabled' : ''}><div class="hb-menu-icon">${icon(kind)}</div><strong>${esc(kindNames[kind])}</strong></button>`).join('')}</div><div class="hb-menu-title">${t('Expert models', 'Модели экспертов')}</div>${experts.map(expert => `<button type="button" class="hb-menu-item" data-hb-expert="${expert.id}" ${used.has(expert.id) ? 'disabled' : ''}><div class="hb-menu-icon">${icon('expert')}</div><span><strong>${esc(expert.name)}</strong><small>${esc(api.kindName(expert.kind))}${used.has(expert.id) ? ` · ${t('on canvas', 'на графе')}` : ''}</small></span></button>`).join('')}<button class="hb-menu-item hb-create-expert" type="button" data-hb-action="new-expert">${icon('plus')}<strong>${t('Create expert', 'Создать эксперта')}</strong></button>`;
      }
      menuLayer.innerHTML = `<div class="hb-menu" role="menu">${items}</div>`;
      menuPosition(menuLayer.firstElementChild, trigger);
    }
    function pool(minimum = 1) {
      const used = graph.nodes.filter(n => n.kind === 'expert').map(n => findExpert(n.expert)).filter(Boolean);
      if (!used.length) return experts;
      if (used.length >= minimum) return used;
      return [...used, ...experts.filter(e => !used.some(u => u.id === e.id))];
    }
    async function applyTemplate(name) {
      const template = templates.find(item => item[0] === name);
      const replacement = buildTemplate(name, pool(template?.[3] || 1));
      if (name==='routed' && replacement) replacement.nodes.find(n=>n.kind==='router').keyword=tr('urgent','срочно');
      closeMenu();
      if (!replacement) { api.notify(tr('Add more expert models first.', 'Сначала добавьте модели экспертов.')); return; }
      if (graph.nodes.length && !(await api.confirm(tr('Replace the current graph with this template?', 'Заменить текущий граф выбранным шаблоном?')))) return;
      if (disposed) return;
      mutate(() => { graph = replacement; selected = null; edgeSelected = null; }); fit();
    }
    function autoConnect() {
      const included = pool();
      const replacement = buildTemplate(included.length === 1 ? 'single' : 'parallel', included);
      if (!replacement) return;
      mutate(() => { graph = replacement; selected = null; edgeSelected = null; }); fit();
      api.notify(tr('Expert models connected', 'Модели экспертов соединены'));
    }
    function addNode(kind, expertId) {
      if (graph.nodes.length >= 96) {
        api.notify(tr('The graph can contain up to 96 nodes.', 'В графе может быть до 96 узлов.'));
        return;
      }
      const rect = stage.getBoundingClientRect();
      const center = at(rect.left + stage.clientWidth / 2, rect.top + stage.clientHeight / 2);
      let x = clamp(Math.round((center.x - W / 2) / 10) * 10, -100000, 95000);
      let y = clamp(Math.round((center.y - H / 2) / 10) * 10, -100000, 95000);
      while (graph.nodes.some(n => Math.abs(n.x - x) < W + 16 && Math.abs(n.y - y) < H + 16)) { x += 35; y += 40; }
      const node = { id: nextId(graph), kind, x, y };
      if (kind === 'expert') node.expert = expertId;
      if (kind === 'router') node.keyword = tr('urgent','срочно');
      if (kind === 'aggregate') node.mode = 'mean';
      mutate(() => { graph.nodes.push(node); selected = node.id; edgeSelected = null; });
      if (camera.x + (x + W) * camera.scale + 20 > stage.clientWidth ||
          camera.y + (y + H) * camera.scale + 20 > stage.clientHeight) fit();
    }
    function removeSelection() {
      if (selected !== null) mutate(() => {
        graph.nodes = graph.nodes.filter(n => n.id !== selected);
        graph.edges = graph.edges.filter(e => e.from !== selected && e.to !== selected);
        selected = null;
      });
      else if (edgeSelected !== null) mutate(() => { graph.edges = graph.edges.filter(e => edgeKey(e) !== edgeSelected); edgeSelected = null; });
    }
    function stepHistory(backwards) {
      const source = backwards ? history : future, target = backwards ? future : history;
      if (!source.length) return;
      target.push(copy(graph)); graph = source.pop(); selected = findNode(selected)?.id ?? null;
      if (!graph.edges.some(e => edgeKey(e) === edgeSelected)) edgeSelected = null;
      commit();
    }
    function action(name) {
      switch (name) {
        case 'templates': case 'add-menu': openPopover(name); break;
        case 'new-expert': closeMenu(); api.add(); break;
        case 'auto': autoConnect(); break;
        case 'arrange': mutate(() => { graph = arrangeGraph(graph); }); fit(); break;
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
      if (target?.disabled) return;
      if (target?.dataset.hbAction) action(target.dataset.hbAction);
      else if (target?.dataset.hbTemplate) void applyTemplate(target.dataset.hbTemplate);
      else if (target?.dataset.hbKind) { closeMenu(); addNode(target.dataset.hbKind); }
      else if (target?.dataset.hbExpert) { closeMenu(); addNode('expert', Number(target.dataset.hbExpert)); }
    }
    function outside(event) {
      if (openMenu && !menuLayer.contains(event.target) && !event.target.closest('[data-hb-action="templates"], [data-hb-action="add-menu"]')) closeMenu();
    }
    function onFieldChange(event) {
      const field = event.target.dataset.hbField, node = findNode(selected);
      if (!field || !node) return;
      const value = field === 'expert' ? Number(event.target.value) : event.target.value;
      if (field === 'keyword' && new TextEncoder().encode(value).length > 512) {
        api.notify(tr('The keyword is too long.', 'Слишком длинное ключевое слово.'));
        event.target.value = node.keyword || '';
        return;
      }
      const before = copy(graph);
      node[field] = value;
      commit(before, field === 'keyword');
    }
    function pointerDown(event) {
      if (event.button !== 0 && event.button !== 1) return;
      if (event.target.closest('.hb-zoom, .hb-empty-action')) return;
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
        drag = { type: 'node', id, x: n.x, y: n.y, screenX: event.clientX, screenY: event.clientY, before: copy(graph), pointer: event.pointerId };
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
        const n = findNode(drag.id), dx = event.clientX - drag.screenX, dy = event.clientY - drag.screenY;
        if (!drag.moved && Math.abs(dx) + Math.abs(dy) < 3) return;
        drag.moved = true;
        n.x = clamp(Math.round(drag.x + dx / camera.scale), -100000, 100000);
        n.y = clamp(Math.round(drag.y + dy / camera.scale), -100000, 100000);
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
      cycle: tr('This connection would create a cycle.', 'Эта связь создаст цикл.')
    };
    function finishLink(current, event) {
      const target = document.elementFromPoint(event.clientX, event.clientY)?.closest('[data-hb-port]');
      if (!target || target.dataset.hbPort === current.dir) return;
      const out = current.dir === 'out', from = out ? current.id : +target.dataset.hbId, to = out ? +target.dataset.hbId : current.id;
      const p = out ? current.port : +target.dataset.hbP, issue = connectionIssue(graph, from, to, p);
      if (issue) { api.notify(issues[issue]); return; }
      mutate(() => {
        graph.edges.push(findNode(from).kind === 'router' ? { from, to, port: p } : { from, to });
        selected = null; edgeSelected = edgeKey(graph.edges.at(-1));
      });
    }
    function pointerEnd(event) {
      if (!drag || drag.pointer !== event.pointerId) return;
      const current = drag; drag = null;
      stage.classList.remove('hb-panning', 'hb-linking');
      if (stage.hasPointerCapture(event.pointerId)) stage.releasePointerCapture(event.pointerId);
      for (const el of nodes.querySelectorAll('.hb-port-candidate')) el.classList.remove('hb-port-candidate');
      if (current.type === 'node' && !current.moved && event.type !== 'pointercancel') revealProperties();
      if (current.type === 'node' && current.moved) {
        if (event.type === 'pointercancel') { graph = current.before; refresh(); }
        else commit(current.before);
      } else if (current.type === 'link') {
        if (event.type !== 'pointercancel') finishLink(current, event);
        renderEdges();
      }
    }
    function onWheel(event) {
      event.preventDefault();
      const rect = stage.getBoundingClientRect();
      zoom(Math.exp(-clamp(event.deltaY, -150, 150) * 0.0025), event.clientX - rect.left, event.clientY - rect.top);
    }
    function onKey(event) {
      if (document.querySelector('dialog[open]')) return;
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
    api.onMount?.({action,addNode,chooseNode,chooseEdge,revealProperties,applyTemplate});
    return () => {
      disposed = true; clearTimeout(checkTimer); observer.disconnect();
      document.removeEventListener('pointerdown', outside); document.removeEventListener('keydown', onKey);
      app.removeEventListener('click', onClick); app.removeEventListener('change', onFieldChange);
      stage.removeEventListener('pointerdown', pointerDown); stage.removeEventListener('pointermove', pointerMove);
      stage.removeEventListener('pointerup', pointerEnd); stage.removeEventListener('pointercancel', pointerEnd);
      stage.removeEventListener('wheel', onWheel);
    };
  }
  if (typeof window !== 'undefined') window.mountBuilder = mountBuilder;
  if (typeof module !== 'undefined') module.exports = { buildTemplate, arrangeGraph, connectionIssue };
})();
