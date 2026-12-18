'use strict';
// Recording extend calls: each wrapped function's result remembers its call (`__call`: name,
// arguments, and the m.* call a vendor wrapper returned as it is) and what it returned
// (`__snap`), so a wrapper changing the result afterwards shows as MUTATED (mutated.js).
const { distFiles, requireDist } = require('../herdsman');
const { SNAPSHOT_FIELDS, mutated } = require('./mutated');

/**
 * Replaces the functions of `obj` by recording ones named `<prefix><key>`; with `unnamedOnly`,
 * they name only a result nothing named yet (an `m.*` extend returned as it is keeps its name).
 */
function wrapAll(obj, prefix, unnamedOnly = false) {
  for (const k of Object.keys(obj)) {
    const f = obj[k];
    if (typeof f !== 'function') continue;
    obj[k] = function (...args) {
      const r = f.apply(this, args);
      if (r && typeof r === 'object') {
        if (!(unnamedOnly && r.__call)) record(r, prefix + k, args);
        recordArray(r, prefix + k, args);
      }
      return r;
    };
    // the function's own source, for a definition using it as it is
    // (`onEvent: readInitialBatteryState`)
    Object.defineProperty(obj[k], '__source', {
      value: String(f),
      enumerable: false,
    });
  }
}

/** An object a definition's `extend` list could hold (a modern extend's fields), not a definition. */
function isExtend(v) {
  return (
    !!v &&
    typeof v === 'object' &&
    !Array.isArray(v) &&
    !('model' in v) &&
    (v.isModernExtend === true ||
      ['fromZigbee', 'toZigbee', 'exposes', 'configure', 'onEvent'].some(
        (k) => k in v,
      ))
  );
}

/**
 * Names the extends of an array (a function returning several, spread into `extend`) that
 * nothing named yet: the call's name, with their index as `part`.
 */
function recordArray(r, name, args, source) {
  if (!Array.isArray(r)) return;
  r.forEach((x, i) => {
    if (isExtend(x) && !x.__call) record(x, name, args, i, source);
  });
}

/**
 * Remembers on `r` the call that returned it (`part`: its index in the array the call returned;
 * `source`: the function's source, for a device file's own extends).
 */
function record(r, name, args, part, source) {
  if (!Object.isExtensible(r)) return; // frozen: stays unnamed
  // a vendor wrapper returning an m.* result as it is (lumi.lumiCurtainSpeed ->
  // m.numeric({...})): that inner call describes the extend too (an object exported under
  // two names is wrapped twice: keep the first wrap's inner)
  const inner =
    r.__call && !mutated(r)
      ? r.__call.name === name
        ? r.__call.inner
        : r.__call
      : undefined;
  Object.defineProperty(r, '__call', {
    value: { name, args, inner, part, source },
    enumerable: false,
    configurable: true,
  });
  // what the call returned: a wrapper changing it afterwards (local extends replacing the
  // exposes / converters of an m.* result) makes the recorded call wrong
  const snap = {};
  for (const f of SNAPSHOT_FIELDS) {
    snap[f] = Array.isArray(r[f]) ? [...r[f]] : r[f];
  }
  snap.meta = JSON.stringify(r.meta ?? null);
  Object.defineProperty(r, '__snap', {
    value: snap,
    enumerable: false,
    configurable: true,
  });
}

/**
 * The vendor libraries' extends, named by their call: their modern extend objects
 * (lumi.lumiModernExtend, ...) and the extends exported as plain functions (ikea.ikeaBattery).
 */
function wrapVendorLibraries() {
  for (const f of distFiles('lib')) {
    let mod;
    try {
      mod = requireDist(`lib/${f}`);
    } catch {
      continue;
    }
    const name = f.replace(/\.js$/, '');
    if (name === 'tuya' || name === 'modernExtend') continue;
    for (const [k, v] of Object.entries(mod)) {
      if (!v || typeof v !== 'object' || Array.isArray(v)) continue;
      if (/extend$/i.test(k)) {
        wrapAll(v, `${name}.`);
      } else if (
        Object.getPrototypeOf(v) === Object.prototype &&
        !['convert', 'convertSet', 'convertGet', 'cluster', 'key'].some(
          (f) => f in v,
        )
      ) {
        // other objects of functions (`inovelli.m`, `philips.m`; not a converter): what they
        // return unnamed
        wrapAll(v, `${name}.${k}.`, true);
      }
    }
    // device files call them through the module object (`(0, ikea_1.ikeaBattery)()`), so
    // replacing the export names them too
    const fns = {};
    for (const [k, v] of Object.entries(mod)) {
      if (typeof v === 'function' && !/^[A-Z]/.test(k)) fns[k] = v;
    }
    wrapAll(fns, `${name}.`);
    for (const k of Object.keys(fns)) {
      try {
        mod[k] = fns[k];
      } catch {
        // a getter-only export stays unnamed
      }
    }
  }
}

module.exports = {
  isExtend,
  record,
  recordArray,
  wrapAll,
  wrapVendorLibraries,
};
