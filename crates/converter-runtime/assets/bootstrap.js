"use strict";
// Minimal CommonJS loader + host shims for the engine feasibility study.
// This is NOT a production runtime: it exists to execute the real upstream
// converter package inside a candidate engine and expose the same scenario
// shapes as tools/bench/runner.mjs.

(function () {
  var root = globalThis.__root;
  var externalPaths = (function () {
    var value = globalThis.__external;
    try {
      var parsed = JSON.parse(value);
      if (Array.isArray(parsed)) return parsed.filter(function (entry) { return !!entry; });
      if (typeof parsed === "string" && parsed) return [parsed];
    } catch (error) {}
    return value ? [value] : [];
  })();
  var externalByName = Object.create(null);
  var externalLoadOrder = [];
  var externalInitialized = false;
  var zclPath = globalThis.__zclPath;
  var herdsmanRoot = globalThis.__herdsmanRoot;
  var moduleCache = Object.create(null);
  var modelsIndex = null;
  var definitionCache = Object.create(null);
  var preparedCache = Object.create(null);

  function dirname(path) {
    var index = path.lastIndexOf("/");
    return index <= 0 ? "/" : path.slice(0, index);
  }
  function basename(path) {
    var index = path.lastIndexOf("/");
    return index < 0 ? path : path.slice(index + 1);
  }
  function normalizePath(path) {
    var absolute = path.charAt(0) === "/";
    var parts = path.split("/");
    var out = [];
    for (var i = 0; i < parts.length; i++) {
      var part = parts[i];
      if (!part || part === ".") continue;
      if (part === "..") { if (out.length) out.pop(); continue; }
      out.push(part);
    }
    return (absolute ? "/" : "") + out.join("/");
  }
  function join() {
    var parts = [];
    for (var i = 0; i < arguments.length; i++) {
      if (arguments[i]) parts.push(arguments[i]);
    }
    return normalizePath(parts.join("/"));
  }
  function exists(path) {
    try {
      return __fileExists(path);
    } catch (error) {
      return false;
    }
  }
  function resolveFile(base) {
    var candidates = [base, base + ".js", base + ".json", join(base, "index.js")];
    for (var i = 0; i < candidates.length; i++) {
      if (exists(candidates[i])) return candidates[i];
    }
    return null;
  }

  // ---- tiny Buffer -------------------------------------------------------
  class Buffer extends Uint8Array {
    static from(value, encoding) {
      if (typeof value === "string") return new Buffer(encodeUtf8(value));
      if (value instanceof Uint8Array) return new Buffer(value);
      if (Array.isArray(value)) return new Buffer(value);
      if (value && value.type === "Buffer" && Array.isArray(value.data)) {
        return new Buffer(value.data);
      }
      throw new Error("Buffer.from: unsupported input");
    }
    static alloc(size) {
      return new Buffer(size);
    }
    static isBuffer(value) {
      return value instanceof Buffer;
    }
    toString(encoding) {
      return decodeUtf8(this);
    }
    readUIntBE(offset, length) {
      var value = 0;
      for (var i = 0; i < length; i++) value = value * 256 + this[offset + i];
      return value;
    }
  }

  function encodeUtf8(text) {
    var bytes = [];
    for (var i = 0; i < text.length; i++) {
      var code = text.charCodeAt(i);
      if (code < 0x80) bytes.push(code);
      else if (code < 0x800) bytes.push(0xc0 | (code >> 6), 0x80 | (code & 63));
      else if (code >= 0xd800 && code < 0xdc00) {
        var next = text.charCodeAt(++i);
        var cp = 0x10000 + ((code - 0xd800) << 10) + (next - 0xdc00);
        bytes.push(0xf0 | (cp >> 18), 0x80 | ((cp >> 12) & 63), 0x80 | ((cp >> 6) & 63), 0x80 | (cp & 63));
      } else bytes.push(0xe0 | (code >> 12), 0x80 | ((code >> 6) & 63), 0x80 | (code & 63));
    }
    return bytes;
  }
  function decodeUtf8(bytes) {
    var out = "";
    for (var i = 0; i < bytes.length; ) {
      var b = bytes[i++];
      if (b < 0x80) out += String.fromCharCode(b);
      else if (b < 0xe0) out += String.fromCharCode(((b & 31) << 6) | (bytes[i++] & 63));
      else if (b < 0xf0) out += String.fromCharCode(((b & 15) << 12) | ((bytes[i++] & 63) << 6) | (bytes[i++] & 63));
      else {
        var cp = ((b & 7) << 18) | ((bytes[i++] & 63) << 12) | ((bytes[i++] & 63) << 6) | (bytes[i++] & 63);
        cp -= 0x10000;
        out += String.fromCharCode(0xd800 + (cp >> 10), 0xdc00 + (cp & 1023));
      }
    }
    return out;
  }

  var TextEncoderImpl = typeof TextEncoder !== "undefined" ? TextEncoder : class {
    encode(text) { return new Uint8Array(encodeUtf8(text)); }
  };
  var TextDecoderImpl = typeof TextDecoder !== "undefined" ? TextDecoder : class {
    decode(bytes) { return decodeUtf8(bytes); }
  };

  // ---- Zcl shim from a JSON snapshot of zigbee-herdsman ------------------
  var zcl = JSON.parse(globalThis.__zclJson || __readFile(zclPath));
  var clusterCache = Object.create(null);
  zcl.Utils = {
    getCluster: function (name, manufacturerCode, customClusters) {
      perf.getCluster = (perf.getCluster || 0) + 1;
      if (!manufacturerCode && !customClusters && clusterCache[name]) return clusterCache[name];
      if (customClusters && customClusters[name]) return customClusters[name];
      var cluster = zcl.Clusters[name];
      if (!cluster) {
        var wanted = typeof name === "number" ? name : Number(name);
        for (var key in zcl.Clusters) {
          if (zcl.Clusters[key].ID === wanted) { cluster = zcl.Clusters[key]; break; }
        }
      }
      if (!cluster) {
        var fallbackId = Number(name);
        if (!Number.isNaN(fallbackId)) {
          return { name: String(name), ID: fallbackId, attributes: {}, commands: {}, commandsResponse: {} };
        }
        throw new Error("Unknown cluster " + String(name));
      }
      if (!manufacturerCode && !customClusters) clusterCache[name] = cluster;
      return cluster;
    },
    getClusterAttribute: function (clusterName, attributeName) {
      var cluster = zcl.Utils.getCluster(clusterName);
      var attribute = cluster.attributes[attributeName];
      if (!attribute) throw new Error("Unknown attribute " + clusterName + "." + attributeName);
      return attribute;
    },
  };

  // ---- builtins ----------------------------------------------------------
  function assert(value, message) {
    if (!value) throw new Error(message || "Assertion failed");
  }
  assert.ok = assert;
  assert.fail = function (message) { throw new Error(message || "Assertion failed"); };
  assert.strictEqual = function (a, b, message) {
    if (a !== b) throw new Error(message || "strictEqual failed");
  };
  assert.deepStrictEqual = function (a, b, message) {
    if (JSON.stringify(a) !== JSON.stringify(b)) throw new Error(message || "deepStrictEqual failed");
  };
  assert.ifError = function (value) { if (value) throw value; };
  assert.default = assert;

  function parseVersion(value) {
    var match = /^(\d+)\.(\d+)\.(\d+)/.exec(String(value));
    return match ? [Number(match[1]), Number(match[2]), Number(match[3])] : null;
  }
  function compareVersion(a, b) {
    var left = parseVersion(a) || [0, 0, 0];
    var right = parseVersion(b) || [0, 0, 0];
    for (var i = 0; i < 3; i++) {
      if (left[i] !== right[i]) return left[i] < right[i] ? -1 : 1;
    }
    return 0;
  }
  var semver = {
    valid: function (value) { return parseVersion(value) ? String(value) : null; },
    gt: function (a, b) { return compareVersion(a, b) > 0; },
    gte: function (a, b) { return compareVersion(a, b) >= 0; },
    lt: function (a, b) { return compareVersion(a, b) < 0; },
    lte: function (a, b) { return compareVersion(a, b) <= 0; },
    satisfies: function (value, range) { return compareVersion(value, String(range).replace(/[^0-9.]/g, "")) >= 0; },
  };

  var pathShim = { join: join, dirname: dirname, basename: basename, extname: function (p) {
    var b = basename(p); var i = b.lastIndexOf("."); return i <= 0 ? "" : b.slice(i);
  }, resolve: function () { return join.apply(null, arguments); }, sep: "/" };

  var utilShim = {
    TextEncoder: TextEncoderImpl,
    TextDecoder: TextDecoderImpl,
    inspect: function (value) { try { return JSON.stringify(value); } catch (e) { return String(value); } },
    format: function () { return Array.prototype.join.call(arguments, " "); },
    promisify: function (fn) {
      return function () {
        var args = Array.prototype.slice.call(arguments);
        var self = this;
        return new Promise(function (resolve, reject) {
          args.push(function (error, value) { error ? reject(error) : resolve(value); });
          fn.apply(self, args);
        });
      };
    },
  };

  // Herdsman imports `node:crypto` from its ZCL utils at module load. Converters
  // do not use AES/random bytes directly, so expose a resolver-compatible shim
  // that fails explicitly if a converter ever calls an unsupported primitive.
  var cryptoShim = {
    createCipheriv: function () {
      throw new Error("crypto.createCipheriv is not supported by the converter host");
    },
    randomBytes: function () {
      throw new Error("crypto.randomBytes is not supported by the converter host");
    },
  };
  var zclModule = Object.assign({}, zcl, { Zcl: zcl });

  // ---- module shims used by herdsman converter/adapter code ---------------
  function EventEmitter() {
    this._events = Object.create(null);
    this._maxListeners = undefined;
  }
  EventEmitter.prototype.addListener = EventEmitter.prototype.on = function (name, fn) {
    var list = this._events[name] || (this._events[name] = []);
    list.push(fn);
    return this;
  };
  EventEmitter.prototype.once = function (name, fn) {
    var self = this;
    function wrapper() {
      self.removeListener(name, wrapper);
      return fn.apply(self, arguments);
    }
    wrapper.listener = fn;
    return this.on(name, wrapper);
  };
  EventEmitter.prototype.removeListener = EventEmitter.prototype.off = function (name, fn) {
    var list = this._events[name];
    if (!list) return this;
    this._events[name] = list.filter(function (entry) {
      return entry !== fn && entry.listener !== fn;
    });
    return this;
  };
  EventEmitter.prototype.removeAllListeners = function (name) {
    if (name === undefined) this._events = Object.create(null);
    else delete this._events[name];
    return this;
  };
  EventEmitter.prototype.emit = function (name) {
    var args = Array.prototype.slice.call(arguments, 1);
    var list = this._events[name];
    if (!list) return false;
    list.slice().forEach(function (fn) { fn.apply(this, args); }, this);
    return true;
  };
  EventEmitter.prototype.listenerCount = function (name) {
    return (this._events[name] || []).length;
  };
  EventEmitter.prototype.eventNames = function () { return Object.keys(this._events); };
  EventEmitter.prototype.setMaxListeners = function (value) { this._maxListeners = value; return this; };
  EventEmitter.defaultMaxListeners = 10;
  EventEmitter.once = function (emitter, name) {
    return new Promise(function (resolve) {
      emitter.once(name, function () { resolve(Array.prototype.slice.call(arguments)); });
    });
  };

  function deepEqual(a, b) {
    if (a === b) return true;
    if (a && b && typeof a === "object" && typeof b === "object" && a instanceof Date && b instanceof Date) {
      return a.getTime() === b.getTime();
    }
    if (!a || !b || typeof a !== "object" || typeof b !== "object") return false;
    if (Array.isArray(a) !== Array.isArray(b)) return false;
    var left = Object.keys(a);
    var right = Object.keys(b);
    if (left.length !== right.length) return false;
    for (var i = 0; i < left.length; i++) {
      var key = left[i];
      if (!Object.prototype.hasOwnProperty.call(b, key) || !deepEqual(a[key], b[key])) return false;
    }
    return true;
  }
  var fastDeepEqual = { __esModule: true, default: deepEqual, equal: deepEqual };

  function debounce(fn, wait, immediate) {
    var timer = null;
    function debounced() {
      var self = this;
      var args = arguments;
      if (timer) clearTimeout(timer);
      if (immediate && !timer) fn.apply(self, args);
      timer = setTimeout(function () {
        timer = null;
        if (!immediate) fn.apply(self, args);
      }, wait || 0);
      return debounced;
    }
    debounced.cancel = function () { if (timer) clearTimeout(timer); timer = null; };
    debounced.flush = function () { if (timer) { clearTimeout(timer); timer = null; fn(); } };
    return debounced;
  }

  function unsupportedModule(name) {
    var proxy;
    var handler = {
      get: function (_target, property) {
        if (property === "__esModule") return true;
        if (property === "default") return proxy;
        if (property === "then") return undefined;
        return function () {
          throw new Error(name + "." + String(property) + " is not supported by the converter host");
        };
      },
    };
    proxy = new Proxy(function () {
      throw new Error(name + " is not supported by the converter host");
    }, handler);
    return proxy;
  }

  var osShim = {
    platform: function () { return "linux"; },
    arch: function () { return "arm64"; },
    hostname: function () { return "router"; },
    tmpdir: function () { return "/tmp"; },
    homedir: function () { return "/tmp"; },
    EOL: "\n",
    cpus: function () { return []; },
    totalmem: function () { return 512 * 1024 * 1024; },
    freemem: function () { return 128 * 1024 * 1024; },
    networkInterfaces: function () { return {}; },
  };
  var urlShim = {
    URL: typeof URL !== "undefined" ? URL : undefined,
    URLSearchParams: typeof URLSearchParams !== "undefined" ? URLSearchParams : undefined,
    fileURLToPath: function () { throw new Error("url.fileURLToPath is not supported by the converter host"); },
    pathToFileURL: function () { throw new Error("url.pathToFileURL is not supported by the converter host"); },
  };
  var perfHooksShim = { performance: { now: function () { return Date.now(); } } };

  var builtins = {
    "zigbee-herdsman": { Zcl: zcl, ZSpec: {}, getTimeClusterAttributes: function () {
      return {
        time: Math.round((Date.now() - Date.UTC(2000, 0, 1)) / 1000),
        timeZone: -new Date().getTimezoneOffset() * 60,
        dstStart: 4294967295,
        dstEnd: 4294967295,
        dstShift: 0,
      };
    } },
    "zigbee-herdsman/dist/zspec/zcl": zclModule,
    "zigbee-herdsman/dist/zspec/zcl/definition/enums": zcl,
    "zigbee-herdsman/dist/zspec/zcl/definition/consts": zcl.Consts,
    "node:assert": assert,
    assert: assert,
    "node:buffer": { Buffer: Buffer },
    buffer: { Buffer: Buffer },
    "node:path": pathShim,
    path: pathShim,
    "node:util": utilShim,
    util: utilShim,
    "node:crypto": cryptoShim,
    crypto: cryptoShim,
    semver: semver,
    "node:fs": {
      existsSync: exists,
      readFileSync: function (p) { return __readFile(p); },
    },
    fs: {
      existsSync: exists,
      readFileSync: function (p) { return __readFile(p); },
    },
    "node:events": EventEmitter,
    events: EventEmitter,
    "node:os": osShim,
    os: osShim,
    "node:url": urlShim,
    url: urlShim,
    "node:perf_hooks": perfHooksShim,
    perf_hooks: perfHooksShim,
    "fast-deep-equal/es6": fastDeepEqual,
    "fast-deep-equal": fastDeepEqual,
    debounce: debounce,
    "iconv-lite": unsupportedModule("iconv-lite"),
    "@date-fns/tz": unsupportedModule("@date-fns/tz"),
    "@serialport/stream": unsupportedModule("@serialport/stream"),
    "@serialport/bindings-cpp": unsupportedModule("@serialport/bindings-cpp"),
    "bonjour-service": unsupportedModule("bonjour-service"),
    slip: unsupportedModule("slip"),
    "zigbee-on-host": unsupportedModule("zigbee-on-host"),
    "zigbee-on-host/dist/utils/logger": unsupportedModule("zigbee-on-host/dist/utils/logger"),
    "zigbee-on-host/dist/zigbee/zigbee": unsupportedModule("zigbee-on-host/dist/zigbee/zigbee"),
    "node:net": unsupportedModule("node:net"),
    net: unsupportedModule("node:net"),
  };

  function packagePath(spec) {
    var prefix = "zigbee-herdsman-converters";
    if (spec === prefix) return join(root, "dist/index.js");
    if (spec.indexOf(prefix + "/") === 0) return join(root, "dist", spec.slice(prefix.length + 1));
    var herdsman = "zigbee-herdsman";
    if (spec.indexOf(herdsman + "/") === 0) return join(herdsmanRoot, spec.slice(herdsman.length + 1));
    return null;
  }

  function isExternalDir(directory) {
    for (var i = 0; i < externalPaths.length; i++) {
      if (dirname(externalPaths[i]) === directory) return true;
    }
    return false;
  }

  function makeRequire(fromDir) {
    return function require(spec) {
      if (builtins[spec]) return builtins[spec];
      var mapped = packagePath(spec);
      if (mapped) {
        var resolvedPackage = resolveFile(mapped);
        if (!resolvedPackage) throw new Error("Cannot resolve package path '" + spec + "' (" + mapped + ")");
        return load(resolvedPackage);
      }
      var target;
      if (spec.charAt(0) === ".") target = resolveFile(join(fromDir, spec));
      else if (spec.charAt(0) === "/") target = resolveFile(spec);
      else if (isExternalDir(fromDir)) {
        throw new Error("unsupported module '" + spec + "' from external converter '" + fromDir + "'; only node builtins, zigbee-herdsman and zigbee-herdsman-converters are allowed");
      } else target = resolveFile(join(root, "node_modules", spec));
      if (!target) throw new Error("Cannot find module '" + spec + "' from '" + fromDir + "'");
      return load(target);
    };
  }

  function load(path) {
    if (moduleCache[path]) return moduleCache[path].exports;
    var module = { exports: {} };
    moduleCache[path] = module;
    if (path.slice(-5) === ".json") {
      module.exports = JSON.parse(__readFile(path));
      return module.exports;
    }
    var source = __readFile(path);
    var factory = new Function("exports", "require", "module", "__filename", "__dirname", source);
    factory(module.exports, makeRequire(dirname(path)), module, path, dirname(path));
    return module.exports;
  }

  function normalizeExternalDefinitions(mod) {
    var definitions = mod && mod.default !== undefined ? mod.default : mod;
    if (definitions && definitions.definitions) definitions = definitions.definitions;
    if (!Array.isArray(definitions)) definitions = [definitions];
    return definitions.filter(function (definition) { return definition !== undefined && definition !== null; });
  }

  function looksLikeEsm(source) {
    return /^\s*(import\s|export\s)/m.test(source) || /\bexport\s+default\b/.test(source);
  }

  function loadExternalModule(path, name) {
    var source = __readFile(path);
    if (String(path).slice(-4) === ".mjs") {
      throw new Error("unsupported ESM: '.mjs' modules are not supported; use CommonJS .js/.cjs");
    }
    if (looksLikeEsm(source)) {
      throw new Error("unsupported ESM: external converter '" + name + "' uses import/export; use CommonJS");
    }
    return load(path);
  }

  function buildExternalState(paths) {
    var byName = Object.create(null);
    var loadOrder = [];
    for (var i = 0; i < paths.length; i++) {
      var path = paths[i];
      var name = basename(path);
      var definitions = normalizeExternalDefinitions(loadExternalModule(path, name));
      for (var j = 0; j < definitions.length; j++) {
        definitions[j].externalConverterName = name;
      }
      byName[name] = definitions;
      loadOrder.push(path);
    }
    return {byName: byName, loadOrder: loadOrder};
  }

  function clearExternalCaches() {
    for (var path in moduleCache) {
      for (var i = 0; i < externalLoadOrder.length; i++) {
        if (path === externalLoadOrder[i] || path.indexOf(externalLoadOrder[i] + ".") === 0) {
          delete moduleCache[path];
          break;
        }
      }
    }
    definitionCache = Object.create(null);
    preparedCache = Object.create(null);
    metadataCache = Object.create(null);
  }

  function registerExternal(paths) {
    var state = buildExternalState(paths);
    if (pkg && pkg.removeExternalDefinitions) pkg.removeExternalDefinitions();
    if (pkg && pkg.addExternalDefinition) {
      for (var i = 0; i < state.loadOrder.length; i++) {
        var definitions = state.byName[basename(state.loadOrder[i])];
        for (var j = 0; j < definitions.length; j++) pkg.addExternalDefinition(definitions[j]);
      }
    }
    externalByName = state.byName;
    externalLoadOrder = state.loadOrder;
    externalPaths = paths;
    externalInitialized = true;
  }

  function ensureExternal() {
    if (!externalInitialized) registerExternal(externalPaths.slice());
  }

  function normalizeModelId(model) {
    return String(model || "").replace(/\0[\s\S]*$/, "").trim().toLowerCase();
  }

  function externalMatchesModel(definition, model, normalized) {
    if (definition.model && normalizeModelId(definition.model) === normalized) return true;
    var zigbeeModels = Array.isArray(definition.zigbeeModel)
      ? definition.zigbeeModel
      : (definition.zigbeeModel ? [definition.zigbeeModel] : []);
    for (var i = 0; i < zigbeeModels.length; i++) {
      if (normalizeModelId(zigbeeModels[i]) === normalized || zigbeeModels[i] === model) return true;
    }
    if (definition.fingerprint) {
      for (var j = 0; j < definition.fingerprint.length; j++) {
        var fpModel = definition.fingerprint[j].modelID;
        if (fpModel && normalizeModelId(fpModel) === normalized) return true;
      }
    }
    return false;
  }

  function deviceLike(spec) {
    if (!spec) return null;
    var endpoints = (spec.endpoints || []).map(function (endpoint) {
      return {ID: endpoint.id !== undefined ? endpoint.id : endpoint.ID};
    });
    return {
      modelID: spec.modelID,
      manufacturerName: spec.manufacturerName,
      type: spec.type,
      applicationVersion: spec.applicationVersion,
      manufacturerID: spec.manufacturerID,
      dateCode: spec.dateCode,
      hardwareVersion: spec.hardwareVersion,
      powerSource: spec.powerSource,
      softwareBuildID: spec.softwareBuildID,
      stackVersion: spec.stackVersion,
      zclVersion: spec.zclVersion,
      ieeeAddr: spec.ieeeAddr,
      endpoints: endpoints,
      getEndpoint: function (id) {
        for (var i = 0; i < endpoints.length; i++) if (endpoints[i].ID === id) return endpoints[i];
        return undefined;
      },
    };
  }

  function fingerprintMatches(fingerprint, device) {
    if (!device) return false;
    function equalOrUndefined(value, expected) { return expected === undefined || value === expected; }
    if (!equalOrUndefined(device.applicationVersion, fingerprint.applicationVersion)) return false;
    if (!equalOrUndefined(device.manufacturerID, fingerprint.manufacturerID)) return false;
    if (fingerprint.type && device.type !== fingerprint.type) return false;
    if (fingerprint.dateCode && device.dateCode !== fingerprint.dateCode) return false;
    if (!equalOrUndefined(device.hardwareVersion, fingerprint.hardwareVersion)) return false;
    if (fingerprint.manufacturerName && device.manufacturerName !== fingerprint.manufacturerName) return false;
    if (fingerprint.modelID && device.modelID !== fingerprint.modelID) return false;
    if (fingerprint.powerSource && device.powerSource !== fingerprint.powerSource) return false;
    if (fingerprint.softwareBuildID && device.softwareBuildID !== fingerprint.softwareBuildID) return false;
    if (!equalOrUndefined(device.stackVersion, fingerprint.stackVersion)) return false;
    if (!equalOrUndefined(device.zclVersion, fingerprint.zclVersion)) return false;
    if (fingerprint.ieeeAddr && !new RegExp(fingerprint.ieeeAddr).test(device.ieeeAddr || "")) return false;
    if (fingerprint.endpoints) {
      var deviceIds = (device.endpoints || []).map(function (endpoint) { return endpoint.ID; });
      var expectedIds = fingerprint.endpoints.map(function (endpoint) { return endpoint.ID; });
      if (deviceIds.length !== expectedIds.length || expectedIds.some(function (id) { return deviceIds.indexOf(id) < 0; })) return false;
      for (var i = 0; i < fingerprint.endpoints.length; i++) {
        var expected = fingerprint.endpoints[i];
        var actual = device.getEndpoint(expected.ID);
        if (!actual) return false;
        if (expected.inputClusters && expected.inputClusters.some(function (cluster) { return (actual.inputClusters || []).indexOf(cluster) < 0; })) return false;
        if (expected.outputClusters && expected.outputClusters.some(function (cluster) { return (actual.outputClusters || []).indexOf(cluster) < 0; })) return false;
      }
    }
    return true;
  }

  function selectExternalDefinition(model, deviceSpec) {
    ensureExternal();
    var normalized = normalizeModelId(model);
    var candidates = [];
    for (var i = externalLoadOrder.length - 1; i >= 0; i--) {
      var definitions = externalByName[basename(externalLoadOrder[i])] || [];
      for (var j = definitions.length - 1; j >= 0; j--) {
        if (externalMatchesModel(definitions[j], model, normalized)) candidates.push(definitions[j]);
      }
    }
    if (!candidates.length) return null;
    if (candidates.length === 1 && candidates[0].zigbeeModel) return candidates[0];
    var device = deviceLike(deviceSpec);
    var best = null;
    var bestPriority;
    for (var k = 0; k < candidates.length; k++) {
      var fingerprints = candidates[k].fingerprint || [];
      for (var f = 0; f < fingerprints.length; f++) {
        var priority = fingerprints[f].priority === undefined ? 0 : fingerprints[f].priority;
        if (fingerprintMatches(fingerprints[f], device) && (bestPriority === undefined || priority > bestPriority)) {
          best = candidates[k];
          bestPriority = priority;
        }
      }
    }
    if (best) return best;
    for (var m = 0; m < candidates.length; m++) {
      var models = Array.isArray(candidates[m].zigbeeModel) ? candidates[m].zigbeeModel : [candidates[m].zigbeeModel];
      for (var n = 0; n < models.length; n++) {
        if (models[n] === model || normalizeModelId(models[n]) === normalizeModelId(deviceSpec && deviceSpec.modelID)) return candidates[m];
      }
    }
    return null;
  }

  // ---- Node shims -------------------------------------------------------
  globalThis.global = globalThis;
  globalThis.console = {
    log: function () {}, info: function () {}, warn: function () {}, error: function () {},
    debug: function () {},
  };
  globalThis.process = {
    env: {}, version: "v22.0.0", platform: "linux", arch: "aarch64",
    nextTick: function (fn) { Promise.resolve().then(fn); },
  };
  globalThis.Buffer = Buffer;
  globalThis.TextEncoder = TextEncoderImpl;
  globalThis.TextDecoder = TextDecoderImpl;
  function makeTimer(id, refed) {
    var timer = { id: id, _refed: refed,
      unref: function () { __unrefTimer(id); this._refed = false; return this; },
      ref: function () { __refTimer(id); this._refed = true; return this; },
      hasRef: function () { return this._refed; },
      close: function () { __clearTimer(id); this._refed = false; },
      [Symbol.toPrimitive]: function () { return id; } };
    return timer;
  }
  function setHostTimer(callback, delay, repeat, args) {
    var callArgs = [callback, Number(delay) || 0, !!repeat, globalThis.__timerJobId || 0,
      globalThis.__timerDevice || ""].concat(args || []);
    var id = __setTimer.apply(null, callArgs);
    return makeTimer(id, true);
  }
  globalThis.setTimeout = function (callback, delay) {
    return setHostTimer(callback, delay, false, Array.prototype.slice.call(arguments, 2));
  };
  globalThis.clearTimeout = function (timer) {
    var id = timer && typeof timer === "object" ? timer.id : timer;
    __clearTimer(Number(id) || 0);
  };
  globalThis.setInterval = function (callback, delay) {
    return setHostTimer(callback, delay, true, Array.prototype.slice.call(arguments, 2));
  };
  globalThis.clearInterval = globalThis.clearTimeout;
  globalThis.queueMicrotask = function (fn) { Promise.resolve().then(fn); };

  var RealDate = Date;
  var fixedNow = RealDate.UTC(2026, 10, 20, 12, 0, 0);
  class FixedDate extends RealDate {
    constructor() {
      if (arguments.length === 0) super(fixedNow); else super(...arguments);
    }
    static now() { return fixedNow; }
  }
  globalThis.Date = FixedDate;

  var pkg = load(join(root, "dist/index.js"));
  globalThis.__pkg = pkg;

  // ---- host-side device mocks ------------------------------------------
  var callLog = [];
  var readValues = {};
  function cloneRecord(value) {
    return value === undefined ? null : JSON.parse(JSON.stringify(value));
  }
  var hostMs = 0;
  var hostCalls = 0;
  var profileHost = !!globalThis.__profileHost;
  var perf = { serializeMs: 0, boundaryMs: 0, resumeMs: 0, mockMs: 0, hostCalls: 0 };
  function profileStart() { return profileHost ? __now() : 0; }
  function profileEnd(started) { if (profileHost) perf.mockMs += __now() - started; }
  function hostCall(op, jobId, jobGeneration, state) {
    var hostOp = jobId === undefined ? op : Object.assign({}, op, { jobId: jobId, generation: jobGeneration });
    var started = __now();
    var text = JSON.stringify(hostOp);
    var serialized = __now();
    var result = __hostOp(text);
    // Convert host rejection strings into real Errors: converter code reads
    // `error.message` (e.g. tuya.ignoreUnsupportedAttribute).
    if (result && typeof result.then === "function") {
      result = result.catch(function (error) {
        if (error instanceof Error) throw error;
        var message = typeof error === "string" ? error : (error && error.message) || JSON.stringify(error);
        throw new Error(message);
      });
    }
    var returned = __now();
    state.hostMs += returned - started;
    state.hostCalls += 1;
    state.perf.serializeMs += serialized - started;
    state.perf.boundaryMs += returned - serialized;
    state.perf.hostCalls += 1;
    if (profileHost && result && typeof result.then === "function") {
      result = result.then(function (value) {
        state.perf.resumeMs += __now() - returned;
        return value;
      });
    }
    return result && typeof result.then === "function" ? result : Promise.resolve(result);
  }

  function makeEndpoint(spec, device, jobId, jobGeneration, state, useHostReadResult) {
    var endpoint = {
      constructor: { name: "Endpoint" },
      ID: spec.id,
      profileID: spec.profileID,
      deviceID: spec.deviceID,
      deviceIeeeAddress: device.ieeeAddr,
      deviceNetworkAddress: device.networkAddress,
      inputClusters: spec.inputClusters || [],
      outputClusters: spec.outputClusters || [],
      clusters: cloneRecord(spec.clusters || {}),
      meta: {},
      binds: [],
      configuredReportings: [],
      device: device,
      getDevice: function () { return device; },
      getCluster: function (key, manufacturerCode) {
        state.perf.endpointGetCluster = (state.perf.endpointGetCluster || 0) + 1;
        return zcl.Utils.getCluster(key, manufacturerCode, device.customClusters);
      },
      inputClusterCache: null,
      outputClusterCache: null,
      getInputClusters: function () {
        state.perf.getInputClusters = (state.perf.getInputClusters || 0) + 1;
        if (endpoint.inputClusterCache) return endpoint.inputClusterCache;
        endpoint.inputClusterCache = endpoint.inputClusters.map(function (key) { return zcl.Utils.getCluster(key); });
        return endpoint.inputClusterCache;
      },
      getOutputClusters: function () {
        if (endpoint.outputClusterCache) return endpoint.outputClusterCache;
        endpoint.outputClusterCache = endpoint.outputClusters.map(function (key) { return zcl.Utils.getCluster(key); });
        return endpoint.outputClusterCache;
      },
      supportsInputCluster: function (key) {
        state.perf.supportsInputCluster = (state.perf.supportsInputCluster || 0) + 1;
        var name = zcl.Utils.getCluster(key).name;
        return endpoint.inputClusters.some(function (candidate) {
          return zcl.Utils.getCluster(candidate).name === name;
        });
      },
      supportsOutputCluster: function (key) {
        var name = zcl.Utils.getCluster(key).name;
        return endpoint.outputClusters.some(function (candidate) {
          return zcl.Utils.getCluster(candidate).name === name;
        });
      },
      getClusterAttributeValue: function (cluster, attribute) {
        var clusterDefinition = zcl.Utils.getCluster(cluster);
        var attributes = clusterDefinition.attributes || {};
        var attributeName = attribute;
        if (typeof attribute === "number") {
          for (var candidate in attributes) {
            if (attributes[candidate].ID === attribute) {
              attributeName = candidate;
              break;
            }
          }
        } else if (attribute && typeof attribute === "object" && attribute.name) {
          attributeName = attribute.name;
        }
        var stored = endpoint.clusters[clusterDefinition.name] && endpoint.clusters[clusterDefinition.name].attributes;
        if (stored && Object.prototype.hasOwnProperty.call(stored, attributeName)) {
          return stored[attributeName];
        }
        return state.readValues[String(cluster) + ":" + attributeName] ?? state.readValues[attributeName];
      },
      saveClusterAttributeKeyValue: function (cluster, list) {
        var clusterDefinition = zcl.Utils.getCluster(cluster);
        if (!endpoint.clusters[clusterDefinition.name]) {
          endpoint.clusters[clusterDefinition.name] = {attributes: {}};
        }
        var attributes = list || {};
        for (var key in attributes) {
          if (Object.prototype.hasOwnProperty.call(attributes, key)) {
            endpoint.clusters[clusterDefinition.name].attributes[key] = attributes[key];
          }
        }
        var op = { op: "saveClusterAttributeKeyValue", device: device.ieeeAddr, endpoint: endpoint.ID, cluster: String(cluster), list: cloneRecord(attributes) };
        state.calls.push(op);
        return hostCall(op, jobId, jobGeneration, state);
      },
      read: function (cluster, attributes, options) {
        var names = attributes || [];
        var op = { op: "read", device: device.ieeeAddr, endpoint: endpoint.ID, cluster: String(cluster), attributes: names.slice(), options: cloneRecord(options || null) };
        state.calls.push(op);
        var result = {};
        for (var i = 0; i < names.length; i++) {
          result[names[i]] = state.readValues[String(cluster) + ":" + names[i]] ?? state.readValues[names[i]] ?? 0;
        }
        return hostCall(op, jobId, jobGeneration, state).then(function (response) {
          if (useHostReadResult && response && typeof response === "object") return response;
          return result;
        });
      },
      write: function (cluster, attributes, options) {
        var op = { op: "write", device: device.ieeeAddr, endpoint: endpoint.ID, cluster: String(cluster), attributes: cloneRecord(attributes || {}), options: cloneRecord(options || null) };
        state.calls.push(op);
        return hostCall(op, jobId, jobGeneration, state);
      },
      command: function (cluster, command, payload, options) {
        var op = { op: "command", device: device.ieeeAddr, endpoint: endpoint.ID, cluster: String(cluster), command: String(command), payload: cloneRecord(payload || {}), options: cloneRecord(options || null) };
        state.calls.push(op);
        return hostCall(op, jobId, jobGeneration, state);
      },
      commandResponse: function (cluster, command, payload, options, transactionSequenceNumber) {
        var op = { op: "commandResponse", device: device.ieeeAddr, endpoint: endpoint.ID, cluster: String(cluster), command: String(command), payload: cloneRecord(payload || {}), options: cloneRecord(options || null), transactionSequenceNumber: transactionSequenceNumber ?? null };
        state.calls.push(op);
        return hostCall(op, jobId, jobGeneration, state).then(function () { return { status: 0 }; });
      },
      defaultResponse: function () { return Promise.resolve(); },
      bind: function (cluster, target, options) {
        var op = {
          op: "bind",
          device: device.ieeeAddr,
          endpoint: endpoint.ID,
          cluster: String(cluster),
          target: target && (target.ID ?? target.groupID ?? target.groupId),
          targetType: target && target.groupID !== undefined ? "group" : "endpoint",
          targetIeee: target && target.deviceIeeeAddress ? target.deviceIeeeAddress : null,
          options: cloneRecord(options || null),
        };
        state.calls.push(op);
        endpoint.binds.push({ cluster: cluster, target: target });
        return hostCall(op, jobId, jobGeneration, state);
      },
      unbind: function (cluster, target, force) {
        var op = {
          op: "unbind",
          device: device.ieeeAddr,
          endpoint: endpoint.ID,
          cluster: String(cluster),
          target: target && (target.ID ?? target.groupID ?? target.groupId),
          targetType: target && target.groupID !== undefined ? "group" : "endpoint",
          targetIeee: target && target.deviceIeeeAddress ? target.deviceIeeeAddress : null,
          force: force === true,
        };
        state.calls.push(op);
        return hostCall(op, jobId, jobGeneration, state);
      },
      hasBind: function (clusterId, target) {
        return endpoint.getBindIndex(clusterId, target) !== -1;
      },
      getBindIndex: function (clusterId, target) {
        var cluster = zcl.Utils.getCluster(clusterId);
        return endpoint.binds.findIndex(function (bind) {
          var bindCluster = bind.cluster && bind.cluster.ID !== undefined
            ? bind.cluster
            : zcl.Utils.getCluster(bind.cluster);
          var bindTarget = bind.target;
          var sameTarget = bindTarget === target
            || (bindTarget && target && bindTarget.ID === target.ID
              && bindTarget.deviceIeeeAddress === target.deviceIeeeAddress)
            || (bindTarget && target && bindTarget.groupID !== undefined && bindTarget.groupID === target.groupID);
          return bindCluster.ID === cluster.ID && sameTarget;
        });
      },
      addBinding: function (clusterKey, target) {
        var cluster = zcl.Utils.getCluster(clusterKey);
        if (endpoint.getBindIndex(cluster.ID, target) === -1) {
          endpoint.binds.push({cluster: cluster, target: target});
          endpoint.save();
        }
      },
      save: function () {
        return device.save();
      },
      configureReporting: function (cluster, items, options) {
        var op = { op: "configureReporting", device: device.ieeeAddr, endpoint: endpoint.ID, cluster: String(cluster), items: cloneRecord(items), options: cloneRecord(options || null) };
        state.calls.push(op);
        // Upstream `Endpoint.configuredReportings` exposes resolved objects;
        // onEvent handlers read `c.cluster.name` / `c.attribute.name`.
        var configuredCluster = zcl.Utils.getCluster(cluster);
        for (var ci = 0; ci < (items || []).length; ci++) {
          var configuredItem = items[ci];
          var configuredAttribute = configuredItem && configuredItem.attribute;
          var resolvedAttribute = configuredAttribute && typeof configuredAttribute === "object"
            ? configuredAttribute
            : (configuredCluster.attributes && configuredCluster.attributes[configuredAttribute]);
          var resolvedAttributeName = (resolvedAttribute && resolvedAttribute.name) || configuredAttribute;
          // Upstream replaces an existing entry for the same cluster/attribute.
          var existing = endpoint.configuredReportings;
          endpoint.configuredReportings = existing.filter(function (entry) {
            return !(entry.cluster && entry.cluster.ID === configuredCluster.ID
              && entry.attribute && entry.attribute.name === resolvedAttributeName);
          });
          endpoint.configuredReportings.push({
            cluster: configuredCluster,
            attribute: resolvedAttribute || { name: resolvedAttributeName },
            minimumReportInterval: configuredItem ? configuredItem.minimumReportInterval : 0,
            maximumReportInterval: configuredItem ? configuredItem.maximumReportInterval : 0,
            reportableChange: configuredItem ? configuredItem.reportableChange : 0,
          });
        }
        return hostCall(op, jobId, jobGeneration, state);
      },
      report: function (cluster, attributes, options) {
        var op = { op: "report", device: device.ieeeAddr, endpoint: endpoint.ID, cluster: String(cluster), attributes: cloneRecord(attributes || {}), options: cloneRecord(options || null) };
        state.calls.push(op);
        return hostCall(op, jobId, jobGeneration, state);
      },
      writeStructured: function (cluster, payload, options) {
        var op = { op: "writeStructured", device: device.ieeeAddr, endpoint: endpoint.ID, cluster: String(cluster), payload: cloneRecord(payload || []), options: cloneRecord(options || null) };
        state.calls.push(op);
        return hostCall(op, jobId, jobGeneration, state);
      },
      readReportingConfig: function (cluster, items, options) {
        var op = { op: "readReportingConfig", device: device.ieeeAddr, endpoint: endpoint.ID, cluster: String(cluster), items: cloneRecord(items || []), options: cloneRecord(options || null) };
        state.calls.push(op);
        return hostCall(op, jobId, jobGeneration, state);
      },
      zclCommand: function (cluster, command, payload, options, logPayload, checkStatus, frameType) {
        var op = { op: "zclCommand", device: device.ieeeAddr, endpoint: endpoint.ID, cluster: String(cluster), command: String(command), payload: cloneRecord(payload || {}), options: cloneRecord(options || null), logPayload: cloneRecord(logPayload || null), checkStatus: checkStatus === true, frameType: frameType === undefined ? 0 : frameType };
        state.calls.push(op);
        return hostCall(op, jobId, jobGeneration, state);
      },
      zclCommandBroadcast: function (endpointId, destination, cluster, command, payload, options) {
        var op = { op: "zclCommandBroadcast", device: device.ieeeAddr, endpoint: endpointId, destination: destination, cluster: String(cluster), command: String(command), payload: cloneRecord(payload || {}), options: cloneRecord(options || null) };
        state.calls.push(op);
        return hostCall(op, jobId, jobGeneration, state);
      },
      readResponse: function () { return Promise.resolve(); },
    };
    return endpoint;
  }

  function makeDevice(spec, state) {
    var jobId = spec.__jobId;
    var jobGeneration = spec.__jobGeneration;
    var deviceSpec = spec.device || {};
    var endpointsSpec = deviceSpec.endpoints || [{ id: 1, inputClusters: [], outputClusters: [] }];
    var device = {
      constructor: { name: "Device" },
      ieeeAddr: deviceSpec.ieeeAddr || "0x00124b0000000001",
      networkAddress: deviceSpec.networkAddress || 0x1234,
      modelID: deviceSpec.modelID || spec.definition.model,
      manufacturerName: deviceSpec.manufacturerName || "Bench",
      manufacturerID: deviceSpec.manufacturerID || 0x1234,
      type: deviceSpec.type || "Router",
      powerSource: deviceSpec.powerSource,
      applicationVersion: deviceSpec.applicationVersion,
      stackVersion: deviceSpec.stackVersion,
      hardwareVersion: deviceSpec.hardwareVersion,
      zclVersion: deviceSpec.zclVersion,
      dateCode: deviceSpec.dateCode,
      softwareBuildID: deviceSpec.softwareBuildID,
      interviewState: deviceSpec.interviewState,
      lastSeen: deviceSpec.lastSeen,
      linkquality: deviceSpec.linkquality,
      checkinInterval: deviceSpec.checkinInterval,
      skipDefaultResponse: deviceSpec.skipDefaultResponse === true,
      meta: deviceSpec.meta || {},
      genBasic: deviceSpec.genBasic || {},
      customClusters: {},
      customReadResponse: undefined,
      endpoints: [],
      getEndpoint: function (id) {
        state.perf.getEndpoint = (state.perf.getEndpoint || 0) + 1;
        for (var i = 0; i < device.endpoints.length; i++) {
          if (device.endpoints[i].ID === id) return device.endpoints[i];
        }
        return undefined;
      },
      addCustomCluster: function (name, definition) {
        state.perf.addCustomCluster = (state.perf.addCustomCluster || 0) + 1;
        // Keep the Node-parity instrumentation shape `{op,name}`; the
        // definition travels through the host operation instead.
        state.calls.push({ op: "addCustomCluster", name: name });
        device.customClusters[name] = definition;
        for (var e = 0; e < device.endpoints.length; e++) {
          device.endpoints[e].inputClusterCache = null;
          device.endpoints[e].outputClusterCache = null;
        }
        return hostCall({ op: "addCustomCluster", device: device.ieeeAddr, name: name, definition: definition }, jobId, jobGeneration, state);
      },
      save: function () {
        // Upstream persists the whole device; the bridge accepts only the
        // allow-listed fields (powerSource, genBasic versions, meta) and
        // endpoint cluster lists, and rejects network identity changes.
        var fields = {};
        var names = ["powerSource", "applicationVersion", "stackVersion", "hardwareVersion",
          "zclVersion", "dateCode", "softwareBuildID", "modelID"];
        for (var i = 0; i < names.length; i++) {
          if (device[names[i]] !== undefined) fields[names[i]] = cloneRecord(device[names[i]]);
        }
        fields.meta = cloneRecord(device.meta || {});
        var endpoints = (device.endpoints || []).map(function (ep) {
          return {
            id: ep.ID,
            inputClusters: (ep.inputClusters || []).slice(),
            outputClusters: (ep.outputClusters || []).slice(),
          };
        });
        var op = { op: "save", device: device.ieeeAddr, fields: fields, endpoints: endpoints };
        state.calls.push(op);
        return hostCall(op, jobId, jobGeneration, state);
      },
      interview: function (ignoreCache) {
        // The bridge runs the interview on its own low-priority lane. The
        // promise resolves with the real result (or an explicit timeout
        // error); it never occupies the single converter worker while the
        // controller work is in progress.
        var op = { op: "interview", device: device.ieeeAddr, ignoreCache: ignoreCache === true };
        state.calls.push(op);
        return hostCall(op, jobId, jobGeneration, state);
      },
    };
    device.endpoints = endpointsSpec.map(function (endpointSpec) {
      return makeEndpoint(endpointSpec, device, jobId, jobGeneration, state, spec.__useHostReadResult === true);
    });
    return device;
  }

  function definitionKey(spec) {
    return spec.source + "|" + (spec.file || "") + "|" +
      (spec.index !== undefined ? spec.index : "") + "|" + spec.model;
  }

  function findDefinition(spec, device) {
    var key = definitionKey(spec);
    if (spec.source !== "external" && definitionCache[key]) return definitionCache[key];
    if (spec.source === "external") {
      var external = selectExternalDefinition(spec.model, device);
      if (!external) throw new Error("definition not found: " + spec.model + " in external converter");
      return external;
    }
    var coordinate = null;
    var definitions;
    {
      modelsIndex = modelsIndex || JSON.parse(__readFile(join(root, "dist/models-index.json")));
      coordinate = modelsIndex[String(spec.model || "").trim().toLowerCase()];
    }
    {
      if (!spec.file && coordinate && coordinate[0] && coordinate[0][0]) spec.file = coordinate[0][0];
      var module = load(join(root, "dist/devices", spec.file));
      definitions = module.definitions || module.default || module;
    }
    var normalized = String(spec.model || "").trim().toLowerCase();
    var raw = null;
    if (spec.index !== undefined) {
      // The lazy resolver already selected this exact definition. Never fall
      // back to another catalog entry: a wrong fallback publishes state from a
      // different device model (HIL 2026-11-27, TS0601 -> D5Z).
      raw = definitions[spec.index];
      if (!raw) {
        throw new Error("definition index " + spec.index + " not found in " +
          (spec.source === "external" ? "external converter" : spec.file));
      }
    }
    if (!raw && coordinate && spec.source !== "external" && (!spec.file || coordinate.some(function (entry) { return entry[0] === spec.file; }))) {
      var chosen = coordinate.find(function (entry) { return !spec.file || entry[0] === spec.file; }) || coordinate[0];
      var coordinateDefinitions = load(join(root, "dist/devices", chosen[0]));
      coordinateDefinitions = coordinateDefinitions.definitions || coordinateDefinitions.default || coordinateDefinitions;
      raw = coordinateDefinitions[chosen[1]];
    }
    if (!raw) {
      raw = definitions.find(function (definition) {
        return String(definition.model || "").trim().toLowerCase() === normalized;
      });
    }
    if (!raw) {
      raw = definitions.find(function (definition) {
        var zigbeeModels = Array.isArray(definition.zigbeeModel) ? definition.zigbeeModel : [definition.zigbeeModel];
        return zigbeeModels.some(function (model) {
          return String(model || "").trim().toLowerCase() === normalized;
        });
      });
    }
    if (!raw) throw new Error("definition not found: " + spec.model + " in " + spec.file);
    definitionCache[key] = raw;
    return raw;
  }

  var metadataCache = {};
  function prepare(spec, device) {
    var key = definitionKey(spec);
    if (spec.source === "external") return pkg.prepareDefinition(findDefinition(spec, device));
    if (!preparedCache[key]) preparedCache[key] = pkg.prepareDefinition(findDefinition(spec, device));
    return preparedCache[key];
  }
  function canCacheMetadata(definition) {
    // Exposes that depend on the device/options must be resolved per prepare.
    return typeof definition.exposes !== "function";
  }

  async function runScenario(scenario) {
    globalThis.__timerJobId = scenario.__jobId || 0;
    globalThis.__timerDevice = scenario.__deviceKey || (scenario.device && scenario.device.ieeeAddr) || "";
    if (scenario.kind === "externalValidate") {
      var validateName = scenario.name || basename(scenario.path || "");
      var loaded = loadExternalModule(scenario.path, validateName);
      var validateDefinitions = normalizeExternalDefinitions(loaded);
      if (!validateDefinitions.length) throw new Error("external converter exports no definitions");
      var models = [];
      for (var v = 0; v < validateDefinitions.length; v++) {
        var preparedDefinition = pkg.prepareDefinition(validateDefinitions[v]);
        models.push(preparedDefinition.model || "");
      }
      delete moduleCache[scenario.path];
      return {result: {definitions: validateDefinitions.length, models: models}, published: [], calls: [], converterMs: 0, hostMs: 0, hostCalls: 0, perf: {serializeMs: 0, boundaryMs: 0, resumeMs: 0, mockMs: 0, hostCalls: 0}};
    }
    if (scenario.kind === "externalReload") {
      var modules = scenario.modules || [];
      var paths = modules.map(function (module) { return module.path; });
      var oldPaths = externalLoadOrder.slice();
      var allPaths = oldPaths.concat(paths);
      for (var c = 0; c < allPaths.length; c++) delete moduleCache[allPaths[c]];
      definitionCache = Object.create(null);
      preparedCache = Object.create(null);
      metadataCache = Object.create(null);
      var state = buildExternalState(paths);
      if (pkg && pkg.removeExternalDefinitions) pkg.removeExternalDefinitions();
      if (pkg && pkg.addExternalDefinition) {
        for (var r = 0; r < state.loadOrder.length; r++) {
          var stateDefinitions = state.byName[basename(state.loadOrder[r])] || [];
          for (var q = 0; q < stateDefinitions.length; q++) pkg.addExternalDefinition(stateDefinitions[q]);
        }
      }
      externalByName = state.byName;
      externalLoadOrder = state.loadOrder;
      externalPaths = paths;
      externalInitialized = true;
      return {result: {modules: modules.map(function (module) { return module.name; }), definitions: state.loadOrder.reduce(function (count, path) { return count + (state.byName[basename(path)] || []).length; }, 0)}, published: [], calls: [], converterMs: 0, hostMs: 0, hostCalls: 0, perf: {serializeMs: 0, boundaryMs: 0, resumeMs: 0, mockMs: 0, hostCalls: 0}};
    }
    if (scenario.kind === "jsLoop") {
      while (true) {}
    }
    if (scenario.kind === "read-file") {
      return { content: __readFile(scenario.path) };
    }
    if (scenario.kind === "host-op") {
      var hostOperation = {
        op: "probe",
        jobId: scenario.__jobId || 0,
        generation: scenario.__jobGeneration || 0,
        payload: scenario.payload || "",
      };
      return await new Promise(function (resolve, reject) {
        __hostOp(JSON.stringify(hostOperation))
          .then(function (value) { resolve({ value: value }); })
          .catch(function (error) { reject(error); });
      });
    }
    if (scenario.kind === "timer-error") {
      setTimeout(function () { throw new Error("timer boom"); }, Number(scenario.delay || 20));
      return { scheduled: true };
    }
    if (scenario.kind === "timer-late") {
      globalThis.__lateTimerFired = false;
      setTimeout(function () { globalThis.__lateTimerFired = true; }, Number(scenario.delay || 20));
      return { scheduled: true };
    }
    if (scenario.kind === "timer-check") {
      return { lateTimerFired: globalThis.__lateTimerFired === true };
    }
    if (scenario.kind === "on-event-timer-check") {
      return {
        onEventTimerFired: globalThis.__onEventTimerFired === true,
        onEventWaitTimerFired: globalThis.__onEventWaitTimerFired === true,
      };
    }
    if (scenario.kind === "timer") {
      var timerDelay = Number(scenario.delay || 10);
      return await new Promise(function (resolve) {
        var timer = setTimeout(function () { resolve({ fired: true }); }, timerDelay);
        if (scenario.unref) timer.unref();
        if (scenario.clear) {
          clearTimeout(timer);
          setTimeout(function () { resolve({ fired: false, cleared: true }); }, timerDelay + 20);
        }
      });
    }
    var definition = prepare(scenario.definition, scenario.device);
    var jobState = {
      calls: [],
      readValues: Object.assign({}, scenario.readValues || {}),
      hostMs: 0,
      hostCalls: 0,
      perf: { serializeMs: 0, boundaryMs: 0, resumeMs: 0, mockMs: 0, hostCalls: 0 },
    };
    var device = makeDevice(scenario, jobState);
    var endpointId = scenario.endpointId || 1;
    var endpoint = device.getEndpoint(endpointId) || device.endpoints[0];
    var state = Object.assign({}, scenario.state || {});
    var options = Object.assign({}, scenario.options || {});
    var published = [];
    var converterMs = 0;

    function logger() { return { debug: function () {}, info: function () {}, warn: function () {}, error: function () {} }; }
    var meta = {
      device: device,
      logger: logger(),
      state: Object.assign({}, state),
      options: Object.assign({}, options),
      message: Object.assign({}, scenario.message || {}),
      membersState: {},
      mapped: definition,
      endpoint_name: scenario.endpointName,
      deviceExposesChanged: function () {},
      publish: function (payload) { published.push(payload); },
    };

    async function timed(fn) {
      var started = __now();
      try { return await fn(); } finally { converterMs += __now() - started; }
    }

    if (scenario.kind === "prepare") {
      if (scenario.__metadata !== true) {
        return { result: null, published: [], calls: [], converterMs: converterMs, hostMs: jobState.hostMs, hostCalls: jobState.hostCalls, perf: jobState.perf };
      }
      // The definition lives in `scenario.definition`; `scenario.source` and
      // `scenario.model` are unset. Using them made every external definition
      // share one cache key, so L101Ze.v2-S/-TT/-TS/-SS all received the first
      // model's metadata (HIL 2026-11-28).
      var definitionSpec = scenario.definition || {};
      var metadataKey = (definitionSpec.source || "") + "|" +
        (definitionSpec.file || "") + "|" +
        (definitionSpec.index !== undefined ? definitionSpec.index : "") + "|" +
        (definitionSpec.model || "") + "|" +
        (canCacheMetadata(definition) ? "static" : "dynamic");
      var externalMetadata = Boolean(definition.externalConverterName);
      if (!externalMetadata && canCacheMetadata(definition) && metadataCache[metadataKey]) {
        return { result: metadataCache[metadataKey], published: [], calls: [], converterMs: converterMs, hostMs: jobState.hostMs, hostCalls: jobState.hostCalls, perf: jobState.perf };
      }
      var zigbeeModels = Array.isArray(definition.zigbeeModel)
        ? definition.zigbeeModel
        : (definition.zigbeeModel ? [definition.zigbeeModel] : []);
      // Upstream `definition.endpoint` is often a function of the device
      // (`endpoint: () => ({l1: 1, l2: 2})`), not a static object. JSON
      // serialisation drops functions, so call it before building metadata;
      // otherwise multi-endpoint devices lose their `l1`/`l2` routing.
      var endpointMap = typeof definition.endpoint === "function"
        ? definition.endpoint(device)
        : definition.endpoint;
      var metadata = {
        model: definition.model || "",
        vendor: definition.vendor || "",
        description: definition.description || "",
        zigbeeModel: zigbeeModels,
        endpoint: endpointMap || {},
        version: definition.version || "0.0.0",
        fromZigbee: definition.fromZigbee.map(function (converter) {
          return {
            cluster: converter.cluster,
            type: Array.isArray(converter.type) ? converter.type : [converter.type],
          };
        }),
        toZigbee: definition.toZigbee.map(function (converter) {
          return {
            key: Array.isArray(converter.key) ? converter.key : [converter.key],
            endpoints: Array.isArray(converter.endpoints) ? converter.endpoints : null,
          };
        }),
        hasConfigure: typeof definition.configure === "function",
        hasOnEvent: typeof definition.onEvent === "function",
        exposes: typeof definition.exposes === "function"
          ? definition.exposes(device, {})
          : (definition.exposes || []),
        meta: definition.meta || {},
        options: definition.options || [],
        staticExposes: typeof definition.exposes !== "function",
      };
      if (!externalMetadata && canCacheMetadata(definition)) metadataCache[metadataKey] = metadata;
      return { result: metadata, published: [], calls: [], converterMs: converterMs, hostMs: jobState.hostMs, hostCalls: jobState.hostCalls, perf: jobState.perf };
    }

    if (scenario.kind === "fromZigbee") {
      var type = (scenario.msg && scenario.msg.type) || "attributeReport";
      var converters = definition.fromZigbee.filter(function (candidate) {
        var types = Array.isArray(candidate.type) ? candidate.type : [candidate.type];
        return candidate.cluster === scenario.msg.cluster && types.indexOf(type) >= 0;
      });
      if (!converters.length) throw new Error("no fromZigbee converter for " + scenario.msg.cluster + "/" + type);
      var msg = Object.assign({}, scenario.msg);
      msg.device = device;
      msg.endpoint = endpoint;
      msg.meta = Object.assign({}, scenario.msg.meta || {});
      msg.meta.zclTransactionSequenceNumber = (msg.meta.zclTransactionSequenceNumber || 1) + (scenario.__iteration || 0);
      var convertMeta = { device: device, logger: logger(), state: Object.assign({}, state), deviceExposesChanged: function () {} };
      var merged = {};
      for (var i = 0; i < converters.length; i++) {
        var converted = await timed(function () {
          return converters[i].convert(definition, msg, function (payload) {
            pkg.postProcessConvertedFromZigbeeMessage(definition, payload, options, device);
            published.push(payload);
          }, options, convertMeta);
        });
        if (converted) merged = Object.assign(merged, converted);
      }
      if (Object.keys(merged).length) published.push(merged);
      return { result: Object.keys(merged).length ? merged : null, published: published, calls: jobState.calls.slice(), converterMs: converterMs, hostMs: jobState.hostMs, hostCalls: jobState.hostCalls, perf: jobState.perf };
    }

    if (scenario.kind === "set" || scenario.kind === "get") {
      var toZigbee = definition.toZigbee.filter(function (candidate) {
        var keys = Array.isArray(candidate.key) ? candidate.key : [candidate.key];
        return keys.indexOf(scenario.key) >= 0;
      });
      var converter = toZigbee.find(function (candidate) { return candidate.key !== undefined; })
        || definition.toZigbee.find(function (candidate) { return candidate.key === undefined; });
      if (!converter) throw new Error("no toZigbee converter for " + scenario.key);
      var result = await timed(function () {
        return scenario.kind === "set"
          ? converter.convertSet(endpoint, scenario.key, scenario.value, meta)
          : converter.convertGet(endpoint, scenario.key, meta);
      });
      return { result: result === undefined ? null : result, published: published, calls: jobState.calls.slice(), converterKey: converter.key, converterMs: converterMs, hostMs: jobState.hostMs, hostCalls: jobState.hostCalls, perf: jobState.perf };
    }

    if (scenario.kind === "configure") {
      if (!definition.configure) throw new Error("no configure for " + definition.model);
      var coordinator = {
        ieeeAddr: "0x00124b0000000000",
        networkAddress: 0,
        getEndpoint: function (id) { return makeEndpoint({ id: id, inputClusters: [], outputClusters: [] }, coordinator, scenario.__jobId, scenario.__jobGeneration, jobState, false); },
      };
      coordinator.endpoints = [makeEndpoint({ id: 1, inputClusters: [], outputClusters: [] }, coordinator, scenario.__jobId, scenario.__jobGeneration, jobState, false)];
      coordinator.endpoints[0].deviceIeeeAddress = coordinator.ieeeAddr;
      await timed(function () { return definition.configure(device, coordinator.endpoints[0], definition); });
      return { result: null, published: published, calls: jobState.calls.slice(), converterMs: converterMs, hostMs: jobState.hostMs, hostCalls: jobState.hostCalls, perf: jobState.perf };
    }

    if (scenario.kind === "onEvent") {
      if (!definition.onEvent) throw new Error("no onEvent for " + definition.model);
      var event = { type: scenario.eventType, data: { device: device, state: Object.assign({}, state), options: Object.assign({}, options), deviceExposesChanged: function () {} } };
      if (scenario.eventType === "deviceInterview") event.data.status = "successful";
      await timed(function () { return definition.onEvent(event); });
      return { result: null, published: published, calls: jobState.calls.slice(), converterMs: converterMs, hostMs: jobState.hostMs, hostCalls: jobState.hostCalls, perf: jobState.perf };
    }

    throw new Error("unknown scenario kind " + scenario.kind);
  }

  globalThis.__runScenario = async function (json) {
    try {
      var result = await runScenario(JSON.parse(json));
      globalThis.__lastResult = JSON.stringify(result);
    } catch (error) {
      globalThis.__lastError = String(error && (error.name ? error.name + ": " + error.message + "\n" + (error.stack || "") : error.stack || error));
    }
  };

  globalThis.__bench = async function (json, iterations) {
    var results = [];
    try {
      var scenario = JSON.parse(json);
      for (var i = 0; i < iterations; i++) {
        var started = __now();
        var result = await runScenario(scenario);
        result.wallMs = __now() - started;
        results.push(result);
      }
      globalThis.__lastResult = JSON.stringify(results);
      return results.length;
    } catch (error) {
      globalThis.__lastError = String(error && (error.name ? error.name + ": " + error.message + "\n" + (error.stack || "") : error.stack || error));
      return -1;
    }
  };

  globalThis.__startRuntimeJob = function (id, generation, json) {
    var runtimeSpec = JSON.parse(json);
    runtimeSpec.__jobId = Number(id);
    runtimeSpec.__jobGeneration = Number(generation);
    runScenario(runtimeSpec)
      .then(function (result) { __runtimeDone(String(id), JSON.stringify(result)); })
      .catch(function (error) {
        var text = error && (error.message && error.stack ? error.message + "\n" + error.stack : (error.stack || error.message));
        __runtimeFailed(String(id), String(text || error));
      });
  };

  globalThis.__asyncStart = function (configureJson, jobJson, jobs) {
    var state = { start: __now(), configureDone: null, configureError: null, jobsDone: 0, firstJobDone: null, allDone: null };
    globalThis.__asyncState = state;
    var configurePromise = runScenario(JSON.parse(configureJson))
      .then(function (result) { state.configureResult = result; state.configureDone = __now() - state.start; })
      .catch(function (error) { state.configureError = String(error && error.stack ? error.stack : error); state.configureDone = __now() - state.start; });
    var jobPromises = [];
    for (var i = 0; i < jobs; i++) {
      var jobSpec = JSON.parse(jobJson);
      jobSpec.device = Object.assign({}, jobSpec.device || {}, {
        ieeeAddr: "0x00124b" + (0x2000 + i).toString(16).padStart(10, "0").slice(-10),
        networkAddress: 0x2000 + i,
      });
      jobPromises.push(runScenario(jobSpec).then(function () {
        state.jobsDone += 1;
        if (state.firstJobDone === null) state.firstJobDone = __now() - state.start;
      }).catch(function (error) { state.jobError = String(error && error.stack ? error.stack : error); }));
    }
    Promise.all([configurePromise].concat(jobPromises)).then(function () {
      state.allDone = __now() - state.start;
      globalThis.__lastResult = JSON.stringify(state);
    });
    return true;
  };

  globalThis.__hostErrorProbe = async function () {
    try {
      await __hostOp("{}");
      globalThis.__lastResult = "resolved";
    } catch (error) {
      globalThis.__lastResult = "rejected:" + String(error);
    }
  };

  globalThis.__nowCost = function (n) {
    var started = __now();
    for (var i = 0; i < n; i++) __now();
    return (__now() - started) / n;
  };

  globalThis.__prepareOnly = function (spec) {
    prepare(spec);
    return true;
  };

  globalThis.__init = function () {
    // Force package root load so cold-start includes index + shared modules.
    return pkg !== null;
  };
  globalThis.__ready = true;
})();
