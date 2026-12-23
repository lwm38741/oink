// Verify the retained upstream inventory and its texts in source or in an assembled bundle.
import { readFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { join } from 'node:path';
import assert from 'node:assert/strict';
const read = file => readFileSync(join(process.argv[2] ?? '.', file));
const { components } = JSON.parse(read('third-party-licenses.json'));
assert(components.length);
const texts = new Set();
for (const entry of components) {
  for (const {path, sha256} of entry.licenseFiles ?? []) {
    assert(path.startsWith('licenses/') && !path.split('/').includes('..'));
    assert.equal(createHash('sha256').update(read(path)).digest('hex'), sha256, path);
    texts.add(path);
  }
}
assert(texts.size);
for (const path of ['LICENSE', 'LICENSE-ADDITIONAL-TERMS.md', 'THIRD_PARTY_LICENSES.md']) assert(read(path).length);
assert.match(read('NOTICE').toString(), /KVM Lite.*modified build[\s\S]*Oink v0\.3\.7/);
console.log('Verified', texts.size, 'retained upstream notice files');
