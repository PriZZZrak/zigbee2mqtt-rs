# Node builtin/module coverage

Static check that every bare module specifier imported by the pinned converter
catalog and herdsman resolves in the QuickJS host, either through the
`builtins` table in `crates/converter-runtime/assets/bootstrap.js`, a package
self-import, or an explicit unsupported shim.

```sh
node tools/builtins-coverage/scan.mjs \
  --converters <.../zigbee-herdsman-converters/dist> \
  --herdsman <.../zigbee-herdsman/dist> \
  --out target/builtins-coverage.json --md target/builtins-coverage.md

node tools/builtins-coverage/scan.mjs --check tools/builtins-coverage/baseline.json
```

The CI gate runs after the host API and ZCL gates against the locked upstream
package.

## What is scanned

`import ... from`, `export ... from`, `import()` and `require()` with a string
literal. Relative imports are internal to the package and skipped. Everything
else must be:

- a key in `bootstrap.js` `builtins`; or
- a `zigbee-herdsman` / `zigbee-herdsman-converters` self-import that resolves
  to a real file (the host's `packagePath`); or
- an explicit shim.

The 2026-12-06 run scans 626 files and 30 distinct specifiers.

## Shims

Added to `bootstrap.js`:

- real implementations: `node:events`/`events` (`EventEmitter`),
  `fast-deep-equal`/`fast-deep-equal/es6`, `debounce`, `node:os`,
  `node:perf_hooks`, `node:url`;
- explicit unsupported modules that load successfully and throw a clear
  `<module>.<member> is not supported by the converter host` only when called:
  `iconv-lite`, `@date-fns/tz`, `@serialport/stream`,
  `@serialport/bindings-cpp`, `bonjour-service`, `slip`, `zigbee-on-host*`,
  `node:net`.

`iconv-lite` is imported at module load by the EasyIoT converter; the shim
keeps that definition loadable while its GB2312 encoder fails explicitly when
actually used. AES/random primitives in the `crypto` shim keep the same
load-now/fail-when-called policy.

`crates/z2m-rs/tests/host_api.rs` loads `node:events` and calls
`iconv-lite.encode` to verify both the working shim and the explicit failure.

## Current result

- 30/30 specifiers resolved; `baseline.json` is empty.
- 0 missing modules.
