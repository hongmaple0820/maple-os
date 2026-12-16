# Magpie Deck (`鹊枢`) IM Public HTTPS Webhook Exposure Guide

WeCom (企业微信自建应用) and WeChat KF (微信客服) require a public HTTPS callback URL to push encrypted webhook events to `magpie-deckd`.

Pick **any one** of the three zero-trust options below (AES-256-CBC decryption & SHA-1 `msg_signature` verification always stay strictly inside your local `crates/magpie-im` Rust kernel):

## Option 1: Tailscale Funnel (Zero Extra Server)

```bash
tailscale funnel --bg http://127.0.0.1:3478
```

Use `https://<your-node>.<tailnet>.ts.net/api/im/webhook/wecom` (or `/api/im/webhook/wechat-kf`) in your WeCom / WeChat KF callback configuration.

## Option 2: Cloudflare Tunnel (`cloudflared`)

```bash
cloudflared tunnel --url http://127.0.0.1:3478
```

## Option 3: Cloudflare Worker Relay (`wecom-relay-worker.js`)

1. Deploy `wecom-relay-worker.js` via `wrangler deploy`.
2. Set secret `MAGPIE_UPSTREAM_URL` to your private tunnel URL pointing to `127.0.0.1:3478`.
3. Note that bearer-authenticated local routes (`/api/*` except WeCom/WeChat KF webhooks & token-guarded `/api/im/onebot/ws`) remain blocked unless carrying your local `daemon.token`.
