// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

const assert = require('node:assert/strict');
const fs = require('node:fs');
const { buildTemplate, arrangeGraph, connectionIssue } = require('../ui/builder.js');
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
const file=__dirname+'/graphs.json';
if(process.argv.includes('--write')) fs.writeFileSync(file,JSON.stringify(graphs,null,2)+'\n');
else assert.deepEqual(JSON.parse(fs.readFileSync(file,'utf8')),graphs);
console.log('All five UI templates match the Rust fixtures.');
