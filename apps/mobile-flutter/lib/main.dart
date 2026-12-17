import 'dart:async';

import 'package:flutter/material.dart';
import 'l10n/strings.dart';
import 'models/contracts.dart';
import 'screens/approvals_screen.dart';
import 'screens/cockpit_screen.dart';
import 'screens/companion_screen.dart';
import 'screens/pairing_wearable_screen.dart';
import 'screens/session_terminal_screen.dart';
import 'services/companion_bridge.dart';
import 'services/mesh_client.dart';
import 'services/native_bridge.dart';
import 'theme/tokens.dart';

void main() {
  runApp(const MagpieDeckMobileApp());
}

class MagpieDeckMobileApp extends StatefulWidget {
  final MeshClient? mesh;
  final NativeBridge? bridge;
  final CompanionBridge? companion;

  const MagpieDeckMobileApp({super.key, this.mesh, this.bridge, this.companion});

  @override
  State<MagpieDeckMobileApp> createState() => _MagpieDeckMobileAppState();
}

class _MagpieDeckMobileAppState extends State<MagpieDeckMobileApp> {
  late final MeshClient _mesh = widget.mesh ?? MeshClient();
  late final NativeBridge _bridge = widget.bridge ?? NativeBridge();
  late final CompanionBridge _companion = widget.companion ?? const CompanionBridge();
  late final bool _ownsMesh = widget.mesh == null;
  late final bool _ownsBridge = widget.bridge == null;
  final Set<String> _notifiedAskKeys = <String>{};
  StreamSubscription<int>? _overlayNavSub;
  Timer? _overlaySyncTimer;
  bool _overlayRunning = false;
  String _overlayMode = 'pet';
  String _overlaySkin = 'cyber';
  bool _overlayAutoEdgeHide = true;
  String? _lastOverlayBubbleKey;
  int _tabIndex = 0;
  bool _dark = true;
  bool _zh = true;

  @override
  void initState() {
    super.initState();
    _mesh.attachCompanionBridge(_companion);
    _mesh.addListener(_onMeshChanged);
    _overlayNavSub = _companion.watchOverlayNavigations().listen((tabIdx) {
      if (!mounted) return;
      if (tabIdx >= 0 && tabIdx <= 4) {
        setState(() => _tabIndex = tabIdx);
      }
    });
    unawaited(_bootRestore());
    _bridge.wearableReplies.listen((ev) async {
      final askId = ev['askId']?.toString();
      final reply = ev['replyText']?.toString();
      if (askId == null || reply == null) return;
      final match = _mesh.allAsks.where((a) => a.askId == askId).firstOrNull;
      if (match == null) return;
      final lower = reply.trim().toLowerCase();
      final action = (lower == 'deny' || reply.trim() == '拒绝') ? 'deny' : 'allow-once';
      if (action != 'deny' && match.riskLevel.isHighRisk) return;
      await _mesh.decideRemoteAsk(ask: match, action: action, channel: 'wearable');
    });
    _bridge.watchActions.listen((ev) async {
      final type = ev['type']?.toString();
      if (type == 'wear-decide') {
        final askId = ev['askId']?.toString();
        final action = ev['action']?.toString() ?? 'deny';
        if (askId == null) return;
        final match = _mesh.allAsks.where((a) => a.askId == askId).firstOrNull;
        if (match == null) return;
        if (action != 'deny' && match.riskLevel.isHighRisk) return;
        await _mesh.decideRemoteAsk(ask: match, action: action, channel: 'wearable');
      } else if (type == 'watch-voice-prompt') {
        final text = ev['text']?.toString().trim() ?? '';
        if (text.isEmpty) return;
        final sessions = _mesh.allSessions;
        final target = sessions
                .where((s) => s.phase == SessionPhase.running || s.phase == SessionPhase.waiting)
                .firstOrNull ??
            sessions.firstOrNull;
        if (target != null) {
          await _mesh.sendSessionReply(session: target, text: text);
        }
      }
    });
  }

  Future<void> _bootRestore() async {
    await _mesh.restorePersistedState();
    final initialTab = await _companion.consumeInitialTab();
    final compStatus = await _companion.getStatus();
    if (!mounted) return;
    setState(() {
      _overlayRunning = compStatus.hudOverlayRunning;
      _overlayMode = compStatus.hudOverlayMode;
      _overlaySkin = compStatus.hudOverlaySkin;
      _overlayAutoEdgeHide = compStatus.hudOverlayAutoEdgeHide;
      if (initialTab != null && initialTab >= 0 && initialTab <= 4) {
        _tabIndex = initialTab;
      }
    });
  }

  void _onOverlayPrefsChanged({
    required bool running,
    required String mode,
    required String skin,
    required bool autoEdgeHide,
  }) {
    _overlayRunning = running;
    _overlayMode = mode;
    _overlaySkin = skin;
    _overlayAutoEdgeHide = autoEdgeHide;
  }

  void _scheduleOverlaySync() {
    if (!_overlayRunning) return;
    _overlaySyncTimer?.cancel();
    _overlaySyncTimer = Timer(const Duration(milliseconds: 300), () {
      unawaited(_pushLiveOverlayState());
    });
  }

  Future<void> _pushLiveOverlayState() async {
    if (!_overlayRunning) return;
    final busy = _mesh.allSessions
        .where((s) => s.phase == SessionPhase.running || s.phase == SessionPhase.waiting)
        .length;
    final asks = _mesh.allAsks;
    final deviceTasks = _mesh.pendingDeviceTasks;
    final connectedPeer = _mesh.peers.any((p) => p.connected);
    final mood = CompanionBridge.deriveOverlayMood(
      emergencyStopActive: false,
      pendingDeviceTasks: deviceTasks.length,
      pendingAsks: asks.length,
      busySessions: busy,
      hasConnectedPeer: connectedPeer,
    );

    final bubbleKey = deviceTasks.isNotEmpty
        ? 'dt:${deviceTasks.first.requestId}'
        : (asks.isNotEmpty ? 'ask:${asks.first.askId}:${asks.first.fenceToken}' : null);
    String? bubble;
    if (bubbleKey != null && bubbleKey != _lastOverlayBubbleKey) {
      _lastOverlayBubbleKey = bubbleKey;
      bubble = CompanionBridge.deriveOverlayBubble(
        emergencyStopActive: false,
        latestDeviceTaskAction: deviceTasks.isNotEmpty ? deviceTasks.first.action : null,
        latestAskToolName: asks.isNotEmpty ? asks.first.toolName : null,
        latestAskHighRisk: asks.isNotEmpty && asks.first.riskLevel.isHighRisk,
        zh: _zh,
      );
    }

    await _companion.setMobileHudOverlay(
      enabled: true,
      busy: busy,
      asks: asks.length,
      pendingDeviceTasks: deviceTasks.length,
      mode: _overlayMode,
      mood: mood,
      skin: _overlaySkin,
      bubble: bubble,
      autoEdgeHide: _overlayAutoEdgeHide,
    );
  }

  int _computeHonestMinQuotaPct() {
    int? minPct;
    for (final peer in _mesh.peers) {
      for (final val in peer.quotas.values) {
        num? pct;
        if (val is Map) {
          final raw = val['remainingPct'] ?? val['percent'] ?? val['pct'];
          if (raw is num) pct = raw;
        }
        if (pct != null) {
          final clamped = pct.round().clamp(0, 100);
          minPct = minPct == null ? clamped : (clamped < minPct ? clamped : minPct);
        }
      }
    }
    return minPct ?? 255;
  }

  void _onMeshChanged() {
    final asks = _mesh.allAsks;
    for (final ask in asks) {
      final key = '${ask.askId}:${ask.fenceToken}';
      if (_notifiedAskKeys.add(key)) {
        _bridge.pushTier1Notification(ask);
        _bridge.triggerMobileHaptic(
          ask.riskLevel.isHighRisk ? 'high-risk-or-low-quota' : 'pending-normal-ask',
        );
      }
    }
    if (asks.isNotEmpty || _mesh.allSessions.isNotEmpty) {
      final busy = _mesh.allSessions
          .where((s) => s.phase == SessionPhase.running || s.phase == SessionPhase.waiting)
          .length;
      _bridge.syncTier2Frame(WearableFrameModel(
        ts: DateTime.now().millisecondsSinceEpoch ~/ 1000,
        busy: busy,
        qMin: _computeHonestMinQuotaPct(),
        ask: asks.isNotEmpty ? asks.first : null,
      ));
    }
    _scheduleOverlaySync();
    if (mounted) setState(() {});
  }

  @override
  void dispose() {
    _overlaySyncTimer?.cancel();
    _overlayNavSub?.cancel();
    _mesh.removeListener(_onMeshChanged);
    if (_ownsBridge) _bridge.dispose();
    if (_ownsMesh) _mesh.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final l10n = L10n(_zh);
    return MaterialApp(
      title: l10n.appTitle,
      theme: buildMagpieTheme(_dark),
      home: Scaffold(
        appBar: AppBar(
          title: Text(l10n.appTitle),
          actions: [
            IconButton(
              onPressed: () => setState(() => _zh = !_zh),
              icon: Text(_zh ? 'EN' : '中', style: const TextStyle(fontWeight: FontWeight.bold)),
            ),
            IconButton(
              onPressed: () => setState(() => _dark = !_dark),
              icon: Icon(_dark ? Icons.light_mode : Icons.dark_mode),
            ),
          ],
        ),
        body: IndexedStack(
          index: _tabIndex,
          children: [
            CockpitScreen(mesh: _mesh, l10n: l10n),
            ApprovalsScreen(mesh: _mesh, l10n: l10n),
            SessionTerminalScreen(mesh: _mesh, l10n: l10n),
            CompanionScreen(
              mesh: _mesh,
              companion: _companion,
              l10n: l10n,
              onOverlayPrefsChanged: _onOverlayPrefsChanged,
            ),
            PairingWearableScreen(mesh: _mesh, bridge: _bridge, l10n: l10n),
          ],
        ),
        bottomNavigationBar: NavigationBar(
          selectedIndex: _tabIndex,
          onDestinationSelected: (idx) => setState(() => _tabIndex = idx),
          destinations: [
            NavigationDestination(icon: const Icon(Icons.dashboard_outlined), label: l10n.tabDeck),
            NavigationDestination(
              icon: Badge(
                isLabelVisible: _mesh.allAsks.isNotEmpty,
                label: Text('${_mesh.allAsks.length}'),
                child: const Icon(Icons.verified_user_outlined),
              ),
              label: l10n.tabAsks,
            ),
            NavigationDestination(icon: const Icon(Icons.terminal_outlined), label: l10n.tabTerm),
            NavigationDestination(
              icon: Badge(
                isLabelVisible: _mesh.pendingDeviceTasks.isNotEmpty,
                label: Text('${_mesh.pendingDeviceTasks.length}'),
                child: const Icon(Icons.smartphone_outlined),
              ),
              label: l10n.tabCompanion,
            ),
            NavigationDestination(icon: const Icon(Icons.watch_outlined), label: l10n.tabMesh),
          ],
        ),
      ),
    );
  }
}
