# `@magpie-deck/plugin-sdk` (`v2.0.0`)

Community SDK for building out-of-process `stdio-jsonrpc` plugins (`magpie-deck.plugin.v2`) and sandboxed UI slots for **Magpie Deck (`鹊枢`)**.

```js
import { definePlugin, startStdioRpcServer } from "@magpie-deck/plugin-sdk";

const plugin = definePlugin({
  manifest: {
    schema: "magpie-deck.plugin.v2",
    id: "community.my-extension",
    name: { en: "My Extension", zh: "我的扩展" },
    version: "1.0.0",
    tier: "external-rpc",
    runtime: { command: "node", args: ["index.mjs"], transport: "stdio-jsonrpc" },
    permissions: ["sessions:read", "ui:panel-slot"],
  },
  methods: {
    echo: (params) => ({ echoed: params }),
  },
});

startStdioRpcServer(plugin);
```

See root [`LICENSE`](../../LICENSE) and [`docs/PLUGIN-SDK.md`](../../docs/PLUGIN-SDK.md).
