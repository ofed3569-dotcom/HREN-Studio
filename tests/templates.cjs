// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const modelModule = require('../ui/graph-model.js');
const { buildTemplate, buildFlowTemplate, isFlowGraph, externalFields, arrangeGraph, connectionIssue, GraphModel, TopologyVariants, parallelExpertIds, mixtureMatches, VARIANT_LIMIT, edgeKey } = modelModule;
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
// The learned gate is available only for the exact dense parallel
// topology and the same set of expert identities with shared classes.
const labeled = Array.from({length: 9}, (_, index) => ({id: index + 1, labels: ['a', 'b']}));
const dense = buildTemplate('parallel', labeled.slice(0, 3));
const aggregateId = dense.nodes.find(node => node.kind === 'aggregate').id;
assert.deepEqual(parallelExpertIds(dense, labeled, aggregateId), [1, 2, 3]);
const reversedEdges = {...dense, edges: dense.edges.slice().reverse().map(edge => ({...edge, port: 0}))};
assert.deepEqual(parallelExpertIds(reversedEdges, labeled, aggregateId), [1, 2, 3]);
assert.equal(parallelExpertIds(dense, labeled, -1), null);
for (const name of ['single', 'sequential', 'routed', 'hierarchical']) {
  const alternate = buildTemplate(name, labeled.slice(0, 3));
  assert.equal(parallelExpertIds(alternate, labeled, alternate.nodes.find(n => n.kind === 'aggregate')?.id), null);
}
assert.equal(parallelExpertIds({...dense, edges: dense.edges.slice(1)}, labeled, aggregateId), null);
assert.equal(parallelExpertIds({...dense, edges: [...dense.edges.slice(1), dense.edges.at(-1)]}, labeled, aggregateId), null);
assert.equal(parallelExpertIds({...dense, edges: dense.edges.map((edge, i) => i ? edge : {...edge, port: 1})}, labeled, aggregateId), null);
assert.equal(parallelExpertIds(dense, labeled.map(expert => expert.id === 2 ? {...expert, labels: ['b', 'a']} : expert), aggregateId), null);
assert.equal(parallelExpertIds(dense, labeled.map(expert => expert.id === 2 ? {...expert, labels: []} : expert), aggregateId), null);
assert.equal(parallelExpertIds(dense, labeled.filter(expert => expert.id !== 2), aggregateId), null);
const eight = buildTemplate('parallel', labeled.slice(0, 8));
assert.equal(parallelExpertIds(eight, labeled, eight.nodes.find(n => n.kind === 'aggregate').id).length, 8);
const nine = buildTemplate('parallel', labeled);
assert.equal(parallelExpertIds(nine, labeled, nine.nodes.find(n => n.kind === 'aggregate').id), null);
const learned = {experts: [3, 1, 2], params: 64, loss: .22};
assert(mixtureMatches([1, 2, 3], learned));
assert(!mixtureMatches([1, 2, 3], {...learned, experts: [1, 2, 4]}));
assert(!mixtureMatches([1, 2, 3], {...learned, experts: [1, 1, 2]}));
assert(!mixtureMatches([1, 2, 3], null));
const untrained = new GraphModel(dense, labeled);
assert.equal(untrained.mixtureInfo(aggregateId).trained, false);
assert.equal(untrained.setNodeField(aggregateId, 'mode', 'mixture').issue, 'mixture');
assert.deepEqual(untrained.snapshot(), dense);
assert(!untrained.canUndo);
const gateModel = new GraphModel(dense, labeled, learned);
assert.deepEqual(gateModel.mixtureInfo(aggregateId), {expertIds: [1, 2, 3], trained: true, params: 64, loss: .22});
assert.equal(gateModel.setNodeField(aggregateId, 'mode', 'mixture').changed, true);
const trainedGraph = gateModel.snapshot();
assert.equal(gateModel.setNodeField(aggregateId, 'mode', 'vote').changed, true);
assert.equal(gateModel.setNodeField(aggregateId, 'mode', 'mean').changed, true);
assert.equal(gateModel.setNodeField(aggregateId, 'mode', 'mixture').changed, true);
assert.deepEqual(gateModel.snapshot(), trainedGraph);
assert(gateModel.stepHistory(true));
assert.equal(gateModel.findNode(aggregateId).mode, 'mean');
assert(gateModel.stepHistory(false));
assert.equal(gateModel.findNode(aggregateId).mode, 'mixture');
const firstExpertNode = gateModel.graph.nodes.find(n => n.kind === 'expert');
assert.equal(gateModel.setNodeField(firstExpertNode.id, 'expert', 4).changed, true);
assert.equal(gateModel.mixtureInfo(aggregateId).trained, false);
assert.equal(gateModel.setNodeField(aggregateId, 'mode', 'mixture').issue, 'mixture');
assert(gateModel.stepHistory(true));
assert(gateModel.mixtureInfo(aggregateId).trained);
const missingLink = gateModel.graph.edges[0];
assert(gateModel.removeEdge(edgeKey(missingLink)));
assert.equal(gateModel.mixtureInfo(aggregateId), null);
assert.equal(gateModel.setNodeField(aggregateId, 'mode', 'mixture').issue, 'mixture');
assert(gateModel.stepHistory(true));
assert.deepEqual(gateModel.snapshot(), trainedGraph);


// Directed HREN data flow uses actual channel names, and a delayed edge
// through memory is distinct from a combinational cycle.
const flowExperts=[
  {id:11,kind:'signal',inputs:['load'],labels:['heat']},
  {id:12,kind:'signal',inputs:['price'],labels:['budget']},
  {id:13,kind:'signal',inputs:['heat','budget'],labels:['risk']},
  {id:14,kind:'reply',inputs:[],labels:['<eos>','action']}
];
const automatic=buildFlowTemplate(flowExperts);
assert.equal(automatic.rounds,1);
assert(isFlowGraph(automatic,flowExperts));
const flowInput=automatic.nodes.find(n=>n.kind==='input').id;
const flowOutput=automatic.nodes.find(n=>n.kind==='output').id;
const nodeFor=id=>automatic.nodes.find(n=>n.expert===id).id;
const linked=(a,b)=>automatic.edges.some(e=>e.from===a&&e.to===b);
assert(linked(flowInput,nodeFor(11)));
assert(linked(flowInput,nodeFor(12)));
assert(linked(nodeFor(11),nodeFor(13)));
assert(linked(nodeFor(12),nodeFor(13)));
assert(!linked(flowInput,nodeFor(13)));
assert(linked(nodeFor(13),flowOutput));
assert(linked(nodeFor(14),flowOutput));
assert.deepEqual(externalFields(automatic,flowExperts),['load','price']);
assert.equal(buildTemplate('parallel',flowExperts),null);
const flowModel=new GraphModel(undefined,flowExperts);
const addFlow=(kind,expert)=>flowModel.addNode(kind,expert,{x:300,y:150}).node.id;
const source=addFlow('input'), heat=addFlow('expert',11), budget=addFlow('expert',12);
const memory=addFlow('memory'), risk=addFlow('expert',13), destination=addFlow('output');
assert.equal(flowModel.rounds,2);
assert(flowModel.flow&&flowModel.hasMemory);
assert(flowModel.connect(source,heat).edge);
assert(flowModel.connect(source,budget).edge);
assert(flowModel.connect(heat,risk).edge);
assert(flowModel.connect(budget,risk).edge);
assert(flowModel.connect(risk,memory).edge);
assert(flowModel.connect(memory,risk).edge);
assert(flowModel.connect(risk,destination).edge);
assert.equal(flowModel.connect(risk,heat).issue,'cycle');
assert.equal(flowModel.connect(source,memory).issue,'memory');
assert.equal(flowModel.connect(heat,memory).issue,'incoming');
assert.deepEqual(flowModel.inputFields(),['load','price']);
assert.deepEqual(flowModel.fieldsAt(memory),['risk']);
assert.equal(flowModel.setRounds(17).issue,'rounds');
assert.equal(flowModel.setRounds(6).changed,true);
const six=flowModel.snapshot();
assert(flowModel.stepHistory(true));
assert.equal(flowModel.rounds,2);
assert(flowModel.stepHistory(false));
assert.deepEqual(flowModel.snapshot(),six);
assert(flowModel.removeNode(memory));
assert.equal(flowModel.rounds,1);
assert(flowModel.stepHistory(true));
assert.equal(flowModel.rounds,6);
assert(flowModel.arrange());
for(const edge of flowModel.graph.edges.filter(e=>flowModel.findNode(e.to).kind!=='memory'))
  assert(flowModel.findNode(edge.from).x<flowModel.findNode(edge.to).x);
const mergeModel=new GraphModel(graphs.parallel,experts);
const mergeId=mergeModel.graph.nodes.find(n=>n.kind==='aggregate').id;
assert.equal(mergeModel.setNodeField(mergeId,'mode','merge').changed,true);
assert(mergeModel.flow);
assert.equal(mergeModel.rounds,1);
assert(mergeModel.stepHistory(true));
assert(!mergeModel.flow);
assert.deepEqual(mergeModel.snapshot(),graphs.parallel);

// Reply budgets are optional, survive layout/history, and reset to the
// engine's default without introducing a field on old graphs.
const replyModel=new GraphModel(automatic,flowExperts);
assert(replyModel.hasReply);
assert.equal(replyModel.replyTokens,64);
assert(!Object.hasOwn(replyModel.graph,'reply_tokens'));
assert.equal(replyModel.setReplyTokens(0).issue,'replyTokens');
assert.equal(replyModel.setReplyTokens(65).issue,'replyTokens');
assert.equal(replyModel.setReplyTokens(1.5).issue,'replyTokens');
assert.equal(replyModel.setReplyTokens(12).changed,true);
const replyVariant=replyModel.snapshot();
assert.equal(replyVariant.reply_tokens,12);
assert.equal(arrangeGraph(replyVariant).reply_tokens,12);
assert(replyModel.stepHistory(true));
assert.equal(replyModel.replyTokens,64);
assert(!Object.hasOwn(replyModel.graph,'reply_tokens'));
assert(replyModel.stepHistory(false));
assert.deepEqual(replyModel.snapshot(),replyVariant);
assert.equal(replyModel.setReplyTokens(64).changed,true);
assert(!Object.hasOwn(replyModel.graph,'reply_tokens'));
assert(replyModel.stepHistory(true));
assert.equal(replyModel.replyTokens,12);
assert(!mergeModel.hasReply);
assert.equal(mergeModel.setReplyTokens(12).issue,'replyTokens');

// Named variants persist topology snapshots and never replace the model's
// shared expert metadata. Loading and undo use the ordinary graph history.
async function testVariants() {
  let records = [];
  let rejectNext = false;
  let delay = null;
  let calls = 0;
  const variants = new TopologyVariants([], async (name, graph) => {
    calls++;
    assert.deepEqual(Object.keys(graph).sort(), ['edges', 'nodes']);
    if (delay) await delay;
    if (rejectNext) throw new Error('test save error');
    const next = {name, graph};
    const index = records.findIndex(entry => entry.name === name);
    if (index >= 0) records[index] = next;
    else records.push(next);
    return records;
  }, async name => {
    if (rejectNext) throw new Error('test remove error');
    records = records.filter(entry => entry.name !== name);
    return records;
  });
  assert.equal(variants.saveIssue(''), 'variantName');
  assert.equal(variants.saveIssue('   '), 'variantName');
  assert.equal(variants.saveIssue('x'.repeat(65)), 'variantNameInvalid');
  assert.equal(variants.saveIssue('a\tb'), 'variantNameInvalid');
  assert.equal((await variants.save('Parallel', trainedGraph)).issue, undefined);
  assert.deepEqual(variants.find('Parallel').graph, trainedGraph);
  assert(Object.isFrozen(variants.find('Parallel').graph));
  assert.equal((await variants.save('parallel', graphs.sequential)).issue, undefined);
  assert.equal(variants.entries.length, 2);
  assert.equal((await variants.save(' Parallel ', dense)).issue, undefined);
  assert.equal(variants.entries.length, 2);
  assert.deepEqual(variants.find('Parallel').graph, dense);
  const loaded = new GraphModel(trainedGraph, labeled, learned);
  assert(loaded.replace(variants.find('parallel').graph));
  assert.deepEqual(loaded.snapshot(), graphs.sequential);
  assert(loaded.stepHistory(true));
  assert.deepEqual(loaded.snapshot(), trainedGraph);
  assert.equal(loaded.mixtureInfo(aggregateId).trained, true);
  for (let i = variants.entries.length; i < VARIANT_LIMIT; i++)
    assert.equal((await variants.save('Variant ' + i, dense)).issue, undefined);
  assert.equal(variants.entries.length, 6);
  assert.equal((await variants.save('Seventh', dense)).issue, 'variantLimit');
  assert.equal((await variants.save('Parallel', trainedGraph)).issue, undefined);
  assert.deepEqual(variants.find('Parallel').graph, trainedGraph);
  assert.equal((await variants.remove('parallel')).issue, undefined);
  assert(!variants.find('parallel'));
  assert(variants.find('Parallel'));
  assert.equal(variants.entries.length, 5);
  assert.equal((await variants.remove('absent')).issue, 'variantMissing');
  rejectNext = true;
  await assert.rejects(variants.save('Rejected', dense), /test save error/);
  await assert.rejects(variants.remove('Parallel'), /test remove error/);
  assert.equal(variants.entries.length, 5);
  assert(!variants.busy);
  rejectNext = false;
  let release;
  delay = new Promise(resolve => { release = resolve; });
  const pending = variants.save('Last', dense);
  assert(variants.busy);
  const before = calls;
  assert.equal((await variants.save('Duplicate', dense)).issue, 'variantBusy');
  assert.equal((await variants.remove('Parallel')).issue, 'variantBusy');
  assert.equal(calls, before);
  release();
  assert.equal((await pending).issue, undefined);
  assert(!variants.busy);
  assert.equal(variants.entries.length, 6);
}
testVariants().then(() => {
  console.log('All five UI templates match the Rust fixtures; graph operations, history, variants and dense mixture passed.');
}).catch(error => {
  console.error(error);
  process.exitCode = 1;
});
