// Routes lanyen.de by User-Agent.
// PowerShell (irm) receives a raw script. Browsers requesting / receive the
// toolkit page from this Worker, including the download tab. Every other
// path still passes through to the GitHub Pages origin (the private
// lanyen.de repository). fetch(request) is that pass-through; do not
// replace the DNS records.

import { loadCatalog } from "./load-catalog.js";
import { renderPage } from "./page.js";

const DEFAULT_SCRIPT_BASE = "https://lanyen007.github.io/DW_tools/lanyen";
const DEFAULT_FLGPQT_BASE = "https://lanyen007.github.io/FLGPQT";

// Files that lived only on lanyen.de and now live in DW_tools.
const MOVED = {
  "/menu.ps1": "menu.ps1",
  "/ricoh": "ricoh",
  "/ricoh-fax": "ricoh-fax",
  "/scan": "scan",
  "/auto": "auto",
  "/scan2folder": "scan2folder",
  // WinForms post-reinstall picker. /pc stays on FLGPQT (text menu).
  "/pcui": "pcui",
  "/drivers/ricoh-user-code-prompt.ps1": "drivers/ricoh-user-code-prompt.ps1",
};

// Same bytes already in FLGPQT. Do not copy them into DW_tools.
// /pc is the existing text-menu bootstrap (drivers/pc.ps1 -> pc-main.ps1).
const FLGPQT_ALIAS = {
  "/pc": "drivers/pc.ps1",
  "/fuji": "drivers/cloud-fuji.ps1",
  "/sharp": "drivers/cloud-sharp.ps1",
  "/canon": "drivers/cloud-canon.ps1",
  "/konica": "drivers/cloud-konica.ps1",
  "/fuji-old": "drivers/fuji-old.ps1",
  "/ftp": "drivers/ftp.ps1",
  "/smb": "drivers/smb.ps1",
  "/tools": "drivers/tools.ps1",
};

export function isPowerShellUserAgent(userAgent) {
  return /powershell/i.test(userAgent || "");
}

export function normalizePath(pathname) {
  let path = pathname || "/";
  try {
    path = decodeURIComponent(path);
  } catch {
    // Keep the raw path when percent-encoding is malformed.
  }
  if (path.length > 1 && path.endsWith("/")) path = path.slice(0, -1);
  return path;
}

export function decide(pathname, userAgent) {
  const path = normalizePath(pathname);
  if (path === "/" || path === "/index.html") {
    if (isPowerShellUserAgent(userAgent)) return { action: "script", base: "dw", file: "menu.ps1" };
    return { action: "page" };
  }
  if (path === "/downloads.json") return { action: "catalog" };
  if (Object.prototype.hasOwnProperty.call(MOVED, path)) {
    return { action: "script", base: "dw", file: MOVED[path] };
  }
  if (Object.prototype.hasOwnProperty.call(FLGPQT_ALIAS, path)) {
    return { action: "script", base: "flgpqt", file: FLGPQT_ALIAS[path] };
  }
  return { action: "origin" };
}

function baseUrl(env, which) {
  if (which === "dw") return (env && env.SCRIPT_BASE) || DEFAULT_SCRIPT_BASE;
  return (env && env.FLGPQT_BASE) || DEFAULT_FLGPQT_BASE;
}

export function upstreamUrl(decision, requestUrl, env) {
  const incoming = new URL(requestUrl);
  const base = baseUrl(env, decision.base).replace(/\/$/, "");
  const target = new URL(`${base}/${decision.file}`);
  target.search = incoming.search;
  return target.toString();
}

function textHeaders() {
  return {
    "content-type": "text/plain; charset=utf-8",
    "cache-control": "no-store",
  };
}

async function proxyScript(target) {
  let upstream;
  try {
    upstream = await fetch(target, { redirect: "follow", cache: "no-store" });
  } catch (error) {
    console.log(JSON.stringify({
      event: "upstream-error",
      target,
      message: error instanceof Error ? error.message : String(error),
    }));
    return new Response("Script upstream failed\n", { status: 502, headers: textHeaders() });
  }
  console.log(JSON.stringify({ event: "script", target, status: upstream.status }));
  return new Response(upstream.body, { status: upstream.status, headers: textHeaders() });
}

function htmlHeaders() {
  return {
    "content-type": "text/html; charset=utf-8",
    "cache-control": "public, max-age=300",
  };
}

function jsonHeaders(cacheControl) {
  return {
    "content-type": "application/json; charset=utf-8",
    "cache-control": cacheControl,
  };
}

function defaultCache() {
  try {
    return globalThis.caches && globalThis.caches.default;
  } catch {
    return null;
  }
}

async function serveCatalog(request) {
  const cache = defaultCache();
  const key = new Request(new URL("/downloads.json", request.url), { method: "GET" });
  const bypass = /no-cache|no-store/i.test(request.headers.get("cache-control") || "");
  if (cache && !bypass) {
    const hit = await cache.match(key);
    if (hit) return hit;
  }
  let catalog;
  try {
    catalog = await loadCatalog(fetch);
  } catch (error) {
    console.log(JSON.stringify({
      event: "catalog-error",
      message: error instanceof Error ? error.message : String(error),
    }));
    return new Response(JSON.stringify({ error: "catalog-failed", sections: [] }), {
      status: 502,
      headers: jsonHeaders("no-store"),
    });
  }
  const missingSize = catalog.sections.some((section) => section.items.some((item) => item.size == null));
  console.log(JSON.stringify({
    event: "catalog",
    count: catalog.count,
    warnings: catalog.warnings.length,
    missingSize,
  }));
  // A complete list can sit in the edge cache. A list with unknown sizes
  // expires in a minute so a GitHub blip does not stick on the page.
  const response = new Response(JSON.stringify(catalog), {
    headers: jsonHeaders(missingSize ? "public, max-age=60" : "public, max-age=3600"),
  });
  if (cache && !bypass && catalog.count > 0) {
    await cache.put(key, response.clone());
  }
  return response;
}

export default {
  async fetch(request, env) {
    const decision = decide(new URL(request.url).pathname, request.headers.get("user-agent"));
    if (decision.action === "script") {
      return proxyScript(upstreamUrl(decision, request.url, env));
    }
    if (decision.action === "page") {
      return new Response(renderPage(), { status: 200, headers: htmlHeaders() });
    }
    if (decision.action === "catalog") {
      return serveCatalog(request);
    }
    try {
      return await fetch(request);
    } catch (error) {
      console.log(JSON.stringify({
        event: "origin-error",
        message: error instanceof Error ? error.message : String(error),
      }));
      return new Response("Origin fetch failed\n", { status: 502, headers: textHeaders() });
    }
  },
};
