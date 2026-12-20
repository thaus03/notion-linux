'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const routing = require('../src/routing');
const prefs = require('../src/prefs');
const gpu = require('../src/gpu');
const { TabModel } = require('../src/tab-model');
const { createPermissionStore } = require('../src/permissions');

test('routing: allows Notion and OAuth URLs in-app', () => {
  const allowed = [
    'https://www.notion.so/login',
    'https://app.notion.com/workspace',
    'https://myteam.notion.site/Public-Page',
    'https://accounts.google.com/o/oauth2/v2/auth',
    'https://appleid.apple.com/auth/authorize',
    'https://login.microsoftonline.com/common/oauth2',
    'about:blank',
  ];
  for (const raw of allowed) {
    assert.equal(routing.isInAppUrl(raw), true, `expected in-app: ${raw}`);
  }
});

test('routing: routes external URLs out of app', () => {
  const external = [
    'https://github.com/thaus03/notion-linux',
    'https://example.com/docs',
    'https://not-notion.so.evil.com/phish',
    'mailto:user@example.com',
  ];
  for (const raw of external) {
    assert.equal(routing.isInAppUrl(raw), false, `expected external: ${raw}`);
    assert.equal(routing.isPopupInApp(raw), false, `expected external popup: ${raw}`);
  }
});

test('routing: converts notion:// deep links with host and slug', () => {
  assert.equal(
    routing.notionDeepLinkToHttps('notion://www.notion.so/workspace/Page-123?pvs=4#block'),
    'https://www.notion.so/workspace/Page-123?pvs=4#block'
  );
  assert.equal(
    routing.notionDeepLinkToHttps('notion://My-Page-abcdef123456'),
    'https://www.notion.so/My-Page-abcdef123456'
  );
  assert.equal(routing.notionDeepLinkToHttps('https://www.notion.so'), null);
  assert.equal(routing.notionDeepLinkToHttps('javascript:alert(1)'), null);
  assert.equal(
    routing.extractDeepLinkFromArgv(['notion-linux', '--flag', 'notion://www.notion.so/abc']),
    'https://www.notion.so/abc'
  );
});

test('routing: enforces external schemes, Notion vs OAuth popups, and permissions', () => {
  assert.equal(routing.isAllowedExternalUrl('https://example.com'), true);
  assert.equal(routing.isAllowedExternalUrl('http://example.com'), true);
  assert.equal(routing.isAllowedExternalUrl('mailto:teste@example.com'), true);
  assert.equal(routing.isAllowedExternalUrl('zzteste://abrir'), false);
  assert.equal(routing.isAllowedExternalUrl('file:///etc/passwd'), false);
  assert.equal(routing.isAllowedExternalUrl('javascript:alert(1)'), false);

  assert.equal(routing.isNotionUrl('https://www.notion.so/page'), true);
  assert.equal(routing.isAuthPopupUrl('https://www.notion.so/page'), false);
  assert.equal(routing.isAuthPopupUrl('https://accounts.google.com/o/oauth2/v2/auth'), true);
  assert.equal(routing.isAuthPopupUrl('about:blank'), true);

  assert.equal(
    routing.isPermissionAutoAllowed('https://www.notion.so', 'clipboard-sanitized-write'),
    true
  );
  assert.equal(routing.isPermissionAutoAllowed('https://www.notion.so', 'geolocation'), false);
  assert.equal(routing.isPermissionAutoAllowed('https://www.notion.so', 'media'), false);
  assert.equal(routing.isPermissionAutoAllowed('https://www.notion.so', 'notifications'), false);
  assert.equal(routing.isPermissionAutoAllowed('https://evil.com', 'clipboard-read'), false);

  assert.equal(routing.isPermissionPromptable('https://www.notion.so', 'media'), true);
  assert.equal(routing.isPermissionPromptable('https://www.notion.so', 'notifications'), true);
  assert.equal(routing.isPermissionPromptable('https://www.notion.so', 'geolocation'), false);
  assert.equal(routing.isPermissionPromptable('https://evil.com', 'media'), false);
});

test('prefs: sanitizes, persists, reloads, and converts accelerators', () => {
  const sanitized = prefs.sanitizePreferences({
    minimize_to_tray: false,
    default_zoom: 9.9,
    global_shortcut: '  Ctrl+Alt+Space  ',
    inactive_tab_unload_secs: 3,
  });
  assert.equal(sanitized.default_zoom, prefs.MAX_ZOOM);
  assert.equal(sanitized.global_shortcut, 'Ctrl+Alt+Space');
  assert.equal(sanitized.inactive_tab_unload_secs, prefs.MIN_INACTIVE_TAB_UNLOAD_SECS);

  const disabled = prefs.sanitizePreferences({ inactive_tab_unload_secs: 0 });
  assert.equal(disabled.inactive_tab_unload_secs, 0);

  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'notion-linux-prefs-'));
  const filePath = path.join(tmpDir, 'preferences.json');
  try {
    assert.deepEqual(prefs.loadPreferences(filePath), prefs.defaultPreferences());
    const saved = prefs.savePreferences(filePath, {
      minimize_to_tray: false,
      default_zoom: 1.2,
      global_shortcut: 'Super+Shift+N',
      inactive_tab_unload_secs: 60,
    });
    assert.deepEqual(prefs.loadPreferences(filePath), saved);

    fs.writeFileSync(filePath, '{corrupt json');
    assert.deepEqual(prefs.loadPreferences(filePath), prefs.defaultPreferences());
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }

  assert.equal(prefs.toElectronAccelerator('Ctrl+Alt+N'), 'Control+Alt+N');
  assert.equal(prefs.toElectronAccelerator('Super+Shift+n'), 'Super+Shift+N');
  assert.equal(prefs.toElectronAccelerator(''), '');

  assert.equal(prefs.validateGlobalShortcut('').valid, true);
  assert.equal(prefs.validateGlobalShortcut('Ctrl+Alt+N').valid, true);
  assert.equal(prefs.validateGlobalShortcut('Super+Shift+N').valid, true);
  assert.equal(prefs.validateGlobalShortcut('n').valid, false);
  assert.equal(prefs.validateGlobalShortcut('Shift+N').valid, false);
  assert.equal(prefs.validateGlobalShortcut('Ctrl').valid, false);

  assert.equal(
    prefs.resolvePreferencesPath({ XDG_CONFIG_HOME: '/custom/cfg' }, '/home/tester'),
    '/custom/cfg/dev.thaus03.notion-linux/preferences.json'
  );
  assert.equal(
    prefs.resolvePreferencesPath({}, '/home/tester'),
    '/home/tester/.config/dev.thaus03.notion-linux/preferences.json'
  );
});

test('gpu: detects no-GPU, xrdp, Wayland+NVIDIA, and CLI overrides', () => {
  assert.equal(
    gpu.shouldDisableHardwareAcceleration({
      args: ['notion-linux', '--gpu-compat'],
      hasGpuRenderNode: true,
    }),
    true
  );
  assert.equal(
    gpu.shouldDisableHardwareAcceleration({
      args: [],
      hasGpuRenderNode: false,
    }),
    true
  );
  assert.equal(
    gpu.shouldDisableHardwareAcceleration({
      args: [],
      hasGpuRenderNode: true,
      xrdpSession: '1',
    }),
    true
  );
  assert.equal(
    gpu.shouldDisableHardwareAcceleration({
      args: [],
      hasGpuRenderNode: true,
      waylandDisplay: 'wayland-0',
      nvidiaPresent: true,
    }),
    true
  );
  assert.equal(
    gpu.shouldDisableHardwareAcceleration({
      args: [],
      keepEnv: '1',
      hasGpuRenderNode: false,
      xrdpSession: '1',
    }),
    false
  );
  assert.equal(
    gpu.shouldDisableHardwareAcceleration({
      args: [],
      hasGpuRenderNode: true,
      nvidiaPresent: true,
    }),
    false
  );
});

test('tab-model: manages lifecycle, wrapping switch, and inactive unloading', () => {
  const model = new TabModel();
  const t1 = model.createTab('https://www.notion.so/a', 1.0, 1000);
  const t2 = model.createTab('https://www.notion.so/b', 1.1, 2000);
  const t3 = model.createTab('https://www.notion.so/c', 1.0, 3000);

  // Opening t2 at t=2000 stamped t1.lastActiveAt=2000, so at t=31500 t1 is only 29.5s inactive
  assert.deepEqual(model.findTabsToUnload(30, 31500), []);
  assert.equal(model.activeId, t3.id);
  assert.equal(model.switchRelative(1, 4000).id, t1.id);
  assert.equal(model.switchRelative(-1, 5000).id, t3.id);

  const stale = model.findTabsToUnload(30, 36000);
  assert.deepEqual(
    stale.map((t) => t.id),
    [t1.id, t2.id]
  );

  const savedHistory = {
    index: 1,
    entries: [
      { url: 'https://www.notion.so/home', title: 'Home' },
      { url: 'https://www.notion.so/a-saved', title: 'Page A' },
    ],
  };
  model.markUnloaded(t1.id, 'https://www.notion.so/a-saved', savedHistory);
  assert.equal(model.getTab(t1.id).loaded, false);
  assert.equal(model.getTab(t1.id).url, 'https://www.notion.so/a-saved');
  assert.deepEqual(model.getTab(t1.id).history, savedHistory);

  model.activateTab(t1.id, 40000);
  model.markLoaded(t1.id, 40000);
  assert.equal(model.getTab(t1.id).loaded, true);

  const res = model.removeTab(t1.id, 41000);
  assert.equal(res.removed.id, t1.id);
  assert.equal(res.nextActive.id, t2.id);
});

test('permissions: deduplicates concurrent prompts and caches decisions by origin', async () => {
  const store = createPermissionStore();
  let promptCalls = 0;
  let resolvePrompt;
  const promptFn = () => {
    promptCalls += 1;
    return new Promise((resolve) => {
      resolvePrompt = resolve;
    });
  };

  assert.equal(store.isApproved('https://www.notion.so', 'notifications'), false);

  const p1 = store.requestDecision('https://www.notion.so/page-1', 'notifications', promptFn);
  const p2 = store.requestDecision('https://www.notion.so/page-2?x=1', 'notifications', promptFn);
  assert.equal(promptCalls, 1);

  resolvePrompt(true);
  const [r1, r2] = await Promise.all([p1, p2]);
  assert.equal(r1, true);
  assert.equal(r2, true);
  assert.equal(store.isApproved('https://www.notion.so', 'notifications'), true);

  const r3 = await store.requestDecision('https://www.notion.so/page-3', 'notifications', promptFn);
  assert.equal(r3, true);
  assert.equal(promptCalls, 1);

  const rDenied = await store.requestDecision('https://app.notion.com/a', 'media', () => false);
  assert.equal(rDenied, false);
  assert.equal(store.isApproved('https://app.notion.com', 'media'), false);
});

test('permissions: persists approved decisions across restarts without permanently locking denials', async () => {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'notion-linux-perms-'));
  const permsFile = path.join(tmpDir, 'permissions.json');
  try {
    const store1 = createPermissionStore(permsFile);
    await store1.requestDecision('https://www.notion.so/page', 'notifications', () => true);
    await store1.requestDecision('https://app.notion.com/page', 'media', () => false);

    const store2 = createPermissionStore(permsFile);
    assert.equal(store2.isApproved('https://www.notion.so', 'notifications'), true);
    assert.equal(store2.isApproved('https://app.notion.com', 'media'), false);

    let rePromptedAllowed = false;
    const cachedAllowed = await store2.requestDecision('https://www.notion.so/other', 'notifications', () => {
      rePromptedAllowed = true;
      return false;
    });
    assert.equal(cachedAllowed, true);
    assert.equal(rePromptedAllowed, false);

    let rePromptedDenied = false;
    const reconsidered = await store2.requestDecision('https://app.notion.com/other', 'media', () => {
      rePromptedDenied = true;
      return true;
    });
    assert.equal(reconsidered, true);
    assert.equal(rePromptedDenied, true);
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
});
