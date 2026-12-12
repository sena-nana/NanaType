(function (global) {
  'use strict';

  const native = global.__nana_native;

  // EventMask bit positions (split into lo/hi 32-bit words for JS bitwise ops).
  const EVENT_BITS = {
    init: 0,
    tick: 1,
    command: 2,
    data: 3,
    line_start: 4,
    line_end: 5,
    speaking: 6,
    chat_message: 7,
    danmaku: 8,
    superchat: 9,
    gift: 10,
    media_update: 11,
    lyric_line: 12,
    param_change: 13,
    data_snapshot: 14,
  };
  const CUSTOM_ANY_HI_BIT = 0; // Bit 32 overall (hi bit 0)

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
  // Always receive init/data/data_snapshot if needed by host, though host controls init/data.
  function subscribeEventName(name) {
    if (name === '*') {
      maskHi = (maskHi | (1 << CUSTOM_ANY_HI_BIT)) >>> 0;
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
  const stateValues = Object.create(null);
  const exportedGetters = Object.create(null);
  const lastExported = Object.create(null);
  const dirtyKeys = new Set();
  let stateVersion = 0;
  let flushScheduled = false;

  function markDirty(key) {
    stateVersion += 1;
    dirtyKeys.add(key);
    scheduleFlush();
  }

  function scheduleFlush() {
    if (flushScheduled) return;
    flushScheduled = true;
    Promise.resolve().then(coalesceMicrotask);
  }

  function coalesceMicrotask() {
    flushScheduled = false;
  }

  function wrapNested(obj, rootKey) {
    if (obj === null || typeof obj !== 'object') return obj;
    if (obj.__isReactiveProxy) return obj;
    return new Proxy(obj, {
      get(target, prop, receiver) {
        if (prop === '__isReactiveProxy') return true;
        return Reflect.get(target, prop, receiver);
      },
      set(target, prop, value, receiver) {
        const prev = target[prop];
        if (Object.is(prev, value)) return true;
        const ok = Reflect.set(target, prop, value, receiver);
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
            scheduleFlush();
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
        lastExported[k] = undefined;
      } else {
        raw[k] = typeof v === 'object' && v !== null ? wrapNested(v, k) : v;
        stateValues[k] = raw[k];
        dirtyKeys.add(k);
      }
    }
    if (keys.length > 0) {
      scheduleFlush();
    }

    return new Proxy(raw, {
      get(target, prop, receiver) {
        if (prop === '__isReactiveProxy') return true;
        if (typeof prop === 'string' && exportedGetters[prop] && !(prop in target)) {
          return exportedGetters[prop]();
        }
        return Reflect.get(target, prop, receiver);
      },
      set(target, prop, value) {
        if (typeof prop !== 'string') return false;
        if (value && value.__isComputed) {
          exportedGetters[prop] = () => value.value;
          markDirty(prop);
          return true;
        }
        const wrapped =
          typeof value === 'object' && value !== null ? wrapNested(value, prop) : value;
        const prev = target[prop];
        if (Object.is(prev, wrapped) && typeof value !== 'object') {
          return true;
        }
        target[prop] = wrapped;
        stateValues[prop] = wrapped;
        markDirty(prop);
        return true;
      },
      deleteProperty(target, prop) {
        if (typeof prop !== 'string') return false;
        const had = prop in target;
        delete target[prop];
        delete stateValues[prop];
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
      lastExported[key] = Symbol('unset');
      scheduleFlush();
    } else if (source && source.__isComputed) {
      exportedGetters[key] = () => source.value;
      lastExported[key] = Symbol('unset');
      scheduleFlush();
    } else {
      delete exportedGetters[key];
      stateValues[key] = source;
      markDirty(key);
    }
  }

  // -------------------------------------------------------------------------
  // Events, 1 Hz Ticks (clamped), Commands, Logging, and Data Snapshots
  // -------------------------------------------------------------------------
  const eventHandlers = Object.create(null); // eventType -> fn[]
  const wildcardHandlers = [];
  const tickHandlers = []; // { fn, intervalMs, lastRunMs }
  const commandHandlers = Object.create(null);
  const declaredCommands = [];
  let commandsDirty = false;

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
    let found = false;
    for (let i = 0; i < declaredCommands.length; i++) {
      if (declaredCommands[i].id === id) {
        declaredCommands[i].label = typeof label === 'string' && label ? label : id;
        found = true;
        break;
      }
    }
    if (!found) {
      declaredCommands.push({
        id: id,
        label: typeof label === 'string' && label ? label : id,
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

  // Host snapshots & async data requests
  let snapshots = Object.create(null);
  const pendingRequests = Object.create(null);
  let requestOutbox = [];
  let nextReqToken = 1;

  function applyPointer(root, pointer) {
    if (!pointer || pointer === '' || pointer === '/') return root;
    const parts = pointer.split('/').slice(1);
    let cur = root;
    for (let i = 0; i < parts.length; i++) {
      if (cur === null || cur === undefined) return undefined;
      const seg = parts[i].replace(/~1/g, '/').replace(/~0/g, '~');
      cur = cur[seg];
    }
    return cur;
  }

  function useData(id, query) {
    if (typeof id !== 'string' || !id) {
      throw new TypeError('useData(id) requires a non-empty string ID');
    }
    const base = snapshots[id];
    if (base === undefined || query === undefined || query === null) {
      return base;
    }
    if (typeof query === 'object') {
      const target = query.pointer ? applyPointer(base, query.pointer) : base;
      if (query.kind === 'slice' && Array.isArray(target)) {
        const start = Math.max(0, query.start | 0);
        const count = Math.max(0, query.count | 0);
        return target.slice(start, start + count);
      }
      return target;
    }
    return base;
  }

  function requestData(id, query) {
    if (typeof id !== 'string' || !id || id.length > 128) {
      throw new TypeError('data ID must be a short string');
    }
    if (typeof query !== 'object' || query === null || Array.isArray(query)) {
      throw new TypeError('data query must be an object');
    }
    if (Object.keys(pendingRequests).length >= 8) {
      throw new RangeError('at most 8 pending data requests');
    }
    const token = nextReqToken++;
    pendingRequests[token] = true;
    requestOutbox.push({ token: token, id: id, query: query });
    subscribeEventName('data');
    return token;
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
    data: { request: requestData },
  };
  global.console = {
    debug: (...args) => pushLog('debug', args.join(' ')),
    log: (...args) => pushLog('info', args.join(' ')),
    info: (...args) => pushLog('info', args.join(' ')),
    warn: (...args) => pushLog('warn', args.join(' ')),
    error: (...args) => pushLog('error', args.join(' ')),
  };

  // -------------------------------------------------------------------------
  // Packed Binary Canvas DrawCommand Buffer Writer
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

  let canvasAb = new ArrayBuffer(16384);
  let canvasU8 = new Uint8Array(canvasAb);
  let canvasU32 = new Uint32Array(canvasAb);
  let canvasF32 = new Float32Array(canvasAb);
  let canvasWordPos = 0;
  let dirtyCanvases = Object.create(null); // id -> { id, width, height, words, count }

  function ensureCanvasWords(extraWords) {
    const neededBytes = (canvasWordPos + extraWords) * 4;
    if (neededBytes <= canvasAb.byteLength) return;
    if (neededBytes > MAX_CANVAS_BYTES) {
      throw new RangeError('canvas binary buffer exceeds 256 KiB budget');
    }
    let nextCap = canvasAb.byteLength * 2;
    while (nextCap < neededBytes) nextCap *= 2;
    if (nextCap > MAX_CANVAS_BYTES) nextCap = MAX_CANVAS_BYTES;
    const nextAb = new ArrayBuffer(nextCap);
    const nextU8 = new Uint8Array(nextAb);
    nextU8.set(canvasU8.subarray(0, canvasWordPos * 4));
    canvasAb = nextAb;
    canvasU8 = nextU8;
    canvasU32 = new Uint32Array(canvasAb);
    canvasF32 = new Float32Array(canvasAb);
  }

  function packColor(color) {
    if (typeof color === 'number') {
      return color >>> 0;
    }
    if (Array.isArray(color)) {
      const r = (color[0] | 0) & 0xff;
      const g = (color[1] | 0) & 0xff;
      const b = (color[2] | 0) & 0xff;
      const a = color.length >= 4 ? (color[3] | 0) & 0xff : 255;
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

    // Reserve scratch area in reusable buffer or build per-canvas command slice.
    // To allow multiple canvases in one dispatch, pack directly at canvasWordPos
    // after writing a placeholder canvas header if flushing, OR buffer per canvas:
    // Fast path: write into temporary staging words in canvasAb when drawing,
    // and pack all dirtyCanvases on flush.
    const startWord = 0;
    canvasWordPos = 0;
    let cmdCount = 0;

    function countCheck() {
      if (cmdCount >= MAX_CANVAS_COMMANDS) {
        throw new RangeError('canvas draw command limit (2048) exceeded');
      }
      cmdCount += 1;
    }

    const ctx = {
      clear(color) {
        countCheck();
        ensureCanvasWords(2);
        canvasU32[canvasWordPos++] = OP_CLEAR;
        canvasU32[canvasWordPos++] = packColor(color);
      },
      rect(x, y, rw, rh, color) {
        countCheck();
        ensureCanvasWords(6);
        canvasU32[canvasWordPos++] = OP_RECT;
        canvasF32[canvasWordPos++] = x;
        canvasF32[canvasWordPos++] = y;
        canvasF32[canvasWordPos++] = rw;
        canvasF32[canvasWordPos++] = rh;
        canvasU32[canvasWordPos++] = packColor(color);
      },
      roundRect(x, y, rw, rh, radius, color) {
        countCheck();
        ensureCanvasWords(7);
        canvasU32[canvasWordPos++] = OP_ROUND_RECT;
        canvasF32[canvasWordPos++] = x;
        canvasF32[canvasWordPos++] = y;
        canvasF32[canvasWordPos++] = rw;
        canvasF32[canvasWordPos++] = rh;
        canvasF32[canvasWordPos++] = radius;
        canvasU32[canvasWordPos++] = packColor(color);
      },
      circle(cx, cy, radius, color) {
        countCheck();
        ensureCanvasWords(5);
        canvasU32[canvasWordPos++] = OP_CIRCLE;
        canvasF32[canvasWordPos++] = cx;
        canvasF32[canvasWordPos++] = cy;
        canvasF32[canvasWordPos++] = radius;
        canvasU32[canvasWordPos++] = packColor(color);
      },
      line(x1, y1, x2, y2, color, lineWidth) {
        countCheck();
        ensureCanvasWords(7);
        canvasU32[canvasWordPos++] = OP_LINE;
        canvasF32[canvasWordPos++] = x1;
        canvasF32[canvasWordPos++] = y1;
        canvasF32[canvasWordPos++] = x2;
        canvasF32[canvasWordPos++] = y2;
        canvasF32[canvasWordPos++] = lineWidth === undefined ? 1.0 : lineWidth;
        canvasU32[canvasWordPos++] = packColor(color);
      },
      polyline(points, color, lineWidth, closed) {
        countCheck();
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
      },
      text(x, y, str, color, size) {
        countCheck();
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
      },
    };

    if (typeof fn === 'function') {
      fn(ctx);
      const slice = canvasU32.slice(startWord, canvasWordPos);
      dirtyCanvases[canvasId] = {
        id: canvasId,
        width: w,
        height: h,
        count: cmdCount,
        words: slice,
      };
      scheduleFlush();
      return { id: canvasId, commandCount: cmdCount };
    }
    return ctx;
  }

  // -------------------------------------------------------------------------
  // Flush dirty state diff, packed canvases, and host meta
  // -------------------------------------------------------------------------
  function flushCanvases() {
    const ids = Object.keys(dirtyCanvases);
    if (ids.length === 0) return;

    // Total words needed: 2 (magic + canvas_count) + sum(1 + idWords + 3 + cmdWords)
    let totalWords = 2;
    let totalCommands = 0;
    const encodedIds = [];
    for (let i = 0; i < ids.length; i++) {
      const c = dirtyCanvases[ids[i]];
      totalCommands += c.count;
      if (totalCommands > MAX_CANVAS_COMMANDS) {
        throw new RangeError('total canvas draw commands exceed 2048');
      }
      const idBytes = utf8ByteLen(c.id);
      const idWords = (idBytes + 3) >> 2;
      encodedIds.push({ c, idBytes, idWords });
      totalWords += 1 + idWords + 3 + c.words.length;
    }

    canvasWordPos = 0;
    ensureCanvasWords(totalWords);
    canvasU32[canvasWordPos++] = CANVAS_MAGIC;
    canvasU32[canvasWordPos++] = encodedIds.length;
    for (let i = 0; i < encodedIds.length; i++) {
      const entry = encodedIds[i];
      const c = entry.c;
      canvasU32[canvasWordPos++] = entry.idBytes;
      const byteStart = canvasWordPos * 4;
      encodeUtf8Into(c.id, byteStart);
      for (let b = entry.idBytes; b < entry.idWords * 4; b++) {
        canvasU8[byteStart + b] = 0;
      }
      canvasWordPos += entry.idWords;
      canvasF32[canvasWordPos++] = c.width;
      canvasF32[canvasWordPos++] = c.height;
      canvasU32[canvasWordPos++] = c.count;
      canvasU32.set(c.words, canvasWordPos);
      canvasWordPos += c.words.length;
    }

    dirtyCanvases = Object.create(null);
    native.set_canvas(canvasAb, canvasWordPos * 4);
  }

  function flushOutputs() {
    flushScheduled = false;

    // Evaluate computed/exported getters into dirtyKeys when changed
    const expKeys = Object.keys(exportedGetters);
    for (let i = 0; i < expKeys.length; i++) {
      const k = expKeys[i];
      const val = exportedGetters[k]();
      if (!Object.is(val, lastExported[k])) {
        lastExported[k] = val;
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

    if (commandsDirty || requestOutbox.length > 0 || logLines.length > 0 || droppedLogs > 0) {
      const meta = {};
      if (commandsDirty) {
        meta.commands = declaredCommands;
        commandsDirty = false;
      }
      if (requestOutbox.length > 0) {
        meta.requests = requestOutbox;
        requestOutbox = [];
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
    if (typeof event.now_ms === 'number') {
      hostNowMs = event.now_ms;
    }

    const type = event.type;
    if (type === '__init_snapshots') {
      if (event.snapshots && typeof event.snapshots === 'object') {
        snapshots = event.snapshots;
      }
      return;
    }
    if (type === 'data_snapshot') {
      if (event.snapshots && typeof event.snapshots === 'object') {
        const keys = Object.keys(event.snapshots);
        for (let i = 0; i < keys.length; i++) {
          snapshots[keys[i]] = event.snapshots[keys[i]];
        }
      }
    } else if (type === 'data') {
      const filtered = [];
      const incoming = Array.isArray(event.results) ? event.results : [];
      for (let i = 0; i < incoming.length; i++) {
        const r = incoming[i];
        if (pendingRequests[r.token]) {
          delete pendingRequests[r.token];
          filtered.push(r);
        }
      }
      event = { type: 'data', results: filtered };
    } else if (type !== 'tick') {
      // Unanswered requests expire at the next host event (except background 1 Hz tick).
      for (const tok of Object.keys(pendingRequests)) {
        delete pendingRequests[tok];
      }
    }

    if (type === 'command' && typeof event.id === 'string') {
      const cmdFn = commandHandlers[event.id];
      if (cmdFn) cmdFn(event);
    }

    if (type === 'tick') {
      for (let i = 0; i < tickHandlers.length; i++) {
        const th = tickHandlers[i];
        if (hostNowMs - th.lastRunMs >= th.intervalMs - 1) {
          th.lastRunMs = hostNowMs;
          th.fn(event);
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

    // Schedule microtask coalescer; C host calls __nana_flush() after draining all jobs.
    scheduleFlush();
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
