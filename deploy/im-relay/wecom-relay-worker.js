/**
 * Magpie Deck (鹊枢) Cloudflare Worker HTTPS Relay for WeCom / WeChat KF Webhooks.
 * Keeps msg_signature verification and AES-256-CBC ciphertext inside your local Rust daemon:
 * the Worker forwards raw query params & ciphertext body over your private tunnel / Tailscale Funnel.
 */
export default {
  async fetch(request, env) {
    const upstreamBase = (env.MAGPIE_UPSTREAM_URL || "").replace(/\/+$/, "");
    if (!upstreamBase) {
      return new Response("MAGPIE_UPSTREAM_URL is not configured", { status: 503 });
    }
    const url = new URL(request.url);
    const allowedPaths = new Set([
      "/webhook/wecom",
      "/api/im/webhook/wecom",
      "/webhook/wechat-kf",
      "/api/im/webhook/wechat-kf",
    ]);
    if (!allowedPaths.has(url.pathname)) {
      return new Response("Not Found", { status: 404 });
    }
    const targetUrl = `${upstreamBase}${url.pathname}${url.search}`;
    const forwarded = new Request(targetUrl, {
      method: request.method,
      headers: {
        "Content-Type": request.headers.get("Content-Type") || "application/xml",
        "X-Forwarded-By": "magpie-deck-cf-relay",
      },
      body: request.method === "GET" || request.method === "HEAD" ? undefined : request.body,
    });
    return fetch(forwarded);
  },
};
