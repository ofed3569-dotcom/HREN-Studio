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

  const TEMPLATE_MINIMUMS = Object.freeze({ single: 1, sequential: 2, parallel: 2, routed: 2, hierarchical: 3 });

  function buildTemplate(type, experts, routerKeyword = 'urgent') {
    const graph = { nodes: [], edges: [] };
    const minimum = TEMPLATE_MINIMUMS[type];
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
      const router = add('router', 1, DY / 2, { keyword: routerKeyword });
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
    if (![0, 1].includes(p) || (p !== 0 && from.kind !== 'router')) return 'types';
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

  function freezeGraph(graph) {
    graph.nodes.forEach(Object.freeze);
    graph.edges.forEach(Object.freeze);
    Object.freeze(graph.nodes);
    Object.freeze(graph.edges);
    return Object.freeze(graph);
  }

  const VARIANT_LIMIT = 6;

  function freezeVariants(entries) {
    return Object.freeze(entries.map(entry => Object.freeze({
      name: entry.name, graph: freezeGraph(copy(entry.graph))
    })));
  }

  class TopologyVariants {
    #entries;
    #save;
    #remove;
    #busy = false;

    constructor(entries = [], saveVariant, removeVariant) {
      this.#entries = freezeVariants(entries);
      this.#save = saveVariant;
      this.#remove = removeVariant;
    }

    get entries() { return this.#entries; }
    get busy() { return this.#busy; }
    find(name) { return this.#entries.find(entry => entry.name === name); }

    saveIssue(name) {
      if (typeof this.#save !== 'function') return 'variantUnavailable';
      if (typeof name !== 'string' || !name.trim()) return 'variantName';
      const normalized = name.trim();
      if ([...normalized].length > 64 || /[\u0000-\u001f\u007f-\u009f]/u.test(normalized)) return 'variantNameInvalid';
      if (!this.find(normalized) && this.#entries.length >= VARIANT_LIMIT) return 'variantLimit';
      return null;
    }

    async save(name, graph) {
      if (this.#busy) return { issue: 'variantBusy' };
      const issue = this.saveIssue(name);
      if (issue) return { issue };
      this.#busy = true;
      try {
        this.#entries = freezeVariants(await this.#save(name.trim(), copy(graph)));
        return {};
      } finally {
        this.#busy = false;
      }
    }

    async remove(name) {
      if (this.#busy) return { issue: 'variantBusy' };
      if (typeof this.#remove !== 'function') return { issue: 'variantUnavailable' };
      if (!this.find(name)) return { issue: 'variantMissing' };
      this.#busy = true;
      try {
        this.#entries = freezeVariants(await this.#remove(name));
        return {};
      } finally {
        this.#busy = false;
      }
    }
  }

  // A joint mixture has exactly one input, one output, and a single
  // aggregation of independent expert predictions on shared classes.
  function parallelExpertIds(graph, experts, aggregateId) {
    const input = graph.nodes.filter(n => n.kind === 'input');
    const output = graph.nodes.filter(n => n.kind === 'output');
    const aggregate = graph.nodes.filter(n => n.kind === 'aggregate');
    const leaves = graph.nodes.filter(n => n.kind === 'expert');
    if (input.length !== 1 || output.length !== 1 || aggregate.length !== 1 ||
        aggregate[0].id !== aggregateId || leaves.length < 2 || leaves.length > 8 ||
        graph.nodes.length !== leaves.length + 3 ||
        new Set(graph.nodes.map(n => n.id)).size !== graph.nodes.length) return null;
    const ids = leaves.map(n => n.expert);
    if (new Set(ids).size !== ids.length) return null;
    const labels = ids.map(id => experts.find(expert => expert.id === id)?.labels);
    if (!Array.isArray(labels[0]) || !labels[0].length ||
        labels.some(row => !Array.isArray(row) || row.length !== labels[0].length ||
          row.some((value, i) => value !== labels[0][i]))) return null;
    const expected = new Set([edgeKey({ from: aggregateId, to: output[0].id })]);
    for (const leaf of leaves) {
      expected.add(edgeKey({ from: input[0].id, to: leaf.id }));
      expected.add(edgeKey({ from: leaf.id, to: aggregateId }));
    }
    if (graph.edges.length !== expected.size ||
        graph.edges.some(edge => !expected.delete(edgeKey(edge))) || expected.size) return null;
    return ids;
  }

  function mixtureMatches(ids, mixture) {
    if (!ids || !Array.isArray(mixture?.experts) || ids.length !== mixture.experts.length) return false;
    return new Set(mixture.experts).size === ids.length && ids.every(id => mixture.experts.includes(id));
  }

  class GraphModel {
    #graph;
    #experts;
    #mixture;
    #history = [];
    #future = [];
    #move = null;

    constructor(graph = { nodes: [], edges: [] }, experts = [], mixture = null) {
      this.#graph = freezeGraph(copy(graph));
      this.#experts = experts.slice();
      this.#mixture = copy(mixture);
    }

    // The graph is a read-only view. Use snapshot() for a mutable copy.
    get graph() { return this.#graph; }
    get canUndo() { return this.#history.length > 0; }
    get canRedo() { return this.#future.length > 0; }
    snapshot() { return copy(this.#graph); }
    findNode(id) { return this.#graph.nodes.find(n => n.id === id); }
    findEdge(key) { return this.#graph.edges.find(e => edgeKey(e) === key); }

    bounds() {
      const { nodes } = this.#graph;
      if (!nodes.length) return null;
      return {
        left: Math.min(...nodes.map(n => n.x)),
        right: Math.max(...nodes.map(n => n.x + W)),
        top: Math.min(...nodes.map(n => n.y)),
        bottom: Math.max(...nodes.map(n => n.y + H))
      };
    }

    expertAvailable(expertId, exceptId = null) {
      return this.#experts.some(e => e.id === expertId) &&
        !this.#graph.nodes.some(n => n.id !== exceptId && n.kind === 'expert' && n.expert === expertId);
    }

    mixtureInfo(aggregateId) {
      const expertIds = parallelExpertIds(this.#graph, this.#experts, aggregateId);
      if (!expertIds) return null;
      const trained = mixtureMatches(expertIds, this.#mixture);
      return {
        expertIds, trained,
        params: trained ? this.#mixture.params : null,
        loss: trained ? this.#mixture.loss : null
      };
    }

    #record(before) {
      if (JSON.stringify(before) === JSON.stringify(this.#graph)) return false;
      this.#history.push(before);
      if (this.#history.length > 60) this.#history.shift();
      this.#future.length = 0;
      return true;
    }

    #commit(next) {
      if (this.#move) return false;
      const before = this.#graph;
      this.#graph = freezeGraph(next);
      return this.#record(before);
    }

    #edit(update) {
      if (this.#move) return false;
      const next = this.snapshot();
      update(next);
      return this.#commit(next);
    }

    replace(graph) { return this.#commit(copy(graph)); }
    arrange() { return this.#commit(arrangeGraph(this.#graph)); }

    stepHistory(backwards) {
      if (this.#move) return false;
      const source = backwards ? this.#history : this.#future;
      const target = backwards ? this.#future : this.#history;
      if (!source.length) return false;
      target.push(this.#graph);
      this.#graph = source.pop();
      return true;
    }

    expertPool(minimum = 1) {
      const used = this.#graph.nodes.filter(n => n.kind === 'expert')
        .map(n => this.#experts.find(e => e.id === n.expert)).filter(Boolean);
      if (!used.length) return this.#experts.slice();
      if (used.length >= minimum) return used;
      return [...used, ...this.#experts.filter(e => !used.some(u => u.id === e.id))];
    }

    template(type, routerKeyword = 'urgent') {
      return buildTemplate(type, this.expertPool(TEMPLATE_MINIMUMS[type] || 1), routerKeyword);
    }

    autoConnect() {
      const included = this.expertPool();
      const replacement = buildTemplate(included.length === 1 ? 'single' : 'parallel', included);
      return replacement ? this.replace(replacement) : false;
    }

    addNodeIssue(kind, expertId) {
      if (this.#graph.nodes.length >= 96) return 'nodeLimit';
      if (!['input', 'output', 'router', 'aggregate', 'expert'].includes(kind)) return 'types';
      if (['input', 'output'].includes(kind) && this.#graph.nodes.some(n => n.kind === kind)) return 'terminal';
      if (kind === 'expert' && !this.expertAvailable(expertId)) return 'expert';
      return null;
    }

    addNode(kind, expertId, center, routerKeyword = 'urgent') {
      const issue = this.addNodeIssue(kind, expertId);
      if (issue) return { issue };
      if (!Number.isFinite(center.x) || !Number.isFinite(center.y)) return { issue: 'position' };
      let x = clamp(Math.round((center.x - W / 2) / 10) * 10, -100000, 95000);
      let y = clamp(Math.round((center.y - H / 2) / 10) * 10, -100000, 95000);
      while (this.#graph.nodes.some(n => Math.abs(n.x - x) < W + 16 && Math.abs(n.y - y) < H + 16)) {
        x += 35;
        y += 40;
      }
      const node = { id: nextId(this.#graph), kind, x, y };
      if (kind === 'expert') node.expert = expertId;
      if (kind === 'router') node.keyword = routerKeyword;
      if (kind === 'aggregate') node.mode = 'mean';
      if (!this.#edit(next => next.nodes.push(node))) return {};
      return { node: this.findNode(node.id) };
    }

    removeNode(id) {
      return this.#edit(next => {
        next.nodes = next.nodes.filter(n => n.id !== id);
        next.edges = next.edges.filter(e => e.from !== id && e.to !== id);
      });
    }

    removeEdge(key) {
      return this.#edit(next => { next.edges = next.edges.filter(e => edgeKey(e) !== key); });
    }

    connect(from, to, p = 0) {
      const issue = connectionIssue(this.#graph, from, to, p);
      if (issue) return { issue };
      const edge = this.findNode(from).kind === 'router' ? { from, to, port: p } : { from, to };
      return this.#edit(next => next.edges.push(edge)) ? { edge } : {};
    }

    setNodeField(id, field, value) {
      const node = this.findNode(id);
      if (!node) return { changed: false };
      if (field === 'keyword' && node.kind === 'router') {
        if (typeof value !== 'string' || new TextEncoder().encode(value).length > 512) return { issue: 'keyword' };
      } else if (field === 'mode' && node.kind === 'aggregate') {
        if (!['mean', 'vote', 'mixture'].includes(value)) return { issue: 'field' };
        if (value === 'mixture' && !this.mixtureInfo(id)?.trained) return { issue: 'mixture' };
      } else if (field === 'expert' && node.kind === 'expert') {
        if (!this.expertAvailable(value, id)) return { issue: 'expert' };
      } else return { issue: 'field' };
      const changed = this.#edit(next => { next.nodes.find(n => n.id === id)[field] = value; });
      return { changed };
    }

    beginMove(id) {
      if (this.#move || !this.findNode(id)) return false;
      this.#move = { id, before: this.#graph };
      return true;
    }

    previewMove(x, y) {
      if (!this.#move || !Number.isFinite(x) || !Number.isFinite(y)) return null;
      const id = this.#move.id;
      const nodes = this.#graph.nodes.map(n => n.id === id ? {
        ...n, x: clamp(Math.round(x), -100000, 100000), y: clamp(Math.round(y), -100000, 100000)
      } : n);
      this.#graph = freezeGraph({ ...this.#graph, nodes });
      return this.findNode(id);
    }

    finishMove() {
      if (!this.#move) return false;
      const { before } = this.#move;
      this.#move = null;
      return this.#record(before);
    }

    cancelMove() {
      if (!this.#move) return false;
      this.#graph = this.#move.before;
      this.#move = null;
      return true;
    }
  }

  const model = Object.freeze({
    W, H, clamp, port, edgeKey, TEMPLATE_MINIMUMS, VARIANT_LIMIT,
    buildTemplate, arrangeGraph, connectionIssue, parallelExpertIds, mixtureMatches,
    GraphModel, TopologyVariants
  });
  if (typeof window !== 'undefined') window.HrenGraphModel = model;
  if (typeof module !== 'undefined') module.exports = model;
})();
