// Resolver and CommonJS rows: one JSON line per behaviour, compared with Node's output
// in node.out. Error codes are Rust tests: a failed dynamic import has one code in the
// engine.

import { readFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { name as scoped } from '@scope/pkg';
import { name as scopedSub } from '@scope/pkg/sub';
import { where as hoisted } from 'dep';
import { picked as fallbackPicked } from 'fallback';
import legacy from 'legacy';
import { identity as linked } from 'link-pkg';
import { picked as defaultFirst } from 'order-default';
import { picked as importFirst } from 'order-import';
import { picked as feature } from 'patterns/features/f';
import { picked as longerKey } from 'patterns/p/x.js';
import { condition as sugar } from 'sugar';
import { where as nested } from 'user';
import { text as invalidUtf8 } from 'utf8bad/esm.js';
import { name as hashCondition } from '#cond';
import { where as hashDep } from '#dep';
import { name as hashPattern } from '#pat/a';
import { name as rel } from '#rel';
import cycle from './cjs/cycle-a.js';
import entry, { leaf as namedLeaf } from './cjs/entry.js';
import requireErrors from './cjs/errors.js';
import * as leafNamespace from './cjs/leaf.js';
import typed from './cjsdir/typed.js';
import data from './data.json' with { type: 'json' };
import { name as fromDefault } from './lib/default.js';
import { identity as real } from './real-pkg/index.js';

const row = (name, value) => console.log(JSON.stringify({ row: name, value }));

// Bare packages and exports.
row('packages.nestedOverHoisted', [nested, hoisted]);
row('packages.scoped', [scoped, scopedSub]);
row('exports.arrayFallback', fallbackPicked);
row('exports.conditionOrder', [defaultFirst, importFirst]);
row('exports.patternTieBreak', longerKey);
row('exports.pattern', feature);
row('exports.conditionsWithoutDotKeys', sugar);
row('packages.legacyMainWithoutExtension', legacy.legacy);
row('packages.symlinkIsOneInstance', linked === real);

// imports.
row('imports.relative', rel);
row('imports.bare', hashDep);
row('imports.pattern', hashPattern);
row('imports.conditions', [hashCondition, fromDefault]);

// Formats.
row('format.typeCommonjs', typed.format);
row('format.json', data.value);
row('format.invalidUtf8', invalidUtf8.charCodeAt(0));

// Module identity and import.meta.
{
  const first = await import('./lib/rel.js');
  const second = await import('./lib/rel.js');
  row('identity.dynamicImportTwice', first === second);
}
row('meta', [
  import.meta.filename === fileURLToPath(import.meta.url),
  import.meta.dirname === path.dirname(import.meta.filename),
  path.basename(import.meta.filename),
  import.meta.resolve('./lib/rel.js') ===
    new URL('./lib/rel.js', import.meta.url).href,
  path.relative(import.meta.dirname, fileURLToPath(import.meta.resolve('dep'))),
]);
row('topLevelAwait', await Promise.resolve('awaited'));

// Wasm through fs and as an ES module.
{
  const bytes = readFileSync(path.join(import.meta.dirname, 'add.wasm'));
  const instance = new WebAssembly.Instance(new WebAssembly.Module(bytes));
  const { add } = await import('./add.wasm');
  row('wasm', [instance.exports.add(2, 3), add(4, 5)]);
}

// CommonJS.
row('cjs.cycle', [cycle.loaded, cycle.bSawLoaded]);
row('cjs.entry', entry);
row('cjs.namedFromReexport', namedLeaf ?? 'absent');
row('cjs.namespaceKeys', Object.keys(leafNamespace));
row('cjs.importAndRequireShare', entry.leafModule === leafNamespace.default);
row('cjs.requireErrors', requireErrors);
