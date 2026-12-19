'use strict';

const fs = require('node:fs');

function isOptInEnv(val) {
  if (typeof val !== 'string') return false;
  const lower = val.trim().toLowerCase();
  return lower === '1' || lower === 'true' || lower === 'yes' || lower === 'on';
}

function hasDrmRenderNode(driDir = '/dev/dri') {
  try {
    return fs.readdirSync(driDir).some((name) => name.startsWith('renderD'));
  } catch {
    return false;
  }
}

function shouldDisableHardwareAcceleration({
  args = [],
  disableEnv = undefined,
  keepEnv = undefined,
  waylandDisplay = undefined,
  nvidiaPresent = false,
  hasGpuRenderNode = true,
  xrdpSession = undefined,
}) {
  if (args.includes('--gpu-compat') || args.includes('--disable-gpu')) {
    return true;
  }
  if (isOptInEnv(disableEnv)) {
    return true;
  }
  if (isOptInEnv(keepEnv)) {
    return false;
  }
  if (!hasGpuRenderNode) {
    return true;
  }
  if (typeof xrdpSession === 'string' && xrdpSession.trim().length > 0) {
    return true;
  }
  const onWayland = typeof waylandDisplay === 'string' && waylandDisplay.trim().length > 0;
  return onWayland && Boolean(nvidiaPresent);
}

function applyLinuxGpuCompat(app) {
  const disable = shouldDisableHardwareAcceleration({
    args: process.argv,
    disableEnv: process.env.NOTION_LINUX_GPU_COMPAT || process.env.NOTION_LINUX_DISABLE_GPU,
    keepEnv: process.env.NOTION_LINUX_KEEP_GPU,
    waylandDisplay: process.env.WAYLAND_DISPLAY,
    nvidiaPresent: fs.existsSync('/proc/driver/nvidia/version'),
    hasGpuRenderNode: hasDrmRenderNode('/dev/dri'),
    xrdpSession: process.env.XRDP_SESSION,
  });

  if (disable) {
    app.disableHardwareAcceleration();
    app.commandLine.appendSwitch('disable-gpu-compositing');
  }
  return disable;
}

module.exports = {
  isOptInEnv,
  hasDrmRenderNode,
  shouldDisableHardwareAcceleration,
  applyLinuxGpuCompat,
};
