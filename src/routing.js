'use strict';

const DEFAULT_NOTION_URL = 'https://www.notion.so/login';
const NOTION_HOME_URL = 'https://www.notion.so/';
const NOTION_BASE_URL = 'https://www.notion.so';

const NOTION_DOMAINS = ['notion.so', 'notion.site', 'notion.com'];

const IN_APP_SUPPORT_DOMAINS = [
  'notionusercontent.com',
  'accounts.google.com',
  'appleid.apple.com',
  'login.microsoftonline.com',
  'login.live.com',
  'okta.com',
  'auth0.com',
  'challenges.cloudflare.com',
  'hcaptcha.com',
  'recaptcha.net',
  'gstatic.com',
  'googleapis.com',
];

function hostMatches(host, domains) {
  if (typeof host !== 'string' || !host) return false;
  const lower = host.toLowerCase();
  return domains.some((d) => lower === d || lower.endsWith(`.${d}`));
}

function isNotionHost(host) {
  return hostMatches(host, NOTION_DOMAINS);
}

function parseUrlSafe(raw) {
  if (typeof raw !== 'string' || !raw.trim()) return null;
  try {
    return new URL(raw);
  } catch {
    return null;
  }
}

function isInAppUrl(raw) {
  const url = parseUrlSafe(raw);
  if (!url) return false;
  if (url.protocol === 'about:' || url.protocol === 'blob:' || url.protocol === 'data:') {
    return true;
  }
  if (url.protocol === 'http:' || url.protocol === 'https:') {
    return isNotionHost(url.hostname) || hostMatches(url.hostname, IN_APP_SUPPORT_DOMAINS);
  }
  return false;
}

function isPopupInApp(raw) {
  const url = parseUrlSafe(raw);
  if (!url) return false;
  if (url.protocol === 'about:') return true;
  if (url.protocol === 'https:') {
    return isNotionHost(url.hostname) || hostMatches(url.hostname, IN_APP_SUPPORT_DOMAINS);
  }
  return false;
}

function notionDeepLinkToHttps(raw) {
  const trimmed = typeof raw === 'string' ? raw.trim() : '';
  const parsed = parseUrlSafe(trimmed);
  if (!parsed || parsed.protocol !== 'notion:') return null;

  const host = parsed.hostname || '';
  let target;
  if (isNotionHost(host)) {
    target = new URL(`https://${host}`);
    target.pathname = parsed.pathname || '/';
  } else if (!host) {
    target = new URL(NOTION_BASE_URL);
    target.pathname = parsed.pathname || '/';
  } else {
    // Links like notion://My-Page-abcdef123456 treat the first segment as host.
    // Preserve original casing from the raw string since URL lowercases hostname.
    const afterScheme = trimmed.slice('notion://'.length);
    const rawHost = afterScheme.split(/[/?#]/, 1)[0] || host;
    const pathSuffix = (parsed.pathname || '').replace(/^\/+/, '');
    target = new URL(NOTION_BASE_URL);
    target.pathname = pathSuffix ? `/${rawHost}/${pathSuffix}` : `/${rawHost}`;
  }

  target.search = parsed.search;
  target.hash = parsed.hash;

  if (target.protocol !== 'https:' || !isNotionHost(target.hostname)) {
    return null;
  }
  return target.toString();
}

function extractDeepLinkFromArgv(argv) {
  if (!Array.isArray(argv)) return null;
  for (const arg of argv) {
    if (typeof arg === 'string' && arg.startsWith('notion://')) {
      const converted = notionDeepLinkToHttps(arg);
      if (converted) return converted;
    }
  }
  return null;
}

module.exports = {
  DEFAULT_NOTION_URL,
  NOTION_HOME_URL,
  NOTION_DOMAINS,
  IN_APP_SUPPORT_DOMAINS,
  isNotionHost,
  isInAppUrl,
  isPopupInApp,
  notionDeepLinkToHttps,
  extractDeepLinkFromArgv,
};
