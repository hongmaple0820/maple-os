class L10n {
  final bool zh;
  const L10n(this.zh);

  String get appTitle => zh ? '鹊枢 · Magpie Deck' : 'Magpie Deck';
  String get tabDeck => zh ? '多机甲板' : 'Cockpit';
  String get tabAsks => zh ? '待批与高危' : 'Approvals';
  String get tabTerm => zh ? '会话与终端' : 'Terminal';
  String get tabCompanion => zh ? '手机控机' : 'Companion';
  String get tabMesh => zh ? '配对与手环' : 'Mesh & Wear';
  String get allNodes => zh ? '全部节点' : 'All Nodes';
  String get pendingTitle => zh ? '跨端审批队列' : 'Cross-Host Approvals';
  String get highRiskBanner =>
      zh ? '高危命令：必须生物识别二次确认，手环仅允许拒绝' : 'High Risk: Biometric confirm required; wearable allow blocked';
  String get swipeApprove => zh ? '右滑放行 / 左滑拒绝' : 'Swipe right allow · left deny';
  String get allowOnce => zh ? '批准本次' : 'Allow Once';
  String get deny => zh ? '拒绝' : 'Deny';
  String get confirmBiometric => zh ? '验证指纹/面容以放行高危指令' : 'Verify biometrics to authorize high-risk action';
  String get androidKeepAlive => zh ? 'Android 前台长驻保活服务' : 'Android Foreground Keep-Alive';
  String get batteryOpt => zh ? '申请加入系统电池白名单' : 'Request Battery Optimization Exemption';
  String get iosPolicyTitle => zh ? 'iOS 锁屏保活与唤醒策略' : 'iOS Lock-Screen Wake Policy';
  String get iosZeroCloudDesc =>
      zh ? '严格零云端：锁屏期间通过 IM 或自建 Bark/ntfy 接收提醒后切回前台直连 WSS' : 'Strict Zero-Cloud: Use IM or self-hosted Bark/ntfy on lock screen, resume WSS in foreground';
  String get iosWakePushDesc =>
      zh ? '可选零正文加密唤醒推送：NotificationServiceExtension 醒来后直连 Tailscale PC 拉取详情（推送载荷不含代码或路径）' : 'Optional Zero-Body Wake Push: NSE wakes and pulls details directly over Tailscale WSS (APNs payload carries zero code/paths)';
  String get pairQrBtn => zh ? '扫码配对 PC 节点' : 'Scan PC #pair QR';
  String get pasteUriHint => zh ? '粘贴 magpie-deck://pair#pair=... 链接' : 'Paste magpie-deck://pair#pair=... URI';
  String get connectBtn => zh ? '连接节点' : 'Connect Peer';
  String get sendBtn => zh ? '发送' : 'Send';
  String get terminalHint => zh ? '向当前 Agent 会话或远程 PTY 发送指令…' : 'Send instruction to Agent session or remote PTY…';

  String get executionHostBadge => 'Execution Host';
  String get pairedHostsTitle => zh ? '已配对执行宿主节点' : 'Paired Execution Hosts';
  String get reconnectBtn => zh ? '重连' : 'Reconnect';
  String get unpairBtn => zh ? '取消配对' : 'Unpair';
  String get outboxBannerTitle => zh ? '离线待发队列' : 'Offline Outbox';
  String outboxPendingCount(int count) =>
      zh ? '$count 条离线操作待同步' : '$count pending offline action(s)';
  String get retryBtn => zh ? '重试' : 'Retry';
  String get discardBtn => zh ? '丢弃' : 'Discard';
  String get queuedOfflineMsg =>
      zh ? '节点离线，已加入离线待发队列' : 'Peer offline — queued in Offline Outbox';
  String get tier1SectionTitle =>
      zh ? 'Tier-1 通知快捷回复 (RemoteInput)' : 'Tier-1 Quick Reply (RemoteInput)';
  String get tier1ReadySummary => zh
      ? 'RemoteInput 已就绪 · 支持 小米 / 华为 / OPPO / vivo / 三星 / Garmin 手环通知栏处置'
      : 'RemoteInput Ready across Xiaomi / Huawei / OPPO / vivo / Samsung / Garmin';
  String get tier2SectionTitle =>
      zh ? 'Tier-2 旗舰手表原生通道 (SDK / 硬件桥接)' : 'Tier-2 Watch Native Bridge (SDK / Hardware)';
}
