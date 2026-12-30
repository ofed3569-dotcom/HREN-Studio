// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const modelModule = require('../ui/graph-model.js');
const { buildTemplate, arrangeGraph, connectionIssue, GraphModel, edgeKey } = modelModule;
assert.equal(require('../ui/builder.js').buildTemplate, buildTemplate);
// Verify the classic-script path used by WebView2, with no CommonJS module.
const browser = vm.createContext({ window: {}, TextEncoder });
for (const name of ['graph-model.js', 'builder.js'])
  vm.runInContext(fs.readFileSync(__dirname + '/../ui/' + name, 'utf8'), browser, { filename: name });
assert.equal(typeof browser.window.HrenGraphModel.GraphModel, 'function');
assert.equal(typeof browser.window.mountBuilder, 'function');
const experts = [1,2,3].map(id=>({id}));
const graphs = {};
for (const name of ['single','sequential','parallel','routed','hierarchical']) {
  const graph = buildTemplate(name,experts);
  const draft = {nodes:graph.nodes,edges:[]};
  for (const e of graph.edges) {
    assert.equal(connectionIssue(draft,e.from,e.to,e.port),null);
    draft.edges.push(e);
    assert.equal(connectionIssue(draft,e.from,e.to,e.port),'duplicate');
  }
  assert.deepEqual(arrangeGraph(graph).edges,graph.edges);
  graphs[name] = graph;
}
assert.equal(buildTemplate('hierarchical',experts.slice(0,2)),null);
const two={nodes:[{id:1,kind:'expert'},{id:2,kind:'expert'}],edges:[{from:1,to:2}]};
assert.equal(connectionIssue(two,2,1),'cycle');
assert.equal(connectionIssue(graphs.single,1,3),'types');

// Exercise the same domain operations the canvas uses, without a DOM.
const model = new GraphModel(undefined, experts);
assert.equal(model.bounds(), null);
assert.equal(model.canUndo, false);
const add = (kind, expertId, x = 120, y = 120) => {
  const result = model.addNode(kind, expertId, {x, y}, 'срочно');
  assert.equal(result.issue, undefined);
  assert(result.node);
  return result.node.id;
};
const input = add('input');
const router = add('router');
const a = add('expert', 1);
const b = add('expert', 2);
const aggregate = add('aggregate');
const output = add('output');
assert.equal(model.addNode('input', undefined, {x: 0, y: 0}).issue, 'terminal');
assert.equal(model.addNode('expert', 1, {x: 0, y: 0}).issue, 'expert');
assert.equal(model.findNode(router).keyword, 'срочно');
assert.equal(model.findNode(aggregate).mode, 'mean');
assert.equal(new Set(model.graph.nodes.map(n => n.id)).size, 6);
assert(model.bounds().right > model.bounds().left);

const connect = (from, to, p) => {
  const result = model.connect(from, to, p);
  assert.equal(result.issue, undefined);
  assert(result.edge);
  return result.edge;
};
connect(input, router);
assert.equal(model.connect(input, a, 1).issue, 'types');
connect(router, a, 0);
assert.equal(model.connect(router, b, 0).issue, 'branch');
assert.equal(model.connect(router, b, 2).issue, 'types');
connect(router, b, 1);
assert.deepEqual(model.graph.edges.filter(e => e.from === router).map(e => e.port), [0, 1]);
assert.equal(model.connect(input, a).issue, 'incoming');
assert.equal(model.connect(router, b, 1).issue, 'duplicate');
const edgeA = connect(a, aggregate);
connect(b, aggregate);
connect(aggregate, output);
assert.equal(model.connect(aggregate, a).issue, 'incoming');
assert.equal(model.connect(output, router).issue, 'types');
assert.equal(model.connect(router, router, 0).issue, 'self');
const built = model.snapshot();
assert(Object.isFrozen(model.graph.nodes));
assert(Object.isFrozen(model.findNode(a)));
const detached = model.snapshot();
detached.nodes[0].x += 7;
assert.deepEqual(model.snapshot(), built);

// Node removal removes incident edges in a single undoable operation.
assert(model.removeNode(a));
assert(!model.findNode(a));
assert(!model.graph.edges.some(e => e.from === a || e.to === a));
assert(model.stepHistory(true));
assert.deepEqual(model.snapshot(), built);
assert(model.canRedo);
assert(model.stepHistory(false));
assert(!model.findNode(a));
assert(model.stepHistory(true));
assert.deepEqual(model.snapshot(), built);
assert(model.removeEdge(edgeKey(edgeA)));
assert(!model.findEdge(edgeKey(edgeA)));
assert(!model.canRedo);
assert(model.stepHistory(true));
assert.deepEqual(model.snapshot(), built);

// A sequence of drag previews commits exactly one history entry.
assert(model.beginMove(a));
model.previewMove(100, 200);
model.previewMove(320, 420);
assert.equal(model.findNode(a).x, 320);
assert(model.finishMove());
assert.equal(model.findNode(a).y, 420);
assert(model.stepHistory(true));
assert.deepEqual(model.snapshot(), built);
assert(model.stepHistory(false));
assert.equal(model.findNode(a).x, 320);
const moved = model.snapshot();
assert(model.beginMove(a));
model.previewMove(1000000, -1000000);
assert.equal(model.findNode(a).x, 100000);
assert.equal(model.findNode(a).y, -100000);
assert(model.cancelMove());
assert.deepEqual(model.snapshot(), moved);
assert(model.beginMove(a));
assert(!model.finishMove());
assert.deepEqual(model.snapshot(), moved);

// Edits use the same history and rejected mutations never change state.
assert.equal(model.setNodeField(router, 'keyword', 'request').changed, true);
assert.equal(model.setNodeField(router, 'keyword', 'я'.repeat(257)).issue, 'keyword');
assert.equal(model.findNode(router).keyword, 'request');
assert.equal(model.setNodeField(aggregate, 'mode', 'vote').changed, true);
assert.equal(model.setNodeField(aggregate, 'mode', 'bad').issue, 'field');
assert.equal(model.setNodeField(a, 'expert', 2).issue, 'expert');
assert.equal(model.setNodeField(a, 'expert', 3).changed, true);
assert.equal(model.findNode(a).expert, 3);
assert(model.stepHistory(true));
assert.equal(model.findNode(a).expert, 1);
assert(model.stepHistory(true));
assert.equal(model.findNode(aggregate).mode, 'mean');
assert(model.stepHistory(true));
assert.equal(model.findNode(router).keyword, 'срочно');
assert.deepEqual(model.snapshot(), moved);
assert(model.arrange());
for (const edge of model.graph.edges)
  assert(model.findNode(edge.from).x < model.findNode(edge.to).x);
assert(!model.canRedo);
assert(model.stepHistory(true));
assert.deepEqual(model.snapshot(), moved);

// Auto Connect keeps the experts on the canvas and replacing a template
// can be undone. Templates preserve the localized keyword and the fixtures.
assert(model.autoConnect());
assert.deepEqual(model.graph.nodes.filter(n => n.kind === 'expert').map(n => n.expert), [1,2]);
const auto = model.snapshot();
assert(model.replace(model.template('routed', 'срочно')));
assert.equal(model.graph.nodes.find(n => n.kind === 'router').keyword, 'срочно');
assert(model.stepHistory(true));
assert.deepEqual(model.snapshot(), auto);
assert(model.stepHistory(true));
assert.deepEqual(model.snapshot(), moved);

// A real cycle attempt must fail before it enters the history.
const cycleModel = new GraphModel(undefined, experts);
const x = cycleModel.addNode('expert', 1, {x: 0, y: 0}).node.id;
const y = cycleModel.addNode('expert', 2, {x: 100, y: 100}).node.id;
assert(cycleModel.connect(x, y).edge);
const acyclic = cycleModel.snapshot();
assert.equal(cycleModel.connect(y, x).issue, 'cycle');
assert.deepEqual(cycleModel.snapshot(), acyclic);
assert(cycleModel.stepHistory(true));
assert.equal(cycleModel.graph.edges.length, 0);
assert(cycleModel.stepHistory(false));
assert.deepEqual(cycleModel.snapshot(), acyclic);

const file=__dirname+'/graphs.json';
if(process.argv.includes('--write')) fs.writeFileSync(file,JSON.stringify(graphs,null,2)+'\n');
else assert.deepEqual(JSON.parse(fs.readFileSync(file,'utf8')),graphs);
console.log('All five UI templates match the Rust fixtures; graph operations and history passed.');
