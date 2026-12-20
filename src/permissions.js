'use strict';

const fs = require('node:fs');
const path = require('node:path');

function permissionCacheKey(rawUrl, permission) {
  try {
    return `${new URL(rawUrl).origin}|${permission}`;
  } catch {
    return `${rawUrl || ''}|${permission}`;
  }
}

function loadDecisionsFromFile(filePath) {
  const decisions = new Map();
  if (!filePath) return decisions;
  try {
    const raw = fs.readFileSync(filePath, 'utf8');
    const parsed = JSON.parse(raw);
    if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) {
      for (const [key, value] of Object.entries(parsed)) {
        if (typeof value === 'boolean') {
          decisions.set(key, value);
        }
      }
    }
  } catch {
    // missing or malformed file -> start empty
  }
  return decisions;
}

function saveDecisionsToFile(filePath, decisions) {
  if (!filePath) return;
  const tmpPath = `${filePath}.tmp`;
  try {
    fs.mkdirSync(path.dirname(filePath), { recursive: true });
    const persisted = {};
    for (const [key, value] of decisions.entries()) {
      if (value === true) {
        persisted[key] = true;
      }
    }
    fs.writeFileSync(tmpPath, `${JSON.stringify(persisted, null, 2)}\n`, 'utf8');
    fs.renameSync(tmpPath, filePath);
  } catch {
    try {
      fs.unlinkSync(tmpPath);
    } catch {
      // ignore cleanup error
    }
  }
}

function createPermissionStore(filePath = null) {
  const decisions = loadDecisionsFromFile(filePath);
  const pending = new Map();

  function isApproved(originUrl, permission) {
    return decisions.get(permissionCacheKey(originUrl, permission)) === true;
  }

  function requestDecision(originUrl, permission, promptFn) {
    const key = permissionCacheKey(originUrl, permission);
    if (decisions.has(key)) {
      return Promise.resolve(decisions.get(key));
    }
    if (pending.has(key)) {
      return pending.get(key);
    }

    const promise = new Promise((resolve) => {
      resolve(promptFn());
    })
      .then((allowed) => {
        const result = Boolean(allowed);
        decisions.set(key, result);
        if (result) {
          saveDecisionsToFile(filePath, decisions);
        }
        return result;
      })
      .catch(() => false)
      .finally(() => {
        pending.delete(key);
      });

    pending.set(key, promise);
    return promise;
  }

  return {
    isApproved,
    requestDecision,
  };
}

module.exports = {
  permissionCacheKey,
  createPermissionStore,
};
