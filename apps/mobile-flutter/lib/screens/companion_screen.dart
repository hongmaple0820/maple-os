import 'package:flutter/material.dart';
import '../l10n/strings.dart';
import '../models/contracts.dart';
import '../services/companion_bridge.dart';
import '../services/mesh_client.dart';

class CompanionScreen extends StatefulWidget {
  final MeshClient mesh;
  final CompanionBridge companion;
  final L10n l10n;
  final void Function({
    required bool running,
    required String mode,
    required String skin,
    required bool autoEdgeHide,
  })? onOverlayPrefsChanged;

  const CompanionScreen({
    super.key,
    required this.mesh,
    required this.companion,
    required this.l10n,
    this.onOverlayPrefsChanged,
  });

  @override
  State<CompanionScreen> createState() => _CompanionScreenState();
}

class _CompanionScreenState extends State<CompanionScreen> {
  CompanionStatusModel _status = const CompanionStatusModel();
  List<CompanionNotificationItem> _notifications = const [];
  List<CompanionAppItem> _apps = const [];
  List<CompanionAuditItem> _auditLog = const [];
  Map<String, dynamic>? _lastUiTree;
  String? _bannerMsg;
  bool _loading = false;
  String _overlayMode = 'pet';
  String _overlaySkin = 'cyber';
  bool _autoEdgeHide = true;
  final TextEditingController _appQueryCtrl = TextEditingController();
  final TextEditingController _deepLinkCtrl = TextEditingController();

  @override
  void initState() {
    super.initState();
    widget.mesh.addListener(_onMeshChanged);
    _refreshAll();
  }

  void _onMeshChanged() {
    if (mounted) setState(() {});
  }

  @override
  void dispose() {
    widget.mesh.removeListener(_onMeshChanged);
    _appQueryCtrl.dispose();
    _deepLinkCtrl.dispose();
    super.dispose();
  }

  Future<void> _refreshAll() async {
    setState(() => _loading = true);
    try {
      final status = await widget.companion.getStatus();
      final notes = await widget.companion.getNotifications(limit: 15);
      final audits = await widget.companion.getAuditLog(limit: 20);
      if (!mounted) return;
      setState(() {
        _status = status;
        _notifications = notes;
        _auditLog = audits;
        if (status.isAndroidSupported) {
          _overlayMode = status.hudOverlayMode;
          _overlaySkin = status.hudOverlaySkin;
          _autoEdgeHide = status.hudOverlayAutoEdgeHide;
        }
      });
      widget.onOverlayPrefsChanged?.call(
        running: status.hudOverlayRunning,
        mode: _overlayMode,
        skin: _overlaySkin,
        autoEdgeHide: _autoEdgeHide,
      );
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  Future<void> _loadApps() async {
    final apps = await widget.companion.listInstalledApps(
      query: _appQueryCtrl.text,
      limit: 40,
    );
    if (!mounted) return;
    setState(() {
      _apps = apps;
      _bannerMsg = widget.l10n.zh
          ? '已探测 ${apps.length} 个可启动应用'
          : 'Discovered ${apps.length} launchable app(s)';
    });
  }

  Future<void> _applyOverlayConfig({
    required bool enabled,
    String? mode,
    String? skin,
    bool? autoEdgeHide,
    String? bubble,
  }) async {
    final nextMode = mode ?? _overlayMode;
    final nextSkin = skin ?? _overlaySkin;
    final nextAutoEdgeHide = autoEdgeHide ?? _autoEdgeHide;
    final busy = widget.mesh.allSessions
        .where((s) => s.phase == SessionPhase.running || s.phase == SessionPhase.waiting)
        .length;
    final asks = widget.mesh.allAsks;
    final deviceTasks = widget.mesh.pendingDeviceTasks;
    final mood = CompanionBridge.deriveOverlayMood(
      emergencyStopActive: _status.emergencyStopActive,
      pendingDeviceTasks: deviceTasks.length,
      pendingAsks: asks.length,
      busySessions: busy,
      hasConnectedPeer: widget.mesh.peers.any((p) => p.connected),
    );
    final res = await widget.companion.setMobileHudOverlay(
      enabled: enabled,
      busy: busy,
      asks: asks.length,
      pendingDeviceTasks: deviceTasks.length,
      mode: nextMode,
      mood: mood,
      skin: nextSkin,
      bubble: bubble,
      autoEdgeHide: nextAutoEdgeHide,
    );
    if (!mounted) return;
    setState(() {
      _overlayMode = nextMode;
      _overlaySkin = nextSkin;
      _autoEdgeHide = nextAutoEdgeHide;
      if (res['ok'] != true) {
        _bannerMsg = widget.l10n.zh
            ? '悬浮桌宠/HUD 未启动（${res['code'] ?? '需要系统悬浮窗权限'}），已自动保留应用内 HUD 状态条'
            : 'Floating Pet/HUD unavailable (${res['code'] ?? 'grant overlay permission'}); in-app HUD stays active';
      } else if (bubble != null && bubble.isNotEmpty) {
        _bannerMsg = widget.l10n.zh ? '已向悬浮桌宠推送气泡：$bubble' : 'Sent overlay bubble: $bubble';
      } else {
        _bannerMsg = enabled
            ? (widget.l10n.zh
                ? '悬浮${nextMode == 'pet' ? '桌宠小鹊' : 'HUD 胶囊'}已开启（皮肤: $nextSkin）'
                : 'Floating ${nextMode == 'pet' ? 'Pet Mascot' : 'HUD Pill'} started ($nextSkin)')
            : (widget.l10n.zh ? '桌面悬浮窗已关闭' : 'Floating overlay stopped');
      }
    });
    widget.onOverlayPrefsChanged?.call(
      running: enabled && res['ok'] == true,
      mode: nextMode,
      skin: nextSkin,
      autoEdgeHide: nextAutoEdgeHide,
    );
    await _refreshAll();
  }

  Future<void> _toggleHudOverlay(bool next) => _applyOverlayConfig(enabled: next);

  Future<void> _confirmAndLaunchApp(CompanionAppItem app) async {
    final zh = widget.l10n.zh;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: Text(zh ? 'SafetyGate 显式授权确认' : 'SafetyGate Explicit Consent'),
        content: Text(
          zh
              ? '确认允许 MapleOS 启动应用「${app.label}」(${app.packageName})？'
              : 'Allow MapleOS Companion to launch "${app.label}" (${app.packageName})?',
        ),
        actions: [
          TextButton(onPressed: () => Navigator.pop(ctx, false), child: Text(widget.l10n.deny)),
          FilledButton(onPressed: () => Navigator.pop(ctx, true), child: Text(widget.l10n.allowOnce)),
        ],
      ),
    );
    if (confirmed != true) return;
    final res = await widget.companion.launchApp(app.packageName, confirmed: true);
    if (!mounted) return;
    setState(() {
      _bannerMsg = res['ok'] == true
          ? (zh ? '已启动 ${app.label}' : 'Launched ${app.label}')
          : '${res['code']}: ${res['message']}';
    });
    await _refreshAll();
  }

  Future<void> _captureUiTree() async {
    final res = await widget.companion.captureUiTree(maxNodes: 40, maxDepth: 6);
    if (!mounted) return;
    setState(() {
      _lastUiTree = res;
      _bannerMsg = res['ok'] == true
          ? (widget.l10n.zh
              ? '已采样 ${res['count']} 个安全 UI 节点（已隔离密码框 ${res['redactedPasswordFields']} 个）'
              : 'Captured ${res['count']} safe UI nodes (${res['redactedPasswordFields']} password fields redacted)')
          : '${res['code']}: ${res['message']}';
    });
    await _refreshAll();
  }

  @override
  Widget build(BuildContext context) {
    final zh = widget.l10n.zh;
    final busy = widget.mesh.allSessions
        .where((s) => s.phase == SessionPhase.running || s.phase == SessionPhase.waiting)
        .length;
    final asks = widget.mesh.allAsks.length;

    return ListView(
      padding: const EdgeInsets.all(16),
      children: [
        // In-app fallback Mobile HUD capsule (always available even without overlay permission)
        Card(
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
            child: Row(
              children: [
                Icon(
                  _status.emergencyStopActive ? Icons.gpp_bad : Icons.bolt,
                  color: _status.emergencyStopActive
                      ? Colors.redAccent
                      : (asks > 0 ? Colors.amber : Colors.greenAccent),
                ),
                const SizedBox(width: 10),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        _status.emergencyStopActive
                            ? (zh ? 'Mobile HUD · 急停锁定中' : 'Mobile HUD · HALTED')
                            : (zh
                                ? 'Mobile HUD · $busy 个活跃任务 · $asks 个待审批'
                                : 'Mobile HUD · $busy live · $asks pending asks'),
                        style: Theme.of(context).textTheme.titleSmall,
                      ),
                      Text(
                        zh
                            ? '平台: ${_status.platform} · 非 ADB 原生 Companion 运行时'
                            : 'Platform: ${_status.platform} · Non-ADB Native Companion',
                        style: Theme.of(context).textTheme.bodySmall,
                      ),
                    ],
                  ),
                ),
                FilledButton.tonal(
                  style: FilledButton.styleFrom(
                    backgroundColor: Colors.red.withValues(alpha: 0.18),
                    foregroundColor: Colors.redAccent,
                  ),
                  onPressed: () async {
                    await widget.companion.triggerEmergencyStop();
                    await _refreshAll();
                    if (mounted) {
                      setState(() {
                        _bannerMsg = zh
                            ? '已触发全局急停：所有本机自动化控制立即切断'
                            : 'Emergency stop active: all local automation halted';
                      });
                    }
                  },
                  child: Text(zh ? '急停' : 'STOP'),
                ),
              ],
            ),
          ),
        ),

        if (_bannerMsg != null) ...[
          const SizedBox(height: 8),
          Card(
            child: Padding(
              padding: const EdgeInsets.all(12),
              child: Text(_bannerMsg!),
            ),
          ),
        ],

        if (widget.mesh.pendingDeviceTasks.isNotEmpty) ...[
          const SizedBox(height: 12),
          Card(
            color: Colors.amber.withValues(alpha: 0.12),
            child: Padding(
              padding: const EdgeInsets.all(14),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    zh
                        ? '来自 PC 的受控手机任务 (${widget.mesh.pendingDeviceTasks.length}) · 等待 SafetyGate 显式确认'
                        : 'Inbound PC Device Tasks (${widget.mesh.pendingDeviceTasks.length}) · Explicit SafetyGate Consent',
                    style: Theme.of(context).textTheme.titleMedium,
                  ),
                  const SizedBox(height: 8),
                  for (final task in widget.mesh.pendingDeviceTasks)
                    Card(
                      margin: const EdgeInsets.only(bottom: 8),
                      child: Padding(
                        padding: const EdgeInsets.all(12),
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Row(
                              children: [
                                Expanded(
                                  child: Text(
                                    '${task.action} · ${task.fromHostLabel}',
                                    style: Theme.of(context).textTheme.titleSmall,
                                  ),
                                ),
                                Chip(
                                  label: Text(
                                    task.signatureVerified
                                        ? (zh ? 'Ed25519 已验签' : 'Ed25519 Verified')
                                        : 'Unverified',
                                  ),
                                ),
                              ],
                            ),
                            const SizedBox(height: 4),
                            Text(task.summary),
                            if (task.params.isNotEmpty) ...[
                              const SizedBox(height: 4),
                              Text(
                                task.params.toString(),
                                style: Theme.of(context).textTheme.bodySmall,
                              ),
                            ],
                            const SizedBox(height: 10),
                            Row(
                              mainAxisAlignment: MainAxisAlignment.end,
                              children: [
                                OutlinedButton(
                                  onPressed: () async {
                                    await widget.mesh.resolveInboundDeviceTask(
                                      requestId: task.requestId,
                                      approve: false,
                                    );
                                    if (mounted) {
                                      setState(() {
                                        _bannerMsg = zh
                                            ? '已拒绝 PC 任务：${task.action}'
                                            : 'Denied PC task: ${task.action}';
                                      });
                                    }
                                  },
                                  child: Text(widget.l10n.deny),
                                ),
                                const SizedBox(width: 8),
                                FilledButton(
                                  onPressed: () async {
                                    final res = await widget.mesh.resolveInboundDeviceTask(
                                      requestId: task.requestId,
                                      approve: true,
                                    );
                                    await _refreshAll();
                                    if (mounted) {
                                      setState(() {
                                        _bannerMsg = res['ok'] == true
                                            ? (zh
                                                ? '已确认执行并回传结果：${task.action}'
                                                : 'Approved, executed & reported: ${task.action}')
                                            : '${res['code']}: ${res['error']}';
                                      });
                                    }
                                  },
                                  child: Text(zh ? '确认执行并回传' : 'Confirm & Run'),
                                ),
                              ],
                            ),
                          ],
                        ),
                      ),
                    ),
                ],
              ),
            ),
          ),
        ],

        const SizedBox(height: 12),
        Card(
          child: Padding(
            padding: const EdgeInsets.all(14),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Row(
                  children: [
                    Expanded(
                      child: Text(
                        zh ? 'Android 原生权限与 SafetyGate 治理' : 'Native Permissions & SafetyGate',
                        style: Theme.of(context).textTheme.titleMedium,
                      ),
                    ),
                    IconButton(
                      onPressed: _loading ? null : _refreshAll,
                      icon: const Icon(Icons.refresh),
                    ),
                  ],
                ),
                const SizedBox(height: 8),
                SwitchListTile(
                  contentPadding: EdgeInsets.zero,
                  title: Text(zh ? '允许受控本机操作 (显式 Opt-in)' : 'Enable Controlled Local Actions'),
                  subtitle: Text(
                    zh
                        ? '默认关闭；开启后仍受金融/密码包黑名单与单次显式确认约束'
                        : 'Off by default; protected by sensitive-package denylist & explicit consent',
                  ),
                  value: _status.automationEnabled && !_status.emergencyStopActive,
                  onChanged: (v) async {
                    await widget.companion.setPolicy(automationEnabled: v);
                    await _refreshAll();
                  },
                ),
                SwitchListTile(
                  contentPadding: EdgeInsets.zero,
                  title: Text(zh ? '独立悬浮桌宠 / Mobile HUD（App 外常驻）' : 'Floating Pet Mascot / Mobile HUD'),
                  subtitle: Text(
                    _status.overlayPermissionGranted
                        ? (zh
                            ? '悬浮窗权限已就绪 · 单击展开快捷条 · 双击摸头 · 拖拽贴边'
                            : 'Overlay ready · Tap drawer · Double-tap pet · Drag to snap')
                        : (zh ? '未授权悬浮窗，将自动降级为上方应用内 HUD 条' : 'Grant overlay permission or use in-app HUD'),
                  ),
                  value: _status.hudOverlayRunning,
                  onChanged: _toggleHudOverlay,
                ),
                Padding(
                  padding: const EdgeInsets.only(bottom: 8),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Wrap(
                        spacing: 8,
                        runSpacing: 6,
                        crossAxisAlignment: WrapCrossAlignment.center,
                        children: [
                          Text(
                            zh ? '浮层形态:' : 'Mode:',
                            style: Theme.of(context).textTheme.bodySmall,
                          ),
                          ChoiceChip(
                            label: Text(zh ? '悬浮桌宠' : 'Pet Mascot'),
                            selected: _overlayMode == 'pet',
                            onSelected: (_) {
                              setState(() => _overlayMode = 'pet');
                              if (_status.hudOverlayRunning) {
                                _applyOverlayConfig(enabled: true, mode: 'pet');
                              }
                            },
                          ),
                          ChoiceChip(
                            label: Text(zh ? '状态胶囊' : 'HUD Pill'),
                            selected: _overlayMode == 'pill',
                            onSelected: (_) {
                              setState(() => _overlayMode = 'pill');
                              if (_status.hudOverlayRunning) {
                                _applyOverlayConfig(enabled: true, mode: 'pill');
                              }
                            },
                          ),
                        ],
                      ),
                      const SizedBox(height: 6),
                      Wrap(
                        spacing: 6,
                        runSpacing: 6,
                        crossAxisAlignment: WrapCrossAlignment.center,
                        children: [
                          Text(
                            zh ? '桌宠皮肤:' : 'Skin:',
                            style: Theme.of(context).textTheme.bodySmall,
                          ),
                          for (final skin in const ['cyber', 'ink', 'spirit', 'pixel'])
                            ChoiceChip(
                              label: Text(skin.toUpperCase()),
                              selected: _overlaySkin == skin,
                              onSelected: (_) {
                                setState(() => _overlaySkin = skin);
                                if (_status.hudOverlayRunning) {
                                  _applyOverlayConfig(enabled: true, skin: skin);
                                }
                              },
                            ),
                        ],
                      ),
                      SwitchListTile(
                        contentPadding: EdgeInsets.zero,
                        dense: true,
                        title: Text(zh ? '闲置 15 秒贴边半透明收起' : 'Auto Edge-Dim After 15s Idle'),
                        value: _autoEdgeHide,
                        onChanged: (v) {
                          setState(() => _autoEdgeHide = v);
                          if (_status.hudOverlayRunning) {
                            _applyOverlayConfig(enabled: true, autoEdgeHide: v);
                          }
                        },
                      ),
                      if (_status.hudOverlayRunning)
                        OutlinedButton.icon(
                          onPressed: () => _applyOverlayConfig(
                            enabled: true,
                            bubble: zh ? '小鹊正在桌面守护你的 Agent 队列 ✨' : 'Pip is watching your agents ✨',
                          ),
                          icon: const Icon(Icons.chat_bubble_outline, size: 16),
                          label: Text(zh ? '测试浮层气泡' : 'Test Overlay Bubble'),
                        ),
                    ],
                  ),
                ),
                SwitchListTile(
                  contentPadding: EdgeInsets.zero,
                  title: Text(zh ? '通知感知收件箱（自动脱敏验证码）' : 'Opt-in Notification Listener (OTP Redacted)'),
                  subtitle: Text(
                    _status.notificationListenerEnabled
                        ? (zh ? '系统通知读取已授权' : 'Notification Listener authorized')
                        : (zh ? '未在系统设置授予通知读取权限' : 'Notification Listener not enabled in Android Settings'),
                  ),
                  value: _status.notificationCaptureEnabled,
                  onChanged: (v) async {
                    await widget.companion.setPolicy(notificationCaptureEnabled: v);
                    await _refreshAll();
                  },
                ),
                const Divider(),
                Wrap(
                  spacing: 8,
                  runSpacing: 8,
                  children: [
                    OutlinedButton.icon(
                      onPressed: () => widget.companion.openSystemSetting('accessibility'),
                      icon: Icon(
                        _status.accessibilityEnabled ? Icons.check_circle : Icons.accessibility_new,
                        size: 16,
                      ),
                      label: Text(zh ? '无障碍服务授权' : 'Accessibility'),
                    ),
                    OutlinedButton.icon(
                      onPressed: () => widget.companion.openSystemSetting('notifications'),
                      icon: Icon(
                        _status.notificationListenerEnabled ? Icons.check_circle : Icons.notifications_active,
                        size: 16,
                      ),
                      label: Text(zh ? '通知读取授权' : 'Notifications'),
                    ),
                    OutlinedButton.icon(
                      onPressed: () => widget.companion.openSystemSetting('overlay'),
                      icon: Icon(
                        _status.overlayPermissionGranted ? Icons.check_circle : Icons.layers,
                        size: 16,
                      ),
                      label: Text(zh ? '悬浮窗授权' : 'Overlay HUD'),
                    ),
                  ],
                ),
              ],
            ),
          ),
        ),

        const SizedBox(height: 12),
        Card(
          child: Padding(
            padding: const EdgeInsets.all(14),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  zh ? '本机无障碍观测与 Intent 应用调度（无 ADB）' : 'Non-ADB Inspection & Intent App Control',
                  style: Theme.of(context).textTheme.titleMedium,
                ),
                const SizedBox(height: 10),
                Wrap(
                  spacing: 8,
                  runSpacing: 8,
                  children: [
                    FilledButton.tonalIcon(
                      onPressed: _captureUiTree,
                      icon: const Icon(Icons.account_tree_outlined, size: 16),
                      label: Text(zh ? '采样当前 UI 树' : 'Capture Safe UI Tree'),
                    ),
                    OutlinedButton.icon(
                      onPressed: _loadApps,
                      icon: const Icon(Icons.apps_outlined, size: 16),
                      label: Text(zh ? '探测已装应用' : 'List Launchable Apps'),
                    ),
                  ],
                ),
                if (_lastUiTree != null) ...[
                  const SizedBox(height: 10),
                  Text(
                    'UI Tree: ${_lastUiTree!['ok'] == true ? '${_lastUiTree!['packageName']} (${_lastUiTree!['count']} nodes)' : '${_lastUiTree!['code']}: ${_lastUiTree!['message']}'}',
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
                ],
                const SizedBox(height: 10),
                Row(
                  children: [
                    Expanded(
                      child: TextField(
                        controller: _deepLinkCtrl,
                        decoration: InputDecoration(
                          isDense: true,
                          hintText: zh ? '输入安全 Deep Link (https://...)' : 'Enter safe URI (https://...)',
                          border: const OutlineInputBorder(),
                        ),
                      ),
                    ),
                    const SizedBox(width: 8),
                    FilledButton(
                      onPressed: () async {
                        final uri = _deepLinkCtrl.text.trim();
                        if (uri.isEmpty) return;
                        final res = await widget.companion.openDeepLink(uri, confirmed: true);
                        if (!mounted) return;
                        setState(() {
                          _bannerMsg = res['ok'] == true
                              ? (zh ? '已打开 $uri' : 'Opened $uri')
                              : '${res['code']}: ${res['message']}';
                        });
                        await _refreshAll();
                      },
                      child: Text(zh ? '跳转' : 'Open'),
                    ),
                  ],
                ),
                if (_apps.isNotEmpty) ...[
                  const SizedBox(height: 10),
                  for (final app in _apps.take(8))
                    ListTile(
                      dense: true,
                      contentPadding: EdgeInsets.zero,
                      title: Text(app.label),
                      subtitle: Text(app.packageName),
                      trailing: app.sensitiveBlocked
                          ? Chip(label: Text(zh ? '安全隔离' : 'Protected'))
                          : OutlinedButton(
                              onPressed: () => _confirmAndLaunchApp(app),
                              child: Text(zh ? '启动' : 'Launch'),
                            ),
                    ),
                ],
              ],
            ),
          ),
        ),

        const SizedBox(height: 12),
        Card(
          child: Padding(
            padding: const EdgeInsets.all(14),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Row(
                  children: [
                    Expanded(
                      child: Text(
                        zh ? '脱敏通知收件箱 (${_notifications.length})' : 'Redacted Notifications (${_notifications.length})',
                        style: Theme.of(context).textTheme.titleMedium,
                      ),
                    ),
                    if (_notifications.isNotEmpty)
                      TextButton(
                        onPressed: () async {
                          await widget.companion.clearNotifications();
                          await _refreshAll();
                        },
                        child: Text(zh ? '清空' : 'Clear'),
                      ),
                  ],
                ),
                if (_notifications.isEmpty)
                  Text(
                    zh ? '暂无已授权捕获的通知。' : 'No captured notifications.',
                    style: Theme.of(context).textTheme.bodySmall,
                  )
                else
                  for (final n in _notifications.take(6))
                    ListTile(
                      dense: true,
                      contentPadding: EdgeInsets.zero,
                      title: Text(n.title.isNotEmpty ? n.title : n.packageName),
                      subtitle: Text(n.text, maxLines: 2, overflow: TextOverflow.ellipsis),
                    ),
              ],
            ),
          ),
        ),

        const SizedBox(height: 12),
        Card(
          child: Padding(
            padding: const EdgeInsets.all(14),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  zh ? 'SafetyGate 决策审计 (${_auditLog.length})' : 'SafetyGate Audit (${_auditLog.length})',
                  style: Theme.of(context).textTheme.titleMedium,
                ),
                const SizedBox(height: 6),
                if (_auditLog.isEmpty)
                  Text(
                    zh ? '暂无本机动作审计记录。' : 'No local safety audit entries yet.',
                    style: Theme.of(context).textTheme.bodySmall,
                  )
                else
                  for (final item in _auditLog.take(8))
                    ListTile(
                      dense: true,
                      contentPadding: EdgeInsets.zero,
                      title: Text('${item.action} · ${item.verdict} (${item.riskLevel})'),
                      subtitle: Text('${item.code}: ${item.reason}'),
                    ),
              ],
            ),
          ),
        ),
      ],
    );
  }
}
