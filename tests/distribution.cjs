// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

// Offline checks for public release metadata and the assets compiled into Studio.
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const read = file => fs.readFileSync(path.join(__dirname, '..', file), 'utf8');
const cargo = read('Cargo.toml');
const version = cargo.match(/^version = "([^"]+)"$/m)[1];
const credit = read('COPYRIGHT').split(/\r?\n/)[0];
const license = read('LICENSE');
const notices = read('THIRD-PARTY-NOTICES.txt');
assert.match(credit, /^Copyright \(c\) \d{4} .*me@olegfed\.ru/);
const expression = 'GPL-3.0-only OR LicenseRef-HREN-Commercial';
assert.ok(cargo.includes('license = "' + expression + '"'));
assert.ok(read('COPYRIGHT').includes('SPDX-License-Identifier: ' + expression));
assert.ok(read('LICENSES/LicenseRef-HREN-Commercial.txt').includes('me@olegfed.ru'));
assert.ok(license.includes('Version 3, 29 June 2007') && license.includes('END OF TERMS AND CONDITIONS'));
assert.match(read('CITATION.cff'), /^license: GPL-3\.0-only$/m);
assert.ok(read('CITATION.cff').includes('version: ' + version));
for (const file of ['README.md', 'README.ru.md', 'docs/release.md', 'AUTHORS.md']) {
  const text = read(file);
  assert.ok(text.includes(credit.replaceAll('<','&lt;').replaceAll('>','&gt;')), file);
  assert.ok(text.includes('GPLv3') && text.includes('COMMERCIAL.md'), file);
  assert.doesNotMatch(text, /license pending|decision pending|лицензия ещё не установлена/i);
}
assert.ok(notices.includes('HREN Studio ' + version));
const lock = read('Cargo.lock');
const inventory = read('docs/dependencies.csv').trimEnd().split(/\r?\n/).slice(1);
assert.equal(inventory.length, (lock.match(/^checksum = /gm) || []).length);
let windows = 0;
for (const row of inventory) {
  const [name, ver, registry, checksum] = row.split(',');
  assert.equal(registry, 'crates.io');
  const pkg = lock.split('[[package]]').find(p =>
    p.includes('name = "' + name + '"') && p.includes('version = "' + ver + '"'));
  assert.ok(pkg && pkg.includes('checksum = "' + checksum + '"'), name);
  if (!row.includes(',Windows,')) continue;
  assert.ok(!row.includes('NOASSERTION') && notices.includes('\n' + name + '-' + ver + '    '), name);
  windows++;
}
assert.ok(windows > 0);
for (const match of notices.matchAll(/^  \[(\d+)\] /gm)) {
  assert.ok(notices.includes('\n[' + match[1] + ']\n'), match[1]);
}
console.log('Public metadata and license index verified for ' + windows + ' Windows dependencies.');
