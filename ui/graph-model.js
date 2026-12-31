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

  const TEMPLATE_MINIMUMS = Object.freeze({ single: 1, sequential: 2, parallel: 2, routed: 2, hierarchical: 3, flow: 1 });
  const isNumericExpert = expert => ['signal', 'signal-classifier'].includes(expert?.kind);
  const isFlowExpert = expert => isNumericExpert(expert) || expert?.kind === 'reply';
  const outputFields = expert => expert?.kind === 'reply' ? [] : expert?.labels || [];

  function isFlowGraph(graph, experts = []) {
    return graph?.rounds != null || Boolean(graph?.nodes.some(n => n.kind === 'memory' || n.mode === 'merge' ||
      (n.kind === 'expert' && isFlowExpert(experts.find(e => e.id === n.expert)))));
  }

  function nodeFields(graph, experts, id, visited = new Set()) {
    if (visited.has(id)) return [];
    const node = graph.nodes.find(n => n.id === id);
    if (!node) return [];
    if (node.kind === 'expert') return outputFields(experts.find(e => e.id === node.expert));
    if (node.kind !== 'aggregate' && node.kind !== 'memory' && node.kind !== 'output') return [];
    const path = new Set(visited).add(id);
    return [...new Set(graph.edges.filter(e => e.to === id).flatMap(e => nodeFields(graph, experts, e.from, path)))];
  }

  function externalFields(graph, experts) {
    const input = graph.nodes.find(n => n.kind === 'input');
    if (!input) return [];
    const fields = new Set();
    for (const edge of graph.edges.filter(e => e.from === input.id)) {
      const node = graph.nodes.find(n => n.id === edge.to);
      const expert = node?.kind === 'expert' && experts.find(e => e.id === node.expert);
      if (!isNumericExpert(expert)) continue;
      const wired = new Set(graph.edges.filter(e => e.to === node.id && e.from !== input.id)
        .flatMap(e => nodeFields(graph, experts, e.from)));
      for (const name of expert.inputs || []) if (!wired.has(name)) fields.add(name);
    }
    return [...fields].sort();
  }

  function buildFlowTemplate(experts) {
    if (!experts.length) return null;
    const graph = { nodes: [], edges: [], rounds: 1 };
    const add = (kind, extra = {}) => {
      const id = nextId(graph);
      graph.nodes.push({ id, kind, x: 0, y: graph.nodes.length * DY, ...extra });
      return id;
    };
    const link = (from, to) => graph.edges.push({ from, to });
    const input = add('input');
    let textSource = input;
    const producers = [];
    // Replies pass actual text; text classifiers expose their class names.
    const textExperts = experts.filter(e => !isNumericExpert(e))
      .sort((a, b) => Number(b.kind === 'reply') - Number(a.kind === 'reply'));
    for (const expert of textExperts) {
      const node = add('expert', { expert: expert.id });
      link(textSource, node);
      if (expert.kind === 'reply') textSource = node;
      else producers.push({ node, expert, fields: outputFields(expert) });
    }
    const pending = experts.filter(isNumericExpert);
    while (pending.length) {
      // Prefer experts whose named inputs are not produced by another
      // pending expert. Cyclic dependencies require explicit memory nodes.
      const index = pending.findIndex(expert => !pending.some(other => other !== expert &&
        outputFields(other).some(name => (expert.inputs || []).includes(name))));
      const expert = pending.splice(index < 0 ? 0 : index, 1)[0];
      const node = add('expert', { expert: expert.id });
      const needed = new Set(expert.inputs || []), supplied = new Set();
      for (const source of producers.slice().reverse()) {
        if (source.fields.some(name => needed.has(name) && !supplied.has(name)) &&
            source.fields.every(name => !supplied.has(name))) {
          link(source.node, node);
          source.fields.forEach(name => supplied.add(name));
        }
      }
      if (!needed.size || [...needed].some(name => !supplied.has(name))) link(input, node);
      producers.push({ node, expert, fields: outputFields(expert) });
    }
    const sinks = graph.nodes.filter(n => n.kind === 'expert' && !graph.edges.some(e => e.from === n.id));
    const groups = new Map(), endpoints = [];
    for (const sink of sinks) {
      const expert = experts.find(e => e.id === sink.expert);
      const fields = outputFields(expert);
      // Compatible parallel outputs can be averaged before joining the
      // output's disjoint channels. Replies remain text endpoints.
      if (!fields.length) { endpoints.push(sink.id); continue; }
      const key = JSON.stringify([expert.kind === 'signal' ? 'numeric' : 'categorical', fields]);
      if (!groups.has(key)) groups.set(key, []);
      groups.get(key).push(sink.id);
    }
    for (const group of groups.values()) {
      if (group.length === 1) endpoints.push(group[0]);
      else {
        const aggregate = add('aggregate', { mode: 'mean' });
        group.forEach(id => link(id, aggregate));
        endpoints.push(aggregate);
      }
    }
    const output = add('output');
    endpoints.forEach(id => link(id, output));
    return arrangeGraph(graph);
  }

  function buildTemplate(type, experts, routerKeyword = 'urgent') {
    const graph = { nodes: [], edges: [] };
    const minimum = TEMPLATE_MINIMUMS[type];
    if (!minimum || experts.length < minimum) return null;
    if (type === 'flow') return buildFlowTemplate(experts);
    if (experts.some(isFlowExpert)) return null;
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
    const memories = new Set(result.nodes.filter(n => n.kind === 'memory').map(n => n.id));
    for (const e of result.edges) {
      if (!degree.has(e.from) || !degree.has(e.to) || memories.has(e.to)) continue;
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
  function connectionIssue(graph, fromId, toId, p = 0, experts = []) {
    const from = graph.nodes.find(n => n.id === fromId), to = graph.nodes.find(n => n.id === toId);
    if (!from || !to || fromId === toId) return 'self';
    if (![0, 1].includes(p) || (p !== 0 && from.kind !== 'router')) return 'types';
    const flow = isFlowGraph(graph, experts);
    if (flow) {
      if (from.kind === 'output' || to.kind === 'input') return 'types';
      if (to.kind === 'memory') {
        const expert = experts.find(e => e.id === from.expert);
        if (from.kind !== 'expert' || (expert && !isNumericExpert(expert))) return 'memory';
      }
      if (from.kind === 'memory' && !['expert', 'aggregate', 'output'].includes(to.kind)) return 'types';
    } else {
      const raw = from.kind === 'input' || from.kind === 'router';
      const prediction = from.kind === 'expert' || from.kind === 'aggregate';
      if (!(raw && ['expert', 'router'].includes(to.kind)) &&
          !(prediction && ['expert', 'aggregate', 'output'].includes(to.kind))) return 'types';
    }
    if (graph.edges.some(e => e.from === fromId && e.to === toId && port(e) === p)) return 'duplicate';
    const multiple = flow ? ['expert', 'aggregate', 'output'].includes(to.kind) : to.kind === 'aggregate';
    if (!multiple && graph.edges.some(e => e.to === toId)) return 'incoming';
    if (from.kind === 'router' && graph.edges.some(e => e.from === fromId && port(e) === p)) return 'branch';
    if (graph.edges.length >= 256) return 'limit';
    if (to.kind === 'memory') return null;
    const memories = new Set(graph.nodes.filter(n => n.kind === 'memory').map(n => n.id));
    const seen = new Set([toId]), queue = [toId];
    for (const id of queue) {
      for (const e of graph.edges.filter(e => e.from === id && !memories.has(e.to))) {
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
    if (isFlowGraph(graph, experts)) return null;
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
    get flow() { return isFlowGraph(this.#graph, this.#experts); }
    get hasMemory() { return this.#graph.nodes.some(n => n.kind === 'memory'); }
    get rounds() { return this.#graph.rounds ?? 1; }
    get hasReply() {
      const replies = new Set(this.#experts.filter(e => e.kind === 'reply').map(e => e.id));
      return this.#graph.nodes.some(n => n.kind === 'expert' && replies.has(n.expert));
    }
    get replyTokens() { return this.#graph.reply_tokens ?? 64; }
    inputFields() { return externalFields(this.#graph, this.#experts); }
    fieldsAt(id) { return nodeFields(this.#graph, this.#experts, id); }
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
      const min = TEMPLATE_MINIMUMS[type] || 1;
      if (type === 'flow') return buildTemplate(type, this.expertPool(min), routerKeyword);
      const eligible = this.#experts.filter(e => !isFlowExpert(e));
      const selected = this.expertPool(min).filter(e => !isFlowExpert(e));
      const chosen = selected.length >= min ? selected : [
        ...selected, ...eligible.filter(e => !selected.some(s => s.id === e.id))
      ];
      return buildTemplate(type, chosen, routerKeyword);
    }

    autoConnect() {
      const included = this.expertPool();
      const type = this.flow || included.some(isFlowExpert) ? 'flow' : included.length === 1 ? 'single' : 'parallel';
      const replacement = buildTemplate(type, included);
      return replacement ? this.replace(replacement) : false;
    }

    addNodeIssue(kind, expertId) {
      if (this.#graph.nodes.length >= 96) return 'nodeLimit';
      if (!['input', 'output', 'router', 'aggregate', 'expert', 'memory'].includes(kind)) return 'types';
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
      if (kind === 'aggregate') node.mode = this.flow ? 'merge' : 'mean';
      if (!this.#edit(next => {
        next.nodes.push(node);
        if (kind === 'memory') next.rounds = Math.max(2, next.rounds ?? 1);
        else if (isFlowGraph(next, this.#experts) && next.rounds == null) next.rounds = 1;
      })) return {};
      return { node: this.findNode(node.id) };
    }

    removeNode(id) {
      return this.#edit(next => {
        next.nodes = next.nodes.filter(n => n.id !== id);
        next.edges = next.edges.filter(e => e.from !== id && e.to !== id);
        if (!next.nodes.some(n => n.kind === 'memory') && next.rounds != null) next.rounds = 1;
      });
    }

    removeEdge(key) {
      return this.#edit(next => { next.edges = next.edges.filter(e => edgeKey(e) !== key); });
    }

    connect(from, to, p = 0) {
      const issue = connectionIssue(this.#graph, from, to, p, this.#experts);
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
        if (!['mean', 'vote', 'mixture', 'merge'].includes(value)) return { issue: 'field' };
        if (value === 'mixture' && !this.mixtureInfo(id)?.trained) return { issue: 'mixture' };
      } else if (field === 'expert' && node.kind === 'expert') {
        if (!this.expertAvailable(value, id)) return { issue: 'expert' };
      } else return { issue: 'field' };
      const changed = this.#edit(next => {
        next.nodes.find(n => n.id === id)[field] = value;
        if (isFlowGraph(next, this.#experts) && next.rounds == null) next.rounds = 1;
      });
      return { changed };
    }

    setRounds(rounds) {
      if (!this.hasMemory || !Number.isInteger(rounds) || rounds < 1 || rounds > 16) return { issue: 'rounds' };
      return { changed: this.#edit(next => { next.rounds = rounds; }) };
    }

    setReplyTokens(tokens) {
      if (!this.hasReply || !Number.isInteger(tokens) || tokens < 1 || tokens > 64) return { issue: 'replyTokens' };
      return { changed: this.#edit(next => {
        if (tokens === 64) delete next.reply_tokens;
        else next.reply_tokens = tokens;
      }) };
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
    buildTemplate, buildFlowTemplate, isFlowGraph, isFlowExpert, isNumericExpert, externalFields, nodeFields, arrangeGraph, connectionIssue, parallelExpertIds, mixtureMatches,
    GraphModel, TopologyVariants
  });
  if (typeof window !== 'undefined') window.HrenGraphModel = model;
  if (typeof module !== 'undefined') module.exports = model;
})();
