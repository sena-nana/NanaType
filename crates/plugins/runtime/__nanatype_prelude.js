(function (global) {
  'use strict';

  const native = global.__nana_native;

  // EventMask bit positions (must match crates/plugins/src/protocol.rs EventMask).
  const EVENT_BITS = {
    init: 0,
    tick: 1,
    command: 2,
    line_start: 3,
    line_end: 4,
    speaking: 5,
    expression: 6,
    portrait: 7,
    shake: 8,
    vts: 9,
    chat_message: 10,
    danmaku: 11,
    superchat: 12,
    gift: 13,
    media_update: 14,
    lyric_line: 15,
    param_change: 16,
  };
  const CUSTOM_ANY_HI_BIT = 0; // Bit 32 overall (hi bit 0): unknown/custom event names only
  const WILDCARD_HI_BIT = 1; // Bit 33 overall (hi bit 1): wildcard onEvent(fn)

  let maskLo = 0;
  let maskHi = 0;
  function updateMask(bit) {
    if (bit < 32) {
      maskLo = (maskLo | (1 << bit)) >>> 0;
    } else {
      maskHi = (maskHi | (1 << (bit - 32))) >>> 0;
    }
    native.set_event_mask(maskLo, maskHi);
  }
  function subscribeEventName(name) {
    if (name === '*') {
      maskHi = (maskHi | (1 << WILDCARD_HI_BIT)) >>> 0;
      native.set_event_mask(maskLo, maskHi);
      return;
    }
    const bit = EVENT_BITS[name];
    if (bit !== undefined) {
      updateMask(bit);
    } else {
      maskHi = (maskHi | (1 << CUSTOM_ANY_HI_BIT)) >>> 0;
      native.set_event_mask(maskLo, maskHi);
    }
  }

  // -------------------------------------------------------------------------
  // Microtask-coalesced Reactivity & Incremental State Diff
  // -------------------------------------------------------------------------
  const UNSET_EXPORTED = Symbol('unset');
  const OBJECT_EXPORTED = Symbol('object');
  const stateValues = Object.create(null);
  const exportedGetters = Object.create(null);
  const lastExported = Object.create(null);
  const lastExportedSerial = Object.create(null);
  const dirtyKeys = new Set();
  const rootProxyCaches = Object.create(null);
  let stateVersion = 0;

  function markDirty(key) {
    stateVersion += 1;
    dirtyKeys.add(key);
  }

  function wrapNested(obj, rootKey) {
    if (obj === null || typeof obj !== 'object') return obj;
    const rawObj = obj.__isReactiveProxy ? obj.__raw : obj;
    if (!rawObj || typeof rawObj !== 'object') return obj;
    let cache = rootProxyCaches[rootKey];
    if (!cache) {
      cache = new WeakMap();
      rootProxyCaches[rootKey] = cache;
    }
    const existing = cache.get(rawObj);
    if (existing) return existing;
    const proxy = new Proxy(rawObj, {
      get(target, prop, receiver) {
        if (prop === '__isReactiveProxy') return true;
        if (prop === '__raw') return target;
        const val = Reflect.get(target, prop, receiver);
        if (typeof prop === 'symbol' || val === null || typeof val !== 'object') {
          return val;
        }
        const desc = Object.getOwnPropertyDescriptor(target, prop);
        if (desc && !desc.writable && !desc.configurable) {
          return val;
        }
        return wrapNested(val, rootKey);
      },
      set(target, prop, value, receiver) {
        const prev = target[prop];
        const next =
          value !== null && typeof value === 'object' && value.__isReactiveProxy
            ? value.__raw
            : value;
        if (Object.is(prev, next) && (typeof next !== 'object' || next === null)) {
          return true;
        }
        const ok = Reflect.set(target, prop, next, receiver);
        if (ok) markDirty(rootKey);
        return ok;
      },
      deleteProperty(target, prop) {
        const had = prop in target;
        const ok = Reflect.deleteProperty(target, prop);
        if (ok && had) markDirty(rootKey);
        return ok;
      },
    });
    cache.set(rawObj, proxy);
    return proxy;
  }

  function reactive(initial) {
    if (initial === null || typeof initial !== 'object') {
      let current = initial;
      return {
        get value() {
          return current;
        },
        set value(next) {
          if (!Object.is(current, next)) {
            current = next;
            stateVersion += 1;
          }
        },
      };
    }

    const raw = Object.create(null);
    const keys = Object.keys(initial);
    for (let i = 0; i < keys.length; i++) {
      const k = keys[i];
      const v = initial[k];
      if (v && v.__isComputed) {
        exportedGetters[k] = () => v.value;
        lastExported[k] = UNSET_EXPORTED;
        delete lastExportedSerial[k];
      } else {
        raw[k] = typeof v === 'object' && v !== null ? wrapNested(v, k) : v;
        stateValues[k] = raw[k];
        dirtyKeys.add(k);
      }
    }

    return new Proxy(raw, {
      get(target, prop, receiver) {
        if (prop === '__isReactiveProxy') return true;
        if (prop === '__raw') return target;
        if (typeof prop === 'string' && exportedGetters[prop] && !(prop in target)) {
          return exportedGetters[prop]();
        }
        return Reflect.get(target, prop, receiver);
      },
      set(target, prop, value) {
        if (typeof prop !== 'string') return false;
        if (value && value.__isComputed) {
          delete target[prop];
          delete stateValues[prop];
          exportedGetters[prop] = () => value.value;
          lastExported[prop] = UNSET_EXPORTED;
          delete lastExportedSerial[prop];
          markDirty(prop);
          return true;
        }
        const hadGetter = prop in exportedGetters;
        delete exportedGetters[prop];
        delete lastExported[prop];
        delete lastExportedSerial[prop];
        const wrapped =
          typeof value === 'object' && value !== null ? wrapNested(value, prop) : value;
        const prev = target[prop];
        if (
          !hadGetter &&
          prop in target &&
          Object.is(prev, wrapped) &&
          (typeof value !== 'object' || value === null)
        ) {
          return true;
        }
        target[prop] = wrapped;
        stateValues[prop] = wrapped;
        markDirty(prop);
        return true;
      },
      deleteProperty(target, prop) {
        if (typeof prop !== 'string') return false;
        const had = prop in target || prop in exportedGetters;
        delete target[prop];
        delete stateValues[prop];
        delete exportedGetters[prop];
        delete lastExported[prop];
        delete lastExportedSerial[prop];
        if (had) markDirty(prop);
        return true;
      },
    });
  }

  function computed(fn) {
    if (typeof fn !== 'function') {
      throw new TypeError('computed() expects a getter function');
    }
    let cachedVersion = -1;
    let cachedValue;
    return {
      __isComputed: true,
      get value() {
        if (cachedVersion !== stateVersion) {
          cachedValue = fn();
          cachedVersion = stateVersion;
        }
        return cachedValue;
      },
    };
  }

  function exportBinding(key, source) {
    if (typeof key !== 'string' || !key) {
      throw new TypeError('exportBinding(key, value) requires a non-empty string key');
    }
    if (typeof source === 'function') {
      exportedGetters[key] = source;
      lastExported[key] = UNSET_EXPORTED;
      delete lastExportedSerial[key];
    } else if (source && source.__isComputed) {
      exportedGetters[key] = () => source.value;
      lastExported[key] = UNSET_EXPORTED;
      delete lastExportedSerial[key];
    } else {
      delete exportedGetters[key];
      delete lastExportedSerial[key];
      stateValues[key] = source;
      markDirty(key);
    }
  }

  // -------------------------------------------------------------------------
  // Events, 1 Hz Ticks (clamped), Commands, Logging, and Synchronous Data Query
  // -------------------------------------------------------------------------
  const eventHandlers = Object.create(null); // eventType -> fn[]
  const wildcardHandlers = [];
  const tickHandlers = []; // { fn, intervalMs, lastRunMs }
  const commandHandlers = Object.create(null);
  const declaredCommands = [];
  let commandsDirty = false;
  let hostLocale = 'en-US';

  function resolveLocalizedLabel(label, fallback) {
    if (typeof label === 'string') {
      return label || fallback;
    }
    if (label && typeof label === 'object') {
      if ('label' in label && label.label !== undefined) {
        return resolveLocalizedLabel(label.label, fallback);
      }
      if (typeof label[hostLocale] === 'string' && label[hostLocale]) {
        return label[hostLocale];
      }
      const dash = hostLocale.indexOf('-');
      if (dash > 0) {
        const lang = hostLocale.slice(0, dash);
        if (typeof label[lang] === 'string' && label[lang]) {
          return label[lang];
        }
      }
      for (const cand of ['en-US', 'zh-CN', 'ja-JP', 'zh-TW']) {
        if (typeof label[cand] === 'string' && label[cand]) {
          return label[cand];
        }
      }
      const keys = Object.keys(label);
      for (let i = 0; i < keys.length; i++) {
        const v = label[keys[i]];
        if (typeof v === 'string' && v) return v;
      }
    }
    return fallback;
  }

  function onEvent(type, handler) {
    if (typeof type === 'function') {
      wildcardHandlers.push(type);
      subscribeEventName('*');
      return;
    }
    if (typeof type !== 'string' || typeof handler !== 'function') {
      throw new TypeError('onEvent(type, handler) requires an event name and callback');
    }
    if (!eventHandlers[type]) eventHandlers[type] = [];
    eventHandlers[type].push(handler);
    subscribeEventName(type);
  }

  function onTick(handler, intervalMs) {
    if (typeof handler !== 'function') {
      throw new TypeError('onTick(handler) requires a callback');
    }
    const clamped = Math.max(1000, Number(intervalMs) || 1000);
    tickHandlers.push({ fn: handler, intervalMs: clamped, lastRunMs: -Infinity });
    subscribeEventName('tick');
  }

  function defineCommand(id, handler, label) {
    if (typeof id !== 'string' || !id) {
      throw new TypeError('defineCommand(id, handler) requires a non-empty string ID');
    }
    if (handler !== undefined && typeof handler !== 'function') {
      throw new TypeError('defineCommand handler must be a function');
    }
    if (handler) {
      commandHandlers[id] = handler;
    }
    const resolvedLabel = resolveLocalizedLabel(label, id);
    let found = false;
    for (let i = 0; i < declaredCommands.length; i++) {
      if (declaredCommands[i].id === id) {
        declaredCommands[i].label = resolvedLabel;
        found = true;
        break;
      }
    }
    if (!found) {
      declaredCommands.push({
        id: id,
        label: resolvedLabel,
      });
    }
    commandsDirty = true;
    subscribeEventName('command');
  }

  // Clamped 1 Hz timers (no rAF, no sub-second spin).
  const timers = new Map();
  let nextTimerId = 1;
  let hostNowMs = 0;

  function registerTimer(fn, delayMs, repeat) {
    if (typeof fn !== 'function') {
      throw new TypeError('timer callback must be a function');
    }
    if (timers.size >= 16) {
      throw new RangeError('too many active timers (max 16)');
    }
    const clamped = Math.max(1000, Number(delayMs) || 1000);
    const id = nextTimerId++;
    timers.set(id, {
      fn: fn,
      interval: clamped,
      nextAt: hostNowMs + clamped,
      repeat: repeat,
    });
    subscribeEventName('tick');
    return id;
  }

  global.setTimeout = function (fn, delay) {
    return registerTimer(fn, delay, false);
  };
  global.setInterval = function (fn, delay) {
    return registerTimer(fn, delay, true);
  };
  global.clearTimeout = function (id) {
    timers.delete(id);
  };
  global.clearInterval = function (id) {
    timers.delete(id);
  };
  // Explicitly ensure no rAF exists.
  delete global.requestAnimationFrame;
  delete global.cancelAnimationFrame;

  // Synchronous read-only data query backed by `nanatype::host_data_query`.
  function useData(id, query) {
    if (typeof id !== 'string' || !id || id.length > 128) {
      throw new TypeError('useData(id, query?) requires a short non-empty string ID');
    }
    let q;
    if (query === undefined || query === null) {
      q = { kind: 'whole' };
    } else if (typeof query === 'object' && !Array.isArray(query)) {
      q = query;
    } else {
      throw new TypeError('useData query must be an object');
    }
    return native.data_query(JSON.stringify({ id: id, query: q }));
  }

  // Bounded logging
  const LOG_LEVELS = { debug: 0, info: 1, warn: 2, error: 3 };
  let logLines = [];
  let droppedLogs = 0;

  function truncateUtf8(str, maxBytes) {
    let bytes = 0;
    let i = 0;
    while (i < str.length) {
      const cp = str.codePointAt(i);
      const charBytes = cp <= 0x7f ? 1 : cp <= 0x7ff ? 2 : cp <= 0xffff ? 3 : 4;
      if (bytes + charBytes > maxBytes) break;
      bytes += charBytes;
      i += cp > 0xffff ? 2 : 1;
    }
    return str.slice(0, i);
  }

  function pushLog(level, message) {
    const code = LOG_LEVELS[level];
    if (code === undefined) {
      throw new Error("log level must be 'debug', 'info', 'warn' or 'error'");
    }
    if (logLines.length >= 16) {
      droppedLogs += 1;
      return;
    }
    const text = truncateUtf8(String(message), 512);
    logLines.push({ level: code, message: text });
  }

  global.nana = {
    log: pushLog,
  };
  global.console = {
    debug: (...args) => pushLog('debug', args.join(' ')),
    log: (...args) => pushLog('info', args.join(' ')),
    info: (...args) => pushLog('info', args.join(' ')),
    warn: (...args) => pushLog('warn', args.join(' ')),
    error: (...args) => pushLog('error', args.join(' ')),
  };

  // -------------------------------------------------------------------------
  // Packed Binary Canvas DrawCommand Buffer Writer (Zero-Copy Single Buffer)
  // -------------------------------------------------------------------------
  const CANVAS_MAGIC = 0x4e43414e; // 'NCAN'
  const MAX_CANVAS_COMMANDS = 2048;
  const MAX_CANVAS_BYTES = 256 * 1024;
  const OP_CLEAR = 0;
  const OP_RECT = 1;
  const OP_ROUND_RECT = 2;
  const OP_CIRCLE = 3;
  const OP_LINE = 4;
  const OP_POLYLINE = 5;
  const OP_TEXT = 6;

  let canvasAb = null;
  let canvasU8 = null;
  let canvasU32 = null;
  let canvasF32 = null;
  let canvasWordPos = 0;
  let dirtyCanvases = Object.create(null); // id -> entry
  let dirtyOrder = [];
  let totalDirtyCommands = 0;

  function ensureCanvasWords(extraWords) {
    const neededBytes = (canvasWordPos + extraWords) * 4;
    if (canvasAb !== null && neededBytes <= canvasAb.byteLength) return;
    if (neededBytes > MAX_CANVAS_BYTES) {
      throw new RangeError('canvas binary buffer exceeds 256 KiB budget');
    }
    let nextCap = canvasAb === null ? 4096 : canvasAb.byteLength * 2;
    while (nextCap < neededBytes) nextCap *= 2;
    if (nextCap > MAX_CANVAS_BYTES) nextCap = MAX_CANVAS_BYTES;
    const nextAb = new ArrayBuffer(nextCap);
    const nextU8 = new Uint8Array(nextAb);
    if (canvasU8 !== null && canvasWordPos > 0) {
      nextU8.set(canvasU8.subarray(0, canvasWordPos * 4));
    }
    canvasAb = nextAb;
    canvasU8 = nextU8;
    canvasU32 = new Uint32Array(canvasAb);
    canvasF32 = new Float32Array(canvasAb);
  }

  function packColor(color) {
    if (typeof color === 'number') {
      return color >>> 0;
    }
    if (color !== null && typeof color === 'object') {
      const r = color[0] & 0xff;
      const g = color[1] & 0xff;
      const b = color[2] & 0xff;
      const a = color.length >= 4 ? color[3] & 0xff : 255;
      return (r | (g << 8) | (b << 16) | (a << 24)) >>> 0;
    }
    if (typeof color === 'string' && color.charCodeAt(0) === 35) {
      const hex = color.slice(1);
      if (hex.length === 6 || hex.length === 8) {
        const r = parseInt(hex.slice(0, 2), 16) & 0xff;
        const g = parseInt(hex.slice(2, 4), 16) & 0xff;
        const b = parseInt(hex.slice(4, 6), 16) & 0xff;
        const a = hex.length === 8 ? parseInt(hex.slice(6, 8), 16) & 0xff : 255;
        return (r | (g << 8) | (b << 16) | (a << 24)) >>> 0;
      }
      if (hex.length === 3 || hex.length === 4) {
        const r = parseInt(hex[0] + hex[0], 16) & 0xff;
        const g = parseInt(hex[1] + hex[1], 16) & 0xff;
        const b = parseInt(hex[2] + hex[2], 16) & 0xff;
        const a = hex.length === 4 ? parseInt(hex[3] + hex[3], 16) & 0xff : 255;
        return (r | (g << 8) | (b << 16) | (a << 24)) >>> 0;
      }
    }
    return 0xffffffff;
  }

  function encodeUtf8Into(str, byteOffset) {
    let pos = byteOffset;
    for (let i = 0; i < str.length; i++) {
      let c = str.charCodeAt(i);
      if (c < 0x80) {
        canvasU8[pos++] = c;
      } else if (c < 0x800) {
        canvasU8[pos++] = 0xc0 | (c >> 6);
        canvasU8[pos++] = 0x80 | (c & 0x3f);
      } else if (c >= 0xd800 && c <= 0xdbff && i + 1 < str.length) {
        const c2 = str.charCodeAt(++i);
        const cp = 0x10000 + (((c & 0x3ff) << 10) | (c2 & 0x3ff));
        canvasU8[pos++] = 0xf0 | (cp >> 18);
        canvasU8[pos++] = 0x80 | ((cp >> 12) & 0x3f);
        canvasU8[pos++] = 0x80 | ((cp >> 6) & 0x3f);
        canvasU8[pos++] = 0x80 | (cp & 0x3f);
      } else {
        canvasU8[pos++] = 0xe0 | (c >> 12);
        canvasU8[pos++] = 0x80 | ((c >> 6) & 0x3f);
        canvasU8[pos++] = 0x80 | (c & 0x3f);
      }
    }
    return pos - byteOffset;
  }

  function utf8ByteLen(str) {
    let n = 0;
    for (let i = 0; i < str.length; i++) {
      const c = str.charCodeAt(i);
      if (c < 0x80) n += 1;
      else if (c < 0x800) n += 2;
      else if (c >= 0xd800 && c <= 0xdbff && i + 1 < str.length) {
        n += 4;
        i++;
      } else n += 3;
    }
    return n;
  }

  function removeDirtyEntry(entry) {
    const idx = dirtyOrder.indexOf(entry);
    if (idx < 0) return;
    totalDirtyCommands -= entry.count;
    const removedWords = entry.endWord - entry.startWord;
    if (idx < dirtyOrder.length - 1 && removedWords > 0) {
      canvasU32.copyWithin(entry.startWord, entry.endWord, canvasWordPos);
      for (let i = idx + 1; i < dirtyOrder.length; i++) {
        const later = dirtyOrder[i];
        later.startWord -= removedWords;
        later.cmdCountWord -= removedWords;
        later.endWord -= removedWords;
      }
    }
    canvasWordPos -= removedWords;
    dirtyOrder.splice(idx, 1);
    delete dirtyCanvases[entry.id];
    entry.active = false;
  }

  function beginCanvasEntry(canvasId, w, h) {
    if (dirtyOrder.length === 0) {
      canvasWordPos = 0;
      ensureCanvasWords(2);
      canvasU32[canvasWordPos++] = CANVAS_MAGIC;
      canvasU32[canvasWordPos++] = 0;
    } else if (dirtyCanvases[canvasId]) {
      const existing = dirtyCanvases[canvasId];
      if (dirtyOrder.length === 1 && dirtyOrder[0] === existing) {
        totalDirtyCommands -= existing.count;
        existing.count = 0;
        existing.width = w;
        existing.height = h;
        canvasWordPos = existing.cmdCountWord + 1;
        canvasF32[existing.cmdCountWord - 2] = w;
        canvasF32[existing.cmdCountWord - 1] = h;
        canvasU32[existing.cmdCountWord] = 0;
        existing.endWord = canvasWordPos;
        existing.active = true;
        return existing;
      }
      removeDirtyEntry(existing);
    }

    if (dirtyOrder.length >= 16) {
      throw new RangeError('too many canvases in single update');
    }
    const idBytes = utf8ByteLen(canvasId);
    const idWords = (idBytes + 3) >> 2;
    const headerWords = 1 + idWords + 3;
    const startWord = canvasWordPos;
    ensureCanvasWords(headerWords);
    canvasU32[canvasWordPos++] = idBytes;
    const byteStart = canvasWordPos * 4;
    encodeUtf8Into(canvasId, byteStart);
    for (let b = idBytes; b < idWords * 4; b++) {
      canvasU8[byteStart + b] = 0;
    }
    canvasWordPos += idWords;
    canvasF32[canvasWordPos++] = w;
    canvasF32[canvasWordPos++] = h;
    const cmdCountWord = canvasWordPos;
    canvasU32[canvasWordPos++] = 0;

    const entry = {
      id: canvasId,
      width: w,
      height: h,
      count: 0,
      startWord: startWord,
      cmdCountWord: cmdCountWord,
      endWord: canvasWordPos,
      active: true,
    };
    dirtyCanvases[canvasId] = entry;
    dirtyOrder.push(entry);
    return entry;
  }

  function makeCanvasCtx(entry) {
    function prepareWrite() {
      if (!entry.active) {
        const reopened = beginCanvasEntry(entry.id, entry.width, entry.height);
        entry.count = reopened.count;
        entry.startWord = reopened.startWord;
        entry.cmdCountWord = reopened.cmdCountWord;
        entry.endWord = reopened.endWord;
        entry.active = true;
        dirtyCanvases[entry.id] = entry;
        const pos = dirtyOrder.indexOf(reopened);
        if (pos >= 0) dirtyOrder[pos] = entry;
      } else if (dirtyOrder[dirtyOrder.length - 1] !== entry) {
        // Drawing into an older cached ctx after another canvas started: move to tail.
        const savedCount = entry.count;
        const savedWords = canvasU32.slice(entry.startWord, entry.endWord);
        removeDirtyEntry(entry);
        const startWord = canvasWordPos;
        ensureCanvasWords(savedWords.length);
        canvasU32.set(savedWords, startWord);
        const delta = startWord - entry.startWord;
        entry.startWord = startWord;
        entry.cmdCountWord += delta;
        entry.endWord = startWord + savedWords.length;
        entry.count = savedCount;
        entry.active = true;
        canvasWordPos = entry.endWord;
        totalDirtyCommands += savedCount;
        dirtyCanvases[entry.id] = entry;
        dirtyOrder.push(entry);
      }
      if (totalDirtyCommands >= MAX_CANVAS_COMMANDS) {
        throw new RangeError('canvas draw command limit (2048) exceeded');
      }
      entry.count += 1;
      totalDirtyCommands += 1;
    }

    function finishWrite() {
      entry.endWord = canvasWordPos;
      canvasU32[entry.cmdCountWord] = entry.count;
    }

    return {
      clear(color) {
        prepareWrite();
        ensureCanvasWords(2);
        canvasU32[canvasWordPos++] = OP_CLEAR;
        canvasU32[canvasWordPos++] = color === undefined ? 0 : packColor(color);
        finishWrite();
      },
      rect(x, y, rw, rh, color, radius) {
        prepareWrite();
        if (radius !== undefined && Number(radius) > 0) {
          ensureCanvasWords(7);
          canvasU32[canvasWordPos++] = OP_ROUND_RECT;
          canvasF32[canvasWordPos++] = x;
          canvasF32[canvasWordPos++] = y;
          canvasF32[canvasWordPos++] = rw;
          canvasF32[canvasWordPos++] = rh;
          canvasF32[canvasWordPos++] = radius;
          canvasU32[canvasWordPos++] = packColor(color);
        } else {
          ensureCanvasWords(6);
          canvasU32[canvasWordPos++] = OP_RECT;
          canvasF32[canvasWordPos++] = x;
          canvasF32[canvasWordPos++] = y;
          canvasF32[canvasWordPos++] = rw;
          canvasF32[canvasWordPos++] = rh;
          canvasU32[canvasWordPos++] = packColor(color);
        }
        finishWrite();
      },
      roundRect(x, y, rw, rh, radius, color) {
        prepareWrite();
        ensureCanvasWords(7);
        canvasU32[canvasWordPos++] = OP_ROUND_RECT;
        canvasF32[canvasWordPos++] = x;
        canvasF32[canvasWordPos++] = y;
        canvasF32[canvasWordPos++] = rw;
        canvasF32[canvasWordPos++] = rh;
        canvasF32[canvasWordPos++] = radius;
        canvasU32[canvasWordPos++] = packColor(color);
        finishWrite();
      },
      circle(cx, cy, radius, color) {
        prepareWrite();
        ensureCanvasWords(5);
        canvasU32[canvasWordPos++] = OP_CIRCLE;
        canvasF32[canvasWordPos++] = cx;
        canvasF32[canvasWordPos++] = cy;
        canvasF32[canvasWordPos++] = radius;
        canvasU32[canvasWordPos++] = packColor(color);
        finishWrite();
      },
      line(x1, y1, x2, y2, color, lineWidth) {
        prepareWrite();
        ensureCanvasWords(7);
        canvasU32[canvasWordPos++] = OP_LINE;
        canvasF32[canvasWordPos++] = x1;
        canvasF32[canvasWordPos++] = y1;
        canvasF32[canvasWordPos++] = x2;
        canvasF32[canvasWordPos++] = y2;
        canvasF32[canvasWordPos++] = lineWidth === undefined ? 1.0 : lineWidth;
        canvasU32[canvasWordPos++] = packColor(color);
        finishWrite();
      },
      polyline(points, color, lineWidth, closed) {
        prepareWrite();
        const ptCount = points ? points.length : 0;
        if (ptCount > 256) {
          throw new RangeError('polyline exceeds 256 points');
        }
        ensureCanvasWords(5 + ptCount * 2);
        canvasU32[canvasWordPos++] = OP_POLYLINE;
        canvasU32[canvasWordPos++] = ptCount;
        canvasU32[canvasWordPos++] = closed ? 1 : 0;
        canvasF32[canvasWordPos++] = lineWidth === undefined ? 1.0 : lineWidth;
        canvasU32[canvasWordPos++] = packColor(color);
        for (let i = 0; i < ptCount; i++) {
          const p = points[i];
          canvasF32[canvasWordPos++] = p[0];
          canvasF32[canvasWordPos++] = p[1];
        }
        finishWrite();
      },
      text(x, y, str, color, size) {
        prepareWrite();
        const s = String(str);
        const byteLen = utf8ByteLen(s);
        if (byteLen > 2048) {
          throw new RangeError('canvas text exceeds 2048 bytes');
        }
        const paddedWords = (byteLen + 3) >> 2;
        ensureCanvasWords(6 + paddedWords);
        canvasU32[canvasWordPos++] = OP_TEXT;
        canvasF32[canvasWordPos++] = x;
        canvasF32[canvasWordPos++] = y;
        canvasF32[canvasWordPos++] = size === undefined ? 14.0 : size;
        canvasU32[canvasWordPos++] = packColor(color);
        canvasU32[canvasWordPos++] = byteLen;
        const byteStart = canvasWordPos * 4;
        encodeUtf8Into(s, byteStart);
        for (let b = byteLen; b < paddedWords * 4; b++) {
          canvasU8[byteStart + b] = 0;
        }
        canvasWordPos += paddedWords;
        finishWrite();
      },
    };
  }

  function drawCanvas(id, widthOrFn, height, maybeFn) {
    let canvasId = 'default';
    let w = 0;
    let h = 0;
    let fn = null;
    if (typeof id === 'function') {
      fn = id;
    } else {
      canvasId = String(id || 'default');
      if (typeof widthOrFn === 'function') {
        fn = widthOrFn;
      } else {
        w = Number(widthOrFn) || 0;
        h = Number(height) || 0;
        fn = maybeFn;
      }
    }

    const entry = beginCanvasEntry(canvasId, w, h);
    const ctx = makeCanvasCtx(entry);

    if (typeof fn === 'function') {
      fn(ctx);
      return { id: canvasId, commandCount: entry.count };
    }
    return ctx;
  }

  // -------------------------------------------------------------------------
  // Flush dirty state diff, packed canvases, and host meta
  // -------------------------------------------------------------------------
  function flushCanvases() {
    if (dirtyOrder.length === 0) return;
    canvasU32[0] = CANVAS_MAGIC;
    canvasU32[1] = dirtyOrder.length;
    for (let i = 0; i < dirtyOrder.length; i++) {
      const entry = dirtyOrder[i];
      canvasU32[entry.cmdCountWord] = entry.count;
      entry.active = false;
    }
    const byteLen = canvasWordPos * 4;
    dirtyOrder = [];
    dirtyCanvases = Object.create(null);
    totalDirtyCommands = 0;
    canvasWordPos = 0;
    native.set_canvas(canvasAb, byteLen);
  }

  function canonicalSerialize(val) {
    if (val === undefined) return 'undefined';
    if (val === null || typeof val !== 'object') {
      if (typeof val === 'number' && Object.is(val, -0)) return '-0';
      return JSON.stringify(val);
    }
    if (Array.isArray(val)) {
      const parts = new Array(val.length);
      for (let i = 0; i < val.length; i++) {
        parts[i] = canonicalSerialize(val[i]);
      }
      return '[' + parts.join(',') + ']';
    }
    const keys = Object.keys(val).sort();
    const parts = new Array(keys.length);
    for (let i = 0; i < keys.length; i++) {
      const k = keys[i];
      parts[i] = JSON.stringify(k) + ':' + canonicalSerialize(val[k]);
    }
    return '{' + parts.join(',') + '}';
  }

  function flushOutputs() {
    // Evaluate computed/exported getters into dirtyKeys when changed
    const expKeys = Object.keys(exportedGetters);
    for (let i = 0; i < expKeys.length; i++) {
      const k = expKeys[i];
      const val = exportedGetters[k]();
      if (val !== null && typeof val === 'object') {
        const serial = canonicalSerialize(val);
        if (lastExported[k] !== OBJECT_EXPORTED || serial !== lastExportedSerial[k]) {
          lastExported[k] = OBJECT_EXPORTED;
          lastExportedSerial[k] = serial;
          stateValues[k] = val;
          dirtyKeys.add(k);
        }
      } else if (!Object.is(val, lastExported[k])) {
        lastExported[k] = val;
        delete lastExportedSerial[k];
        stateValues[k] = val;
        dirtyKeys.add(k);
      }
    }

    if (dirtyKeys.size > 0) {
      const diff = Object.create(null);
      for (const k of dirtyKeys) {
        const v = stateValues[k];
        diff[k] = v === undefined ? null : v;
      }
      dirtyKeys.clear();
      native.set_diff(JSON.stringify(diff));
    }

    flushCanvases();

    if (commandsDirty || logLines.length > 0 || droppedLogs > 0) {
      const meta = {};
      if (commandsDirty) {
        meta.commands = declaredCommands;
        commandsDirty = false;
      }
      if (logLines.length > 0 || droppedLogs > 0) {
        meta.logs = logLines;
        meta.dropped_logs = droppedLogs;
        logLines = [];
        droppedLogs = 0;
      }
      native.set_meta(JSON.stringify(meta));
    }
  }

  function __nana_dispatch(event) {
    if (!event || typeof event !== 'object') {
      throw new TypeError('event must be an object');
    }
    if (event.type === '__set_locale') {
      if (typeof event.locale === 'string' && event.locale) {
        hostLocale = event.locale;
      }
      return;
    }
    if (typeof event.now_ms === 'number') {
      hostNowMs = event.now_ms;
    } else {
      hostNowMs = Date.now();
    }

    const type = event.type;
    if (type === 'command' && typeof event.id === 'string') {
      const cmdFn = commandHandlers[event.id];
      if (cmdFn) cmdFn(event);
    }

    if (type === 'tick') {
      for (let i = 0; i < tickHandlers.length; i++) {
        const th = tickHandlers[i];
        if (hostNowMs - th.lastRunMs >= th.intervalMs - 1) {
          const dtMs = th.lastRunMs === -Infinity ? 0 : Math.max(0, hostNowMs - th.lastRunMs);
          th.lastRunMs = hostNowMs;
          th.fn({ nowMs: hostNowMs, dtMs: dtMs });
        }
      }
      for (const [id, t] of timers.entries()) {
        if (hostNowMs >= t.nextAt) {
          if (t.repeat) {
            t.nextAt = hostNowMs + t.interval;
          } else {
            timers.delete(id);
          }
          t.fn();
        }
      }
    }

    const handlers = eventHandlers[type];
    if (handlers) {
      for (let i = 0; i < handlers.length; i++) {
        handlers[i](event);
      }
    }
    for (let i = 0; i < wildcardHandlers.length; i++) {
      wildcardHandlers[i](event);
    }
  }

  // Expose Vue <script setup> runtime API globals
  global.reactive = reactive;
  global.computed = computed;
  global.onEvent = onEvent;
  global.onTick = onTick;
  global.defineCommand = defineCommand;
  global.useData = useData;
  global.drawCanvas = drawCanvas;
  global.exportBinding = exportBinding;
  global.__nana_dispatch = __nana_dispatch;
  global.__nana_flush = flushOutputs;
})(globalThis);
