(() => {
  if (globalThis.__operonSyncHookInstalled) return;
  globalThis.__operonSyncHookInstalled = true;
  const emit = (payload) => {
    try {
      if (typeof globalThis.__operonSyncEmit === 'function') {
        globalThis.__operonSyncEmit(JSON.stringify(payload));
      }
    } catch (_) {}
  };
  const ratio = (x, y) => {
    const w = Math.max(1, window.innerWidth || 1);
    const h = Math.max(1, window.innerHeight || 1);
    return {
      rx: Math.min(1, Math.max(0, x / w)),
      ry: Math.min(1, Math.max(0, y / h)),
    };
  };
  const mouseBtn = (b) => (b === 2 ? 'right' : b === 1 ? 'middle' : 'left');
  document.addEventListener('mousedown', (e) => {
    const p = ratio(e.clientX, e.clientY);
    emit({ kind: 'mouse', phase: 'down', rx: p.rx, ry: p.ry, button: mouseBtn(e.button) });
  }, { capture: true, passive: true });
  document.addEventListener('mouseup', (e) => {
    const p = ratio(e.clientX, e.clientY);
    emit({ kind: 'mouse', phase: 'up', rx: p.rx, ry: p.ry, button: mouseBtn(e.button) });
  }, { capture: true, passive: true });
  document.addEventListener('wheel', (e) => {
    const p = ratio(e.clientX, e.clientY);
    emit({ kind: 'wheel', rx: p.rx, ry: p.ry, deltaX: e.deltaX || 0, deltaY: e.deltaY || 0 });
  }, { capture: true, passive: true });
  document.addEventListener('keydown', (e) => {
    if (e.repeat) return;
    const isMod = e.ctrlKey || e.metaKey || e.altKey;
    const text = (!isMod && e.key && e.key.length === 1) ? e.key : null;
    emit({
      kind: 'key',
      key: e.key || '',
      code: e.code || '',
      text,
      ctrlKey: Boolean(e.ctrlKey),
      altKey: Boolean(e.altKey),
      shiftKey: Boolean(e.shiftKey),
      metaKey: Boolean(e.metaKey),
    });
  }, { capture: true, passive: true });
})();
