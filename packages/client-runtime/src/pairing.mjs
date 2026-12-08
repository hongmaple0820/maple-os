/**
 * @fileoverview Fragment-only pairing URL parser with anti-downgrade & anti-loopback guards.
 */

const LOOPBACK_HOSTS = new Set(["localhost", "127.0.0.1", "::1", "[::1]", "0.0.0.0"]);

function isLoopback(hostname) {
  const h = String(hostname ?? "").toLowerCase();
  return LOOPBACK_HOSTS.has(h) || h.startsWith("127.");
}

/**
 * Parse a pairing URL (`https://host/#pair=...`), refusing query-string secret leaks
 * and plaintext HTTP / loopback downgrades unless `allowLoopback` is explicitly set for tests.
 *
 * @param {string} rawUrl
 * @param {{ allowLoopback?: boolean, allowInsecureHttpInTest?: boolean }} [options]
 */
export function parsePairingUrl(
  rawUrl,
  { allowLoopback = false, allowInsecureHttpInTest = false } = {},
) {
  let parsed;
  try {
    parsed = new URL(rawUrl);
  } catch {
    return { ok: false, code: "INVALID_URL", error: "Malformed pairing URL" };
  }

  if (parsed.searchParams.has("pair") || parsed.searchParams.has("token")) {
    return {
      ok: false,
      code: "SECRET_IN_QUERY_FORBIDDEN",
      error: "Pairing secrets must only appear in URL fragment (#pair=...), never in query string",
    };
  }

  if (parsed.protocol !== "https:" && !(allowInsecureHttpInTest && parsed.protocol === "http:")) {
    return {
      ok: false,
      code: "ANTI_DOWNGRADE",
      error: `Insecure protocol "${parsed.protocol}" rejected`,
    };
  }

  if (!allowLoopback && isLoopback(parsed.hostname)) {
    return {
      ok: false,
      code: "ANTI_LOOPBACK",
      error: `Loopback host "${parsed.hostname}" rejected for remote pairing`,
    };
  }

  const hash = parsed.hash.startsWith("#") ? parsed.hash.slice(1) : parsed.hash;
  const hashParams = new URLSearchParams(hash);
  const rawPair = hashParams.get("pair");
  if (!rawPair) {
    return { ok: false, code: "MISSING_PAIR_FRAGMENT", error: "Missing #pair= fragment payload" };
  }

  let payload;
  try {
    payload = JSON.parse(decodeURIComponent(rawPair));
  } catch {
    try {
      payload = JSON.parse(rawPair);
    } catch {
      return { ok: false, code: "INVALID_PAIR_PAYLOAD", error: "Malformed #pair JSON" };
    }
  }

  if (!payload?.env || !payload?.token || !payload?.pk) {
    return { ok: false, code: "INVALID_PAIR_PAYLOAD", error: "Pairing payload missing env/token/pk" };
  }

  const cleanUrl = `${parsed.origin}${parsed.pathname}`;
  return {
    ok: true,
    baseUrl: parsed.origin,
    cleanUrl,
    environmentId: String(payload.env),
    code: String(payload.token),
    publicKeyHex: String(payload.pk),
  };
}
