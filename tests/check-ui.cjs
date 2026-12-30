// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

'use strict';
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const {execFileSync} = require('node:child_process');
const root = path.resolve(__dirname, '..');
const run = (...args) => execFileSync(process.execPath, args, {cwd:root, stdio:'inherit'});
const desktop = fs.readFileSync(path.join(root, 'src/desktop.rs'),'utf8');
for (const dir of ['ui', 'tests']) {
  for (const name of fs.readdirSync(path.join(root, dir))) {
    if (!/\.[cm]?js$/.test(name)) continue;
    run('--check', path.join(dir,name));
    if (dir === 'ui') {
      assert.ok(desktop.includes('"/'+name+'"') && desktop.includes('../ui/'+name),
        name + ' needs a bundled desktop route');
    }
  }
}
run('tests/templates.cjs');
run('--test', 'tests/view-model.test.mjs');
run('tests/distribution.cjs');
