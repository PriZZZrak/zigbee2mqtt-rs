'use strict';
// Extends a device file defines for itself, named like the exported ones:
//
// * `*Extend` functions and objects (`const lockExtend = (meta = {}, ..) => ({..})` in yale.js,
//   `heimanExtend.radarDelayTime(..)`): every call site goes through wrapAll, named
//   `<file>.<function>` (`yale.lockExtend`) or `<file>.<object>.<member>`;
// * any other top-level function or object member called as an element of a definition's
//   `extend: [..]` (`sr260()` in control4.js, `mLocal.poll()`, `inovelli.m.light()`,
//   `...osThermostat(..)`) is `<file>.<name>` (`control4.sr260`, `livolo.mLocal.poll`), for a
//   result nothing named yet: a local helper returning an `m.*` extend as it is keeps the `m.*`
//   name. Only the elements' calls are rewritten, so the sources dumped (converters,
//   configure) stay as they are;
// * a top-level constant holding an extend, or an array of them (`...haloCommonExtend`), is
//   named after the constant once the file has loaded.
//
// The extends of an array a call returns are named with their index (`part`). These local
// extends also carry what they add (`adds`) and the function's `source`.
const fs = require('node:fs');
const Module = require('node:module');
const path = require('node:path');
const { definitionsOf, devicesDir } = require('../herdsman');
const { isExtend, record, recordArray, wrapAll } = require('./record');

// what the rewritten `*Extend` call sites call
global.__dumpLocalExtend = (prefix, k, f) => {
  const o = { [k]: f };
  wrapAll(o, prefix);
  return o[k];
};

// what the rewritten calls of `extend` elements call: `f` on `self`, naming an unnamed result
global.__dumpLocalCall = (name, f, self) =>
  function (...args) {
    const r = f.apply(self, args);
    if (r && typeof r === 'object') {
      const source = String(f);
      if (!r.__call && !Array.isArray(r)) {
        record(r, name, args, undefined, source);
      }
      recordArray(r, name, args, source);
    }
    return r;
  };

/** The functions and constants a device file declares at its top level (not its imports). */
function topLevelNames(src) {
  const names = new Set();
  for (const m of src.matchAll(
    /^(?:(?:async\s+)?function\*?\s+(\w+)|(?:const|let|var)\s+(\w+)\s*=\s*(.*))/gm,
  )) {
    if (m[3] !== undefined && /^(?:__import\w*\()?require\(/.test(m[3])) {
      continue;
    }
    names.add(m[1] ?? m[2]);
  }
  return [...names].filter((n) => !n.startsWith('__') && n !== 'exports');
}

/** Skips the string starting at `i`; the index of its closing quote. */
function stringEnd(src, i) {
  const q = src[i];
  let j = i + 1;
  while (j < src.length && src[j] !== q) j += src[j] === '\\' ? 2 : 1;
  return j;
}

/** The positions at nesting depth 0 inside each `extend: [..]` of the file. */
function extendElementPositions(src) {
  const top = new Set();
  for (const m of src.matchAll(/\bextend: \[/g)) {
    let depth = 0;
    for (let j = m.index + m[0].length; j < src.length; j++) {
      const c = src[j];
      if (c === '"' || c === "'" || c === '`') {
        j = stringEnd(src, j);
      } else if (c === '/' && src[j + 1] === '/') {
        j = src.indexOf('\n', j);
        if (j < 0) break;
      } else if ('([{'.includes(c)) {
        depth++;
      } else if (')]}'.includes(c)) {
        if (depth === 0) break; // the array's `]`
        depth--;
      } else if (depth === 0) {
        top.add(j);
      }
    }
  }
  return top;
}

/** The source with the `extend` elements' calls of local names going through `__dumpLocalCall`. */
function rewriteElementCalls(src, prefix, names) {
  if (!names.length) return src;
  const top = extendElementPositions(src);
  const call = new RegExp(
    `(?<![\\w.$])(${names.join('|')})((?:\\.\\w+)*)\\(`,
    'g',
  );
  let out = '';
  let last = 0;
  for (const m of src.matchAll(call)) {
    if (!top.has(m.index)) continue;
    const [, name, members] = m;
    const self = members
      ? name + members.slice(0, members.lastIndexOf('.'))
      : 'undefined';
    out +=
      src.slice(last, m.index) +
      `__dumpLocalCall(${JSON.stringify(prefix + name + members)}, ${name}${members}, ${self})(`;
    last = m.index + m[0].length;
  }
  return out + src.slice(last);
}

/** The source with every call of a `*Extend` function or object member wrapped. */
function rewriteExtendCalls(src, prefix, locals) {
  let out = src;
  for (const k of locals) {
    out = out.replace(
      new RegExp(`(?<![\\w.$])(?<!function\\s+)${k}\\(`, 'g'),
      `__dumpLocalExtend(${JSON.stringify(prefix)}, ${JSON.stringify(k)}, ${k})(`,
    );
    out = out.replace(
      new RegExp(`(?<![\\w.$])${k}\\.(\\w+)\\(`, 'g'),
      (_, f) =>
        `__dumpLocalExtend(${JSON.stringify(prefix + k + '.')}, ${JSON.stringify(f)}, ${k}.${f})(`,
    );
  }
  return out;
}

/** Names the top-level constants holding extends, or arrays of them, nothing named yet. */
function nameConstants(locals, prefix) {
  for (const [k, v] of Object.entries(locals)) {
    if (Array.isArray(v)) recordArray(v, prefix + k, [], '');
    else if (isExtend(v) && !v.__call) record(v, prefix + k, [], undefined, '');
  }
}

/** The definitions of a device file, its local extends recording their calls. */
function loadRecorded(file) {
  const full = path.join(devicesDir, file);
  const src = fs.readFileSync(full, 'utf8');
  const names = topLevelNames(src);
  const extendNames = [
    ...src.matchAll(/^(?:const|function) (\w*Extend)\b/gm),
  ].map((m) => m[1]);
  const others = names.filter((n) => !extendNames.includes(n));
  const prefix = file.replace(/\.js$/, '') + '.';
  // the top-level bindings, read once the file has run
  const bindings = names
    .map((n) => `${n}: typeof ${n} === "undefined" ? undefined : ${n}`)
    .join(', ');
  const out =
    rewriteExtendCalls(
      rewriteElementCalls(src, prefix, others),
      prefix,
      extendNames,
    ) + `\n;globalThis.__dumpLocals = { ${bindings} };\n`;
  const mod = new Module(full, module);
  mod.filename = full;
  mod.paths = Module._nodeModulePaths(path.dirname(full));
  mod._compile(out, full);
  const locals = globalThis.__dumpLocals ?? {};
  delete globalThis.__dumpLocals;
  nameConstants(locals, prefix);
  return definitionsOf(mod.exports);
}

module.exports = { extendElementPositions, loadRecorded, topLevelNames };
