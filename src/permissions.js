'use strict';

function permissionCacheKey(rawUrl, permission) {
  try {
    return `${new URL(rawUrl).origin}|${permission}`;
  } catch {
    return `${rawUrl || ''}|${permission}`;
  }
}

function createPermissionStore() {
  const decisions = new Map();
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
