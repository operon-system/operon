async function runOperonOfflineStealthProbe(botdBundleFn, expected) {
  const checks = [];
  const addCheck = (id, category, label, status, actual, expectedVal, detail) => {
    checks.push({
      id,
      category,
      label,
      status,
      actual: actual == null ? '' : String(actual),
      expected: expectedVal == null ? null : String(expectedVal),
      detail: detail == null ? null : String(detail),
    });
  };

  function fnv1a64Hex(input) {
    let h1 = 0x811c9dc5;
    let h2 = 0x811c9dc5;
    const str = String(input || '');
    for (let i = 0; i < str.length; i += 1) {
      const ch = str.charCodeAt(i);
      h1 ^= ch & 0xff;
      h1 = Math.imul(h1, 0x01000193) >>> 0;
      h2 ^= (ch >> 8) ^ (i & 0xff);
      h2 = Math.imul(h2, 0x01000193) >>> 0;
    }
    return (
      h1.toString(16).padStart(8, '0') + h2.toString(16).padStart(8, '0')
    );
  }

  function withTimeout(promise, ms, fallbackValue) {
    let timer;
    return Promise.race([
      Promise.resolve(promise).catch(() => fallbackValue),
      new Promise((resolve) => {
        timer = setTimeout(() => resolve(fallbackValue), ms);
      }),
    ]).finally(() => {
      if (timer) clearTimeout(timer);
    });
  }

  // 1. BotD v2.0.0 Engine (100% offline, monitoring: false)
  let botdDetected = false;
  let botdKind = null;
  let botdSignals = {};
  try {
    const exportsObj = {};
    const moduleObj = { exports: exportsObj };
    botdBundleFn(exportsObj, moduleObj);
    const loadFn = moduleObj.exports.load || exportsObj.load;
    if (typeof loadFn !== 'function') {
      throw new Error('BotD load() export missing');
    }
    const detector = await loadFn({ monitoring: false });
    const detection = detector.detect();
    const detections = detector.getDetections ? detector.getDetections() : {};
    const components = detector.getComponents ? detector.getComponents() : {};
    botdDetected = Boolean(detection && detection.bot);
    botdKind = botdDetected ? detection.botKind || 'unknown' : null;
    botdSignals = detections || {};

    addCheck(
      'botd_overall',
      'botd',
      'FingerprintJS BotD Engine',
      botdDetected ? 'fail' : 'pass',
      botdDetected ? `bot (${botdKind})` : 'clean (human-like)',
      'clean',
      botdDetected
        ? `Triggered detector: ${botdKind}`
        : `Evaluated ${Object.keys(components || {}).length} automation signals offline`,
    );
  } catch (err) {
    addCheck(
      'botd_overall',
      'botd',
      'FingerprintJS BotD Engine',
      'warn',
      'error',
      'clean',
      err && err.message ? err.message : String(err),
    );
  }

  // 2. BOT & CDP Leak Checks (hasWebdriver, hasCDP, hasUserAgent, hasNavigator, sourceURL, CDC)
  const webdriverFlag = navigator.webdriver;
  const webdriverDesc = Object.getOwnPropertyDescriptor(
    Navigator.prototype,
    'webdriver',
  );
  addCheck(
    'navigator_webdriver',
    'botd',
    'hasWebdriver (navigator.webdriver)',
    webdriverFlag === true ? 'fail' : 'pass',
    String(webdriverFlag),
    'false',
    webdriverDesc && typeof webdriverDesc.get === 'function'
      ? 'Native getter intact'
      : 'Property descriptor checked',
  );

  let runtimeEnableTriggered = false;
  try {
    const errProbe = new Error('operon_cdp_probe');
    Object.defineProperty(errProbe, 'stack', {
      configurable: true,
      get() {
        runtimeEnableTriggered = true;
        return 'probe';
      },
    });
    console.debug(errProbe);
  } catch {
    // Ignore console restriction
  }
  addCheck(
    'has_cdp',
    'botd',
    'hasCDP (Runtime.enable Stack Leak)',
    runtimeEnableTriggered ? 'warn' : 'pass',
    runtimeEnableTriggered ? 'true (active DevTools / Runtime)' : 'false',
    'false',
    runtimeEnableTriggered
      ? 'Error.stack getter ran on console.debug (expected if live DevTools attached)'
      : 'Zero CDP Runtime.enable stack serialization leak',
  );

  const ua = String(navigator.userAgent || '');
  const appVer = String(navigator.appVersion || '');
  const hasHeadlessToken = /headless/i.test(ua) || /headless/i.test(appVer);
  const uaMismatch = appVer ? !ua.includes(appVer) : false;
  addCheck(
    'has_user_agent',
    'botd',
    'hasUserAgent (UA & Headless Token)',
    hasHeadlessToken || uaMismatch ? 'fail' : 'pass',
    hasHeadlessToken ? 'Headless token exposed' : uaMismatch ? 'UA != appVersion' : 'false (consistent)',
    'consistent',
    ua.slice(0, 120),
  );

  const hasChromeRuntime =
    typeof window.chrome === 'object' && window.chrome !== null;
  const navLangCount = Array.isArray(navigator.languages)
    ? navigator.languages.length
    : 0;
  const navSuspicious = !hasChromeRuntime || navLangCount === 0;
  addCheck(
    'has_navigator',
    'botd',
    'hasNavigator & window.chrome',
    navSuspicious ? 'warn' : 'pass',
    `chrome=${hasChromeRuntime}, langs=${navLangCount}`,
    'chrome=true, langs>=1',
    navSuspicious
      ? 'Missing window.chrome or empty navigator.languages'
      : 'Navigator invariants match standard Chrome',
  );

  let stackText = '';
  try {
    stackText = String(new Error('operon_stack_probe').stack || '');
  } catch {
    stackText = '';
  }
  const hasTraceLeak =
    /(?:pptr:|__playwright|puppeteer|selenium|webdriver)/i.test(stackText);
  addCheck(
    'source_url_leak',
    'botd',
    'Stack / sourceURL Automation Trace',
    hasTraceLeak ? 'fail' : 'pass',
    hasTraceLeak ? 'leak pattern detected' : 'clean',
    'clean',
    hasTraceLeak ? stackText.slice(0, 180) : null,
  );

  const markerRegex =
    /^(?:\$?cdc_|__webdriver|__selenium|__fxdriver|__driver_|__lastWatir|__nightmare|__phantomas|domAutomation|__playwright|__pw_|__pwInitScripts|__puppeteer_utility_world__|__puppeteer_evaluation_script__|_Selenium_IDE_Recorder|calledSelenium)/i;
  const foundMarkers = [];
  for (const key of Object.getOwnPropertyNames(window)) {
    if (markerRegex.test(key)) foundMarkers.push(`window.${key}`);
  }
  if (window.document) {
    for (const key of Object.getOwnPropertyNames(window.document)) {
      if (markerRegex.test(key)) foundMarkers.push(`document.${key}`);
    }
  }
  addCheck(
    'dom_markers',
    'botd',
    'Window & Document CDC Markers',
    foundMarkers.length > 0 ? 'fail' : 'pass',
    foundMarkers.length > 0 ? foundMarkers.join(', ') : 'none',
    'none',
    foundMarkers.length > 0
      ? 'Automation globals exposed on window/document'
      : 'No WebDriver / Playwright / Puppeteer / CDC markers found',
  );

  // 2b. Rebrowser / CreepJS Native Prototype & toString() Integrity Check
  const tamperedApis = [];
  try {
    const fnToString = Function.prototype.toString;
    const fnToStringSrc = fnToString.call(fnToString);
    if (!/\[native code\]/.test(fnToStringSrc)) {
      tamperedApis.push('Function.prototype.toString');
    }
    const inspectGetter = (proto, prop, label) => {
      if (!proto) return;
      const desc = Object.getOwnPropertyDescriptor(proto, prop);
      if (desc && typeof desc.get === 'function') {
        const src = fnToString.call(desc.get);
        if (!/\[native code\]/.test(src)) {
          tamperedApis.push(label);
        }
      }
    };
    const inspectMethod = (proto, prop, label) => {
      if (!proto || typeof proto[prop] !== 'function') return;
      const src = fnToString.call(proto[prop]);
      if (!/\[native code\]/.test(src)) {
        tamperedApis.push(label);
      }
    };
    inspectGetter(Navigator.prototype, 'webdriver', 'Navigator.webdriver');
    inspectGetter(Navigator.prototype, 'plugins', 'Navigator.plugins');
    inspectGetter(Navigator.prototype, 'languages', 'Navigator.languages');
    if (typeof Permissions !== 'undefined') {
      inspectMethod(Permissions.prototype, 'query', 'Permissions.query');
    }
    inspectMethod(
      HTMLCanvasElement.prototype,
      'toDataURL',
      'HTMLCanvasElement.toDataURL',
    );
    if (typeof WebGLRenderingContext !== 'undefined') {
      inspectMethod(
        WebGLRenderingContext.prototype,
        'getParameter',
        'WebGL.getParameter',
      );
    }
  } catch {
    // Ignore prototype inspection edge errors
  }
  addCheck(
    'native_to_string',
    'botd',
    'Native Prototype & toString() Integrity',
    tamperedApis.length > 0 ? 'fail' : 'pass',
    tamperedApis.length > 0
      ? `tampered (${tamperedApis.join(', ')})`
      : 'native ([native code])',
    'native ([native code])',
    tamperedApis.length > 0
      ? 'JS stealth override or prototype tampering detected (CreepJS nativeTampering)'
      : 'All inspected Navigator, Canvas, WebGL & Permissions APIs report native code',
  );

  // 2c. Headless Window & Pointer Invariants
  const outerZero = window.outerWidth === 0 || window.outerHeight === 0;
  const finePointer =
    typeof window.matchMedia === 'function'
      ? window.matchMedia('(any-pointer: fine)').matches
      : true;
  const canHover =
    typeof window.matchMedia === 'function'
      ? window.matchMedia('(hover: hover)').matches
      : true;
  addCheck(
    'headless_window_pointer',
    'botd',
    'Viewport Outer Box & Pointer Media',
    outerZero ? 'fail' : !finePointer || !canHover ? 'warn' : 'pass',
    `outer=${window.outerWidth}x${window.outerHeight}, fine=${finePointer}, hover=${canHover}`,
    'outer>0, fine=true, hover=true',
    outerZero
      ? 'Zero outerWidth/outerHeight strongly signals unpatched headless Chromium'
      : 'Desktop pointer and hover media queries match real user environment',
  );

  // 3. HARDWARE Signals (Audio, WebGL, GPU, Architecture, CPU, RAM, Resolution, Media Devices, Storage)
  const audioHash = await withTimeout(
    (async () => {
      const Ctx =
        window.OfflineAudioContext || window.webkitOfflineAudioContext;
      if (!Ctx) return 'unsupported';
      const ctx = new Ctx(1, 4096, 44100);
      const osc = ctx.createOscillator();
      osc.type = 'triangle';
      osc.frequency.value = 10000;
      const comp = ctx.createDynamicsCompressor();
      comp.threshold.value = -50;
      comp.knee.value = 40;
      comp.ratio.value = 12;
      comp.attack.value = 0;
      comp.release.value = 0.25;
      osc.connect(comp);
      comp.connect(ctx.destination);
      osc.start(0);
      const buf = await ctx.startRendering();
      const ch = buf.getChannelData(0);
      let sum = '';
      for (let i = 450; i < 650; i += 1) {
        sum += ch[i].toFixed(6);
      }
      return fnv1a64Hex(sum);
    })(),
    400,
    'timeout',
  );
  addCheck(
    'audio_hash',
    'hardware',
    'AudioContext Fingerprint',
    audioHash === 'unsupported' || audioHash === 'timeout' ? 'warn' : 'pass',
    audioHash,
    null,
    'OfflineAudioContext buffer hash',
  );

  let webglVendor = '';
  let webglRenderer = '';
  let webglHash = '';
  let webglError = null;
  try {
    const canvas = document.createElement('canvas');
    canvas.width = 64;
    canvas.height = 64;
    const gl =
      canvas.getContext('webgl') || canvas.getContext('experimental-webgl');
    if (gl) {
      const dbg = gl.getExtension('WEBGL_debug_renderer_info');
      webglVendor = dbg
        ? String(gl.getParameter(dbg.UNMASKED_VENDOR_WEBGL) || '')
        : String(gl.getParameter(gl.VENDOR) || '');
      webglRenderer = dbg
        ? String(gl.getParameter(dbg.UNMASKED_RENDERER_WEBGL) || '')
        : String(gl.getParameter(gl.RENDERER) || '');
      const exts = (gl.getSupportedExtensions() || []).join(',');
      webglHash = fnv1a64Hex(`${webglVendor}|${webglRenderer}|${exts}`);
    } else {
      webglError = 'WebGL context unavailable';
    }
  } catch (err) {
    webglError = err && err.message ? err.message : String(err);
  }
  const softwareRenderer = /(?:swiftshader|llvmpipe|softpipe)/i.test(
    `${webglVendor} ${webglRenderer}`,
  );
  addCheck(
    'webgl_gpu',
    'hardware',
    'WebGL Hash & GPU Renderer',
    webglError ? 'warn' : softwareRenderer ? 'warn' : 'pass',
    webglError || `${webglHash} · ${webglRenderer || webglVendor}`,
    null,
    softwareRenderer
      ? 'Software renderer reported (typical under headless --disable-gpu)'
      : webglVendor || null,
  );

  const uadHints = await withTimeout(
    navigator.userAgentData && navigator.userAgentData.getHighEntropyValues
      ? navigator.userAgentData.getHighEntropyValues([
          'architecture',
          'bitness',
          'platformVersion',
        ])
      : Promise.resolve(null),
    300,
    null,
  );
  const isSecure = Boolean(window.isSecureContext);
  const archStr = uadHints
    ? `${uadHints.architecture || 'unknown'} (${uadHints.bitness || '?'}bit)`
    : isSecure
      ? 'unavailable'
      : 'secure-context only (about:blank)';
  addCheck(
    'architecture',
    'hardware',
    'CPU Architecture (Client Hints)',
    uadHints ? 'pass' : isSecure ? 'warn' : 'pass',
    archStr,
    null,
    uadHints && uadHints.platformVersion
      ? `platformVersion: ${uadHints.platformVersion}`
      : isSecure
        ? null
        : 'Open any HTTPS tab or check attached live session for High-Entropy Client Hints',
  );

  const mediaKinds = await withTimeout(
    navigator.mediaDevices && navigator.mediaDevices.enumerateDevices
      ? navigator.mediaDevices
          .enumerateDevices()
          .then((list) => [...new Set(list.map((d) => d.kind))].sort())
      : Promise.resolve([]),
    300,
    [],
  );
  addCheck(
    'media_devices',
    'hardware',
    'Media Devices',
    mediaKinds.length > 0 ? 'pass' : isSecure ? 'warn' : 'pass',
    mediaKinds.length > 0
      ? mediaKinds.join(', ')
      : isSecure
        ? 'none'
        : 'secure-context only (about:blank)',
    null,
    null,
  );

  const storageQuotaGb = await withTimeout(
    navigator.storage && navigator.storage.estimate
      ? navigator.storage
          .estimate()
          .then((est) =>
            est && est.quota
              ? `${Math.round(est.quota / (1024 * 1024 * 1024))} GB`
              : 'unknown',
          )
      : Promise.resolve('unsupported'),
    300,
    'unknown',
  );
  addCheck(
    'storage_quota',
    'hardware',
    'Storage Quota',
    'pass',
    storageQuotaGb,
    null,
    null,
  );

  const actualCores = navigator.hardwareConcurrency;
  const wantCores = expected && expected.hardwareConcurrency;
  addCheck(
    'hardware_concurrency',
    'hardware',
    'Hardware Concurrency (CPU)',
    wantCores ? (actualCores === wantCores ? 'pass' : 'warn') : 'pass',
    actualCores,
    wantCores || null,
    null,
  );

  const actualMem = navigator.deviceMemory;
  const wantMem = expected && expected.deviceMemoryGb;
  const cappedMem = wantMem ? Math.min(Number(wantMem), 8) : null;
  addCheck(
    'device_memory',
    'hardware',
    'Device Memory (GB)',
    actualMem == null
      ? isSecure
        ? 'warn'
        : 'pass'
      : wantMem
        ? actualMem === cappedMem || actualMem === wantMem
          ? 'pass'
          : 'warn'
        : 'pass',
    actualMem ?? (isSecure ? 'unsupported' : 'secure-context only'),
    wantMem
      ? wantMem > 8
        ? `${cappedMem} (spec cap from ${wantMem})`
        : wantMem
      : null,
    null,
  );

  const actualScreen = `${window.screen.width}x${window.screen.height}@${window.devicePixelRatio}x`;
  const wantScreen =
    expected && expected.screenWidth && expected.screenHeight
      ? `${expected.screenWidth}x${expected.screenHeight}@${expected.devicePixelRatio || 1}x`
      : null;
  const screenOk =
    !wantScreen ||
    (window.screen.width === expected.screenWidth &&
      window.screen.height === expected.screenHeight) ||
    (window.outerWidth === expected.screenWidth &&
      window.outerHeight === expected.screenHeight);
  addCheck(
    'screen_metrics',
    'hardware',
    'Resolution & Pixel Ratio',
    screenOk ? 'pass' : 'warn',
    actualScreen,
    wantScreen,
    `outer: ${window.outerWidth}x${window.outerHeight}`,
  );

  // 4. SOFTWARE Checks (Canvas hash, ClientRects hash, SVG metrics, Plugins/Mime hash, Timing/Stack)
  let canvasHash = 'unavailable';
  try {
    const c = document.createElement('canvas');
    c.width = 220;
    c.height = 48;
    const ctx = c.getContext('2d');
    if (ctx) {
      ctx.textBaseline = 'top';
      ctx.font = '14px Arial';
      ctx.fillStyle = '#f60';
      ctx.fillRect(10, 4, 80, 20);
      ctx.fillStyle = '#069';
      ctx.fillText('Operon Stealth Probe ⚡', 4, 18);
      canvasHash = fnv1a64Hex(c.toDataURL());
    }
  } catch {
    canvasHash = 'blocked';
  }
  addCheck(
    'canvas_hash',
    'software',
    'Canvas 2D Hash',
    canvasHash === 'unavailable' || canvasHash === 'blocked' ? 'warn' : 'pass',
    canvasHash,
    null,
    null,
  );

  let clientRectsHash = 'unavailable';
  let svgLength = '';
  try {
    if (document.body) {
      const box = document.createElement('div');
      box.style.cssText =
        'position:absolute;left:-9999px;font-size:13.37px;transform:rotate(1.5deg);';
      box.textContent = 'ClientRects & SVG Metrics';
      document.body.appendChild(box);
      const rects = [...box.getClientRects()].map(
        (r) => `${r.left.toFixed(4)}:${r.top.toFixed(4)}:${r.width.toFixed(4)}`,
      );
      clientRectsHash = fnv1a64Hex(rects.join('|'));
      box.remove();
    }
    const svgNs = 'http://www.w3.org/2000/svg';
    const path = document.createElementNS(svgNs, 'path');
    path.setAttribute('d', 'M10 10 H 90 V 90 Z');
    if (typeof path.getTotalLength === 'function') {
      svgLength = String(Number(path.getTotalLength().toFixed(4)));
    }
  } catch {
    // Ignore DOM restriction on special schemes
  }
  addCheck(
    'client_rects',
    'software',
    'ClientRects & SVG Geometry',
    'pass',
    svgLength ? `${clientRectsHash} (SVG len: ${svgLength})` : clientRectsHash,
    null,
    null,
  );

  // 4b. Font Metrics Probe (CreepJS text-width delta vs fallback)
  let fontHash = 'unavailable';
  let detectedFontCount = 0;
  try {
    const fc = document.createElement('canvas');
    const fctx = fc.getContext('2d');
    if (fctx) {
      const sampleText = 'mmmmmmmmmmlli1234567890 Operon';
      const baseFamilies = ['monospace', 'sans-serif', 'serif'];
      const testFonts = [
        'Arial',
        'Times New Roman',
        'Courier New',
        'Segoe UI',
        'Helvetica Neue',
        'DejaVu Sans',
      ];
      const baseWidths = {};
      for (const base of baseFamilies) {
        fctx.font = `72px ${base}`;
        baseWidths[base] = fctx.measureText(sampleText).width;
      }
      const sigParts = [];
      for (const fontName of testFonts) {
        let distinct = false;
        for (const base of baseFamilies) {
          fctx.font = `72px "${fontName}", ${base}`;
          const w = fctx.measureText(sampleText).width;
          sigParts.push(`${fontName}:${base}=${w.toFixed(2)}`);
          if (Math.abs(w - baseWidths[base]) > 0.01) {
            distinct = true;
          }
        }
        if (distinct) detectedFontCount += 1;
      }
      fontHash = fnv1a64Hex(sigParts.join('|'));
    }
  } catch {
    fontHash = 'blocked';
  }
  addCheck(
    'font_metrics',
    'software',
    'OS Font Rendering Metrics',
    detectedFontCount > 0 ? 'pass' : 'warn',
    `${fontHash} (${detectedFontCount}/6 fonts)`,
    '>=1 rendered OS font',
    detectedFontCount === 0
      ? 'Only generic font fallbacks measured (common in minimal headless containers)'
      : 'Canvas TextMetrics verified non-generic OS font glyphs',
  );

  const pluginsNames = navigator.plugins
    ? [...navigator.plugins].map((p) => `${p.name}:${p.filename}`).join('|')
    : '';
  const mimeNames = navigator.mimeTypes
    ? [...navigator.mimeTypes].map((m) => m.type).join('|')
    : '';
  const pluginsLen = navigator.plugins ? navigator.plugins.length : 0;
  const mimeLen = navigator.mimeTypes ? navigator.mimeTypes.length : 0;
  const pluginsHash = fnv1a64Hex(pluginsNames);
  const mimeHash = fnv1a64Hex(mimeNames);
  addCheck(
    'plugins_mime',
    'software',
    'Plugins & MIME Types Hash',
    pluginsLen > 0 && mimeLen > 0 ? 'pass' : 'warn',
    `${pluginsHash} (${pluginsLen}p) / ${mimeHash} (${mimeLen}m)`,
    null,
    pluginsLen === 0 ? 'Empty plugin list can indicate headless mode' : null,
  );

  const t0 = performance.now();
  const t1 = performance.now();
  const timingRes = Number((t1 - t0).toFixed(6));
  let stackDepth = 0;
  try {
    const recurse = () => {
      stackDepth += 1;
      recurse();
    };
    recurse();
  } catch {
    // Expected RangeError at stack limit
  }
  addCheck(
    'timing_stack',
    'software',
    'Timing Resolution & Stack Depth',
    'pass',
    `${timingRes}ms · depth ${stackDepth}`,
    null,
    null,
  );

  // 5. BROWSER & NETWORK Checks (Platform, Language, Timezone, WebRTC Local Leak)
  const actualPlat = String(navigator.platform || '');
  const uadPlat =
    navigator.userAgentData && navigator.userAgentData.platform
      ? String(navigator.userAgentData.platform)
      : '';
  const wantOs = expected && expected.osPlatform ? String(expected.osPlatform).toLowerCase() : '';
  const platformOk =
    !wantOs ||
    (wantOs === 'windows' && /win/i.test(actualPlat)) ||
    (wantOs === 'macos' && /mac/i.test(actualPlat)) ||
    (wantOs === 'linux' && /linux/i.test(actualPlat));
  addCheck(
    'platform_consistency',
    'browser',
    'OS Platform Consistency',
    platformOk ? 'pass' : 'fail',
    uadPlat ? `${actualPlat} (CH: ${uadPlat})` : actualPlat,
    expected && expected.osPlatform ? expected.osPlatform : null,
    platformOk ? null : 'navigator.platform does not match profile OS setting',
  );

  const actualLang = navigator.language || '';
  const wantLang =
    expected && expected.lang && expected.lang !== 'auto'
      ? String(expected.lang)
      : null;
  const langOk =
    !wantLang || actualLang.toLowerCase() === wantLang.toLowerCase();
  addCheck(
    'locale_match',
    'browser',
    'Browser Language & List',
    langOk ? 'pass' : 'warn',
    `${actualLang} [${(navigator.languages || []).join(', ')}]`,
    wantLang,
    null,
  );

  const actualTz =
    Intl.DateTimeFormat().resolvedOptions().timeZone || 'unknown';
  const tzOffsetMin = -new Date().getTimezoneOffset();
  const tzSign = tzOffsetMin >= 0 ? '+' : '-';
  const tzAbsH = Math.floor(Math.abs(tzOffsetMin) / 60);
  const gmtText = `GMT${tzSign}${tzAbsH}`;
  const wantTz =
    expected && expected.timezone && expected.timezone !== 'auto'
      ? String(expected.timezone)
      : null;
  const tzOk =
    !wantTz || actualTz.toLowerCase() === wantTz.toLowerCase();
  addCheck(
    'timezone_match',
    'browser',
    'Timezone Spoofing',
    tzOk ? 'pass' : 'fail',
    `${actualTz} (${gmtText})`,
    wantTz,
    null,
  );

  // Offline WebRTC local host ICE candidate leak check (zero STUN servers!)
  const webrtcResult = await withTimeout(
    new Promise((resolve) => {
      const Ctor = window.RTCPeerConnection || window.webkitRTCPeerConnection;
      if (!Ctor) {
        resolve({ ips: [], state: 'disabled' });
        return;
      }
      const ips = new Set();
      let pc;
      try {
        pc = new Ctor({ iceServers: [] });
        pc.createDataChannel('probe');
        pc.onicecandidate = (evt) => {
          if (!evt || !evt.candidate) {
            pc.close();
            resolve({ ips: [...ips], state: 'ready' });
            return;
          }
          const cand = String(evt.candidate.candidate || '');
          const m = cand.match(
            /([0-9]{1,3}(?:\.[0-9]{1,3}){3}|[a-f0-9]{1,4}(?::[a-f0-9]{0,4}){2,7})/i,
          );
          if (m && m[1]) ips.add(m[1]);
        };
        pc.createOffer()
          .then((offer) => pc.setLocalDescription(offer))
          .catch(() => resolve({ ips: [], state: 'blocked' }));
      } catch {
        resolve({ ips: [], state: 'blocked' });
      }
    }),
    350,
    { ips: [], state: 'timeout' },
  );
  const wantWebRtc = expected && expected.webrtcMode ? String(expected.webrtcMode) : 'proxy_shielded';
  const leakedHostIps = Array.isArray(webrtcResult.ips) ? webrtcResult.ips : [];
  const webrtcFail =
    wantWebRtc === 'disabled' && leakedHostIps.length > 0;
  addCheck(
    'webrtc_ice',
    'browser',
    'WebRTC IP Leak Check',
    webrtcFail ? 'fail' : leakedHostIps.length > 0 ? 'warn' : 'pass',
    leakedHostIps.length > 0 ? leakedHostIps.join(', ') : `null (${webrtcResult.state})`,
    wantWebRtc === 'disabled' ? 'null (disabled)' : 'null (shielded)',
    `Policy: ${wantWebRtc}`,
  );

  // 5b. Dedicated Web Worker Navigator Parity (CreepJS / Turnstile Check)
  const workerProbe = await withTimeout(
    new Promise((resolve) => {
      if (typeof Worker === 'undefined' || typeof Blob === 'undefined') {
        resolve({ status: 'unsupported' });
        return;
      }
      let url = '';
      let worker = null;
      const cleanup = () => {
        if (worker) {
          try {
            worker.terminate();
          } catch {
            // ignore
          }
        }
        if (url) {
          try {
            URL.revokeObjectURL(url);
          } catch {
            // ignore
          }
        }
      };
      try {
        const code =
          'self.onmessage=function(){self.postMessage({ua:navigator.userAgent,plat:navigator.platform,cores:navigator.hardwareConcurrency,lang:navigator.language});};';
        url = URL.createObjectURL(
          new Blob([code], { type: 'application/javascript' }),
        );
        worker = new Worker(url);
        worker.onmessage = (evt) => {
          const payload = evt && evt.data ? evt.data : {};
          cleanup();
          resolve({ status: 'ok', payload });
        };
        worker.onerror = (err) => {
          cleanup();
          resolve({
            status: 'restricted',
            message: err && err.message ? err.message : 'Worker blocked',
          });
        };
        worker.postMessage('probe');
      } catch (err) {
        cleanup();
        resolve({
          status:
            err && err.name === 'SecurityError' ? 'opaque_origin' : 'restricted',
          message: err && err.message ? err.message : String(err),
        });
      }
    }),
    400,
    { status: 'timeout' },
  );
  let workerStatus = 'pass';
  let workerActual = 'verified';
  let workerDetail = 'WorkerNavigator matches Window navigator';
  if (workerProbe.status === 'ok' && workerProbe.payload) {
    const wp = workerProbe.payload;
    const mismatches = [];
    if (wp.ua !== ua) mismatches.push('userAgent');
    if (wp.plat !== actualPlat) mismatches.push('platform');
    if (wp.cores !== actualCores) mismatches.push('hardwareConcurrency');
    if (wp.lang !== actualLang) mismatches.push('language');
    if (mismatches.length > 0) {
      workerStatus = 'fail';
      workerActual = `mismatch (${mismatches.join(', ')})`;
      workerDetail =
        'Main window navigator differs from WorkerNavigator (JS-only spoof detected)';
    } else {
      workerActual = `parity ok (${wp.plat}, ${wp.cores}c)`;
    }
  } else if (
    workerProbe.status === 'opaque_origin' ||
    workerProbe.status === 'restricted'
  ) {
    workerActual = isSecure ? 'restricted' : 'about:blank opaque origin';
    workerDetail = isSecure
      ? workerProbe.message || 'Worker restricted by CSP'
      : 'Opaque about:blank origin restricts Blob Worker; re-run on live HTTPS tab for Worker parity';
  } else {
    workerStatus = 'warn';
    workerActual = workerProbe.status;
    workerDetail = null;
  }
  addCheck(
    'worker_navigator',
    'browser',
    'Web Worker Navigator Parity',
    workerStatus,
    workerActual,
    'UA / Platform / CPU match',
    workerDetail,
  );

  const passed = checks.filter((c) => c.status === 'pass').length;
  const warnings = checks.filter((c) => c.status === 'warn').length;
  const failed = checks.filter((c) => c.status === 'fail').length;
  const score =
    checks.length > 0
      ? Math.max(
          0,
          Math.round(((passed + warnings * 0.5) / checks.length) * 100),
        )
      : 100;
  const grade =
    failed === 0 && warnings === 0
      ? 'A+'
      : failed === 0 && warnings <= 2
        ? 'A'
        : failed === 0
          ? 'B'
          : failed === 1
            ? 'C'
            : 'F';
  const auditDigest = fnv1a64Hex(
    [
      botdDetected ? botdKind : 'clean',
      canvasHash,
      audioHash,
      webglHash,
      clientRectsHash,
      fontHash,
      pluginsHash,
      actualPlat,
      actualTz,
      score,
    ].join('|'),
  );

  return {
    botdDetected,
    botdKind,
    botdSignals,
    checks,
    failed,
    passed,
    score,
    summary: {
      architecture: archStr,
      auditDigest,
      auditedAt: new Date().toISOString(),
      audioHash,
      canvasHash,
      clientRectsHash,
      engines: [
        'FingerprintJS BotD v2.0.0 (MIT)',
        'Rebrowser CDP & Native Prototype Probes',
        'CreepJS Worker, Font & WebGL Consistency',
      ],
      fontHash,
      grade,
      languages: navigator.languages ? [...navigator.languages] : [],
      mediaDevices: mediaKinds,
      outerSize: `${window.outerWidth}x${window.outerHeight}`,
      platform: actualPlat,
      pluginsHash,
      storageQuotaGb,
      timezone: actualTz,
      userAgent: ua,
      webglHash,
      webglRenderer,
      webglVendor,
      webrtcIps: leakedHostIps,
    },
    warnings,
  };
}
