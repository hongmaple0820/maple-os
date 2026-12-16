import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';
import 'package:cryptography/cryptography.dart';
import 'package:flutter/foundation.dart';

import '../models/contracts.dart';
import 'companion_bridge.dart';
import 'local_store.dart';

typedef MeshWsConnector = Future<WebSocket> Function(String wssUrl, String expectedPinSha256);

class InboundDeviceTask {
  final String requestId;
  final String fromEnvId;
  final String fromHostLabel;
  final String action;
  final Map<String, dynamic> params;
  final String summary;
  final int receivedAt;
  final bool signatureVerified;
  String status;

  InboundDeviceTask({
    required this.requestId,
    required this.fromEnvId,
    required this.fromHostLabel,
    required this.action,
    required this.params,
    required this.summary,
    required this.receivedAt,
    required this.signatureVerified,
    this.status = 'pending_consent',
  });
}

class ConnectedPeerState {
  final PairingPayloadModel peer;
  bool connected;
  int? latencyMs;
  List<UnifiedSessionModel> sessions;
  List<ApprovalAskModel> asks;
  String? lastError;
  String authorityRole;
  Map<String, dynamic> quotas;
  int epoch;
  int seq;

  ConnectedPeerState({
    required this.peer,
    this.connected = false,
    this.latencyMs,
    this.sessions = const [],
    this.asks = const [],
    this.lastError,
    this.authorityRole = 'execution-host',
    this.quotas = const {},
    this.epoch = 0,
    this.seq = 0,
  });
}

class MeshClient extends ChangeNotifier {
  static final _ed25519 = Ed25519();

  final String mobileEnvId;
  final MobileLocalStore _store;
  final MeshWsConnector? _wsConnector;

  SimpleKeyPair? _keyPair;
  String _publicKeyHex = '';
  int _idSeq = 0;

  bool _disposed = false;

  final Map<String, ConnectedPeerState> _peers = {};
  final Map<String, WebSocket> _sockets = {};
  final Map<String, StreamSubscription<dynamic>> _socketSubs = {};
  final Map<String, SyncCursor> _syncState = {};
  final List<OutboxItem> _outbox = [];
  final Set<String> _flushingPeers = {};

  final Map<String, Completer<Map<String, dynamic>>> _pendingDecides = {};
  final Map<String, Completer<Map<String, dynamic>>> _pendingPrompts = {};
  final Map<String, Completer<Map<String, dynamic>>> _pendingPtySpawns = {};
  final List<InboundDeviceTask> _pendingDeviceTasks = [];
  final Map<String, WebSocket> _deviceTaskReplySockets = {};
  CompanionBridge _companionBridge = const CompanionBridge();
  final StreamController<Map<String, dynamic>> _ptyOutputs =
      StreamController<Map<String, dynamic>>.broadcast();

  Stream<Map<String, dynamic>> get ptyOutputs => _ptyOutputs.stream;
  List<InboundDeviceTask> get pendingDeviceTasks => List.unmodifiable(_pendingDeviceTasks);

  void attachCompanionBridge(CompanionBridge bridge) {
    _companionBridge = bridge;
  }

  MeshClient({
    this.mobileEnvId = 'env_mobile_flutter',
    MobileLocalStore? store,
    MeshWsConnector? wsConnector,
  })  : _store = store ?? MobileLocalStore(),
        _wsConnector = wsConnector;

  String get publicKeyHex => _publicKeyHex;
  MobileLocalStore get store => _store;
  List<ConnectedPeerState> get peers => _peers.values.toList(growable: false);
  List<OutboxItem> get outbox => List.unmodifiable(_outbox);
  Map<String, SyncCursor> get syncState => Map.unmodifiable(_syncState);

  List<UnifiedSessionModel> get allSessions =>
      _peers.values.expand((p) => p.sessions).toList(growable: false);

  List<ApprovalAskModel> get allAsks =>
      _peers.values.expand((p) => p.asks).toList(growable: false);

  static String _toHex(List<int> bytes) =>
      bytes.map((b) => b.toRadixString(16).padLeft(2, '0')).join();

  static List<int>? _fromHex(String hex) {
    final cleaned = hex.trim();
    if (cleaned.length != 64) return null;
    final out = <int>[];
    for (var i = 0; i < cleaned.length; i += 2) {
      final parsed = int.tryParse(cleaned.substring(i, i + 2), radix: 16);
      if (parsed == null) return null;
      out.add(parsed);
    }
    return out;
  }

  String _nextUniqueId(String prefix) {
    _idSeq += 1;
    return '${prefix}_${DateTime.now().microsecondsSinceEpoch}_$_idSeq';
  }

  @override
  void notifyListeners() {
    if (_disposed) return;
    super.notifyListeners();
  }

  Future<void> ensureIdentity() async {
    if (_keyPair != null) return;
    await _store.ensureInitialized();
    final saved = await _store.loadIdentity();
    if (saved != null) {
      final seedBytes = _fromHex(saved.seedHex);
      if (seedBytes != null) {
        final kp = await _ed25519.newKeyPairFromSeed(seedBytes);
        final pub = await kp.extractPublicKey();
        _keyPair = kp;
        _publicKeyHex = _toHex(pub.bytes);
        return;
      }
    }
    final kp = await _ed25519.newKeyPair();
    final seedBytes = await kp.extractPrivateKeyBytes();
    final pub = await kp.extractPublicKey();
    _keyPair = kp;
    _publicKeyHex = _toHex(pub.bytes);
    await _store.saveIdentity(
      StoredIdentity(seedHex: _toHex(seedBytes), publicKeyHex: _publicKeyHex),
    );
  }

  Future<void> restorePersistedState() async {
    await ensureIdentity();
    final savedPeers = await _store.loadPeers();
    final savedSync = await _store.loadSyncState();
    final savedOutbox = await _store.loadOutbox();

    _syncState
      ..clear()
      ..addAll(savedSync);

    for (final p in savedPeers) {
      final existing = _peers[p.environmentId];
      final cursor = _syncState[p.environmentId];
      if (existing == null) {
        _peers[p.environmentId] = ConnectedPeerState(
          peer: p,
          connected: false,
          epoch: cursor?.epoch ?? 0,
          seq: cursor?.seq ?? 0,
        );
      }
    }

    _outbox
      ..clear()
      ..addAll(savedOutbox);

    notifyListeners();
  }

  Future<void> _persistPeers() async {
    await _store.savePeers(_peers.values.map((e) => e.peer).toList(growable: false));
  }

  /// Strictly parses `#pair=<base64url>` from URL fragment; rejects query strings,
  /// plaintext ws:// or http:// routes, and loopback self-pairing.
  PairingPayloadModel parsePairingUri(String rawUri) {
    final trimmed = rawUri.trim();
    if (trimmed.contains('?pair=') || trimmed.contains('&pair=')) {
      throw ArgumentError('Pairing secret MUST live in URL fragment (#pair=), not query parameters');
    }
    final hashIdx = trimmed.indexOf('#');
    if (hashIdx < 0) {
      throw ArgumentError('Expected magpie-deck://pair#pair=... URI');
    }
    final frag = trimmed.substring(hashIdx + 1);
    final pairPart = frag
        .split('&')
        .firstWhere((kv) => kv.startsWith('pair='), orElse: () => '')
        .replaceFirst('pair=', '');
    if (pairPart.isEmpty) {
      throw ArgumentError('Missing #pair= payload in pairing URI');
    }
    final normalized = base64Url.normalize(pairPart);
    final jsonMap = jsonDecode(utf8.decode(base64Url.decode(normalized))) as Map<String, dynamic>;
    final payload = PairingPayloadModel.fromJson(jsonMap);

    if (payload.environmentId.isEmpty || payload.publicKeyHex.isEmpty || payload.tlsPinSha256.isEmpty) {
      throw ArgumentError('Pairing payload missing host identity or TLS pin');
    }
    if (payload.environmentId == mobileEnvId ||
        (_publicKeyHex.isNotEmpty && payload.publicKeyHex == _publicKeyHex)) {
      throw ArgumentError('Anti-loopback violation: remote node matches local identity');
    }
    if (payload.routes.isEmpty) {
      throw ArgumentError('Pairing payload must specify at least one wss:// route');
    }
    for (final r in payload.routes) {
      final lower = r.url.toLowerCase();
      if (!lower.startsWith('wss://') && !lower.startsWith('https://')) {
        throw ArgumentError('Anti-downgrade violation: plaintext route rejected (${r.url})');
      }
    }
    return payload;
  }

  Future<void> pairAndConnect(String rawUri) async {
    await ensureIdentity();
    final payload = parsePairingUri(rawUri);
    final existingCursor = _syncState[payload.environmentId];
    final peerState = ConnectedPeerState(
      peer: payload,
      epoch: existingCursor?.epoch ?? 0,
      seq: existingCursor?.seq ?? 0,
    );
    _peers[payload.environmentId] = peerState;
    await _persistPeers();
    notifyListeners();

    await _connectPeerRoutes(peerState);
  }

  Future<void> reconnectPeer(String envId) async {
    await ensureIdentity();
    final peerState = _peers[envId];
    if (peerState == null) {
      throw StateError('Unknown paired peer $envId');
    }
    await _socketSubs.remove(envId)?.cancel();
    final existingWs = _sockets.remove(envId);
    if (existingWs != null) {
      try {
        await existingWs.close();
      } catch (_) {}
    }
    await _connectPeerRoutes(peerState);
  }

  Future<void> unpairPeer(String envId) async {
    await _socketSubs.remove(envId)?.cancel();
    final ws = _sockets.remove(envId);
    if (ws != null) {
      try {
        await ws.close();
      } catch (_) {}
    }
    _peers.remove(envId);
    _syncState.remove(envId);
    await _store.saveSyncState(_syncState);
    await _persistPeers();
    notifyListeners();
  }

  Future<void> _connectPeerRoutes(ConnectedPeerState peerState) async {
    String? lastErr;
    for (final route in peerState.peer.routes) {
      try {
        await _connectSingleRoute(peerState.peer, route.url, peerState);
        return;
      } catch (e) {
        lastErr = e.toString();
      }
    }
    peerState.connected = false;
    peerState.lastError = lastErr ?? 'All routes failed';
    notifyListeners();
    throw StateError(peerState.lastError!);
  }

  Future<void> _connectSingleRoute(
    PairingPayloadModel payload,
    String wssUrl,
    ConnectedPeerState state,
  ) async {
    final expectedPin = payload.tlsPinSha256.toLowerCase();
    final WebSocket ws;
    if (_wsConnector != null) {
      ws = await _wsConnector(wssUrl, expectedPin);
    } else {
      // Force every server certificate (even CA-signed) through explicit TOFU SHA-256 leaf pinning
      final httpClient = HttpClient(context: SecurityContext(withTrustedRoots: false))
        ..connectionTimeout = const Duration(seconds: 5)
        ..badCertificateCallback = (X509Certificate cert, String host, int port) {
          final actualPin = sha256.convert(cert.der).toString().toLowerCase();
          return actualPin == expectedPin;
        };
      ws = await WebSocket.connect(wssUrl, customClient: httpClient);
    }
    _sockets[payload.environmentId] = ws;

    final completer = Completer<void>();
    await _socketSubs.remove(payload.environmentId)?.cancel();
    _socketSubs[payload.environmentId] = ws.listen(
      (dynamic raw) async {
        final msg = jsonDecode(raw as String) as Map<String, dynamic>;
        final type = msg['type']?.toString();
        if (type == 'challenge') {
          if (msg['serverEnvId'] != payload.environmentId || msg['serverPubHex'] != payload.publicKeyHex) {
            await ws.close();
            if (!completer.isCompleted) completer.completeError(StateError('Peer identity mismatch'));
            return;
          }
          final nonce = base64Decode(msg['nonceB64'] as String);
          final sig = await _ed25519.sign(nonce, keyPair: _keyPair!);
          ws.add(jsonEncode({
            'type': 'auth',
            'clientEnvId': mobileEnvId,
            'clientPubHex': _publicKeyHex,
            'hostLabel': 'Flutter-Mobile',
            'signatureB64': base64Encode(sig.bytes),
            'oneTimeSecret': payload.oneTimeSecret,
            'snapshot': {
              'environmentId': mobileEnvId,
              'hostLabel': 'Flutter-Mobile',
              'at': DateTime.now().millisecondsSinceEpoch,
              'sessions': [],
              'asks': [],
              'quotas': {},
            },
          }));
        } else if (type == 'auth-ok') {
          state.connected = true;
          state.lastError = null;
          final cursor = _syncState[payload.environmentId] ?? const SyncCursor(epoch: 0, seq: 0);
          _applySnapshot(state, msg['snapshot'] as Map<String, dynamic>?, topLevelMsg: msg);
          ws.add(jsonEncode({
            'type': 'request-sync',
            'lastEpoch': cursor.epoch,
            'lastSeq': cursor.seq,
          }));
          if (!completer.isCompleted) completer.complete();
          unawaited(_flushOutboxSafe(payload.environmentId));
        } else if (type == 'auth-error') {
          if (!completer.isCompleted) {
            completer.completeError(StateError('${msg['code']}: ${msg['message']}'));
          }
        } else if (type == 'snapshot-sync') {
          _applySnapshot(state, msg['snapshot'] as Map<String, dynamic>?, topLevelMsg: msg);
        } else if (type == 'ask-resolved') {
          final resolvedId = msg['askId']?.toString();
          state.asks = state.asks.where((a) => a.askId != resolvedId).toList();
          notifyListeners();
        } else if (type == 'decide-ask-result') {
          final reqId = msg['requestId']?.toString() ?? '';
          _pendingDecides.remove(reqId)?.complete(msg);
        } else if (type == 'send-prompt-result') {
          final reqId = msg['requestId']?.toString() ?? '';
          _pendingPrompts.remove(reqId)?.complete(msg);
        } else if (type == 'pty-spawn-result') {
          final reqId = msg['requestId']?.toString() ?? '';
          _pendingPtySpawns.remove(reqId)?.complete(msg);
        } else if (type == 'pty-output') {
          final ptyId = msg['ptyId']?.toString() ?? '';
          final b64 = msg['dataB64']?.toString() ?? '';
          if (ptyId.isNotEmpty && b64.isNotEmpty) {
            final text = utf8.decode(base64Decode(b64), allowMalformed: true);
            _ptyOutputs.add({
              'envId': payload.environmentId,
              'ptyId': ptyId,
              'text': text,
            });
          }
        } else if (type == 'device-task-dispatch') {
          await handleInboundDeviceTaskFrame(
            peer: payload,
            ws: ws,
            msg: msg,
          );
        }
      },
      onDone: () {
        _socketSubs.remove(payload.environmentId);
        _sockets.remove(payload.environmentId);
        if (_disposed) return;
        state.connected = false;
        notifyListeners();
      },
      onError: (Object err) {
        if (_disposed) return;
        state.connected = false;
        state.lastError = err.toString();
        if (!completer.isCompleted) completer.completeError(err);
        notifyListeners();
      },
    );

    return completer.future.timeout(const Duration(seconds: 6));
  }

  Future<void> _flushOutboxSafe(String envId) async {
    try {
      await flushOutboxForPeer(envId);
    } catch (_) {
      // Keep remaining outbox entries persisted for retry
    }
  }

  void _applySnapshot(
    ConnectedPeerState state,
    Map<String, dynamic>? snap, {
    Map<String, dynamic>? topLevelMsg,
  }) {
    if (snap == null) return;
    final hostLabel = (snap['hostLabel'] ?? state.peer.hostLabel).toString();
    final rawSess = snap['sessions'] as List<dynamic>? ?? const [];
    final rawAsks = snap['asks'] as List<dynamic>? ?? const [];
    state.sessions = rawSess
        .map((e) => UnifiedSessionModel.fromJson(Map<String, dynamic>.from(e as Map)))
        .toList();
    state.asks = rawAsks
        .map((e) => ApprovalAskModel.fromJson(Map<String, dynamic>.from(e as Map), fallbackHost: hostLabel))
        .toList();

    final role = (snap['authorityRole'] ?? topLevelMsg?['authorityRole'])?.toString();
    if (role != null && role.isNotEmpty) {
      state.authorityRole = role;
    }

    final rawQuotas = snap['quotas'];
    if (rawQuotas is Map) {
      state.quotas = Map<String, dynamic>.from(rawQuotas);
    }

    final nextEpoch = (snap['epoch'] as num?)?.toInt() ?? (topLevelMsg?['epoch'] as num?)?.toInt();
    final nextSeq = (snap['seq'] as num?)?.toInt() ?? (topLevelMsg?['seq'] as num?)?.toInt();
    if (nextEpoch != null || nextSeq != null) {
      state.epoch = nextEpoch ?? state.epoch;
      state.seq = nextSeq ?? state.seq;
      _syncState[state.peer.environmentId] = SyncCursor(epoch: state.epoch, seq: state.seq);
      _store.saveSyncStateSync(_syncState);
    }

    notifyListeners();
  }

  Future<OutboxItem> enqueueOfflineAction({
    required String targetEnvId,
    required String kind,
    int? fenceToken,
    String? idempotencyKey,
    required Map<String, dynamic> payload,
  }) async {
    final item = OutboxItem(
      id: _nextUniqueId('obx'),
      targetEnvId: targetEnvId,
      kind: kind,
      fenceToken: fenceToken,
      idempotencyKey: idempotencyKey ?? _nextUniqueId('idem'),
      payload: Map<String, dynamic>.from(payload),
      createdAt: DateTime.now().millisecondsSinceEpoch,
      attempts: 0,
    );
    _outbox.add(item);
    await _store.saveOutbox(_outbox);
    notifyListeners();
    return item;
  }

  Future<void> removeOutboxItem(String id) async {
    _outbox.removeWhere((item) => item.id == id);
    await _store.saveOutbox(_outbox);
    notifyListeners();
  }

  Future<void> flushOutboxForPeer(String envId) async {
    if (_flushingPeers.contains(envId)) return;
    _flushingPeers.add(envId);
    try {
      await ensureIdentity();
      final pending = _outbox.where((i) => i.targetEnvId == envId).toList(growable: false);
      for (final item in pending) {
        final ws = _sockets[envId];
        final peer = _peers[envId];
        if (ws == null || !(peer?.connected ?? false)) {
          break;
        }
        final idx = _outbox.indexWhere((e) => e.id == item.id);
        if (idx < 0) continue;
        final updatedAttempt = _outbox[idx].copyWith(attempts: _outbox[idx].attempts + 1);
        _outbox[idx] = updatedAttempt;
        await _store.saveOutbox(_outbox);

        try {
          Map<String, dynamic> res;
          if (item.kind == 'decide') {
            res = await _sendDecideOverWs(
              ws: ws,
              askId: (item.payload['askId'] ?? '').toString(),
              fenceToken: (item.payload['fenceToken'] as num?)?.toInt() ?? item.fenceToken ?? 0,
              action: (item.payload['action'] ?? 'deny').toString(),
              channel: (item.payload['channel'] ?? 'mobile').toString(),
              answerText: item.payload['answerText']?.toString(),
              biometricVerified: item.payload['biometricVerified'] == true,
              idempotencyKey: item.idempotencyKey,
            );
          } else if (item.kind == 'prompt') {
            res = await _sendPromptOverWs(
              ws: ws,
              sessionId: (item.payload['sessionId'] ?? '').toString(),
              text: (item.payload['text'] ?? '').toString(),
              idempotencyKey: item.idempotencyKey,
            );
          } else {
            await removeOutboxItem(item.id);
            continue;
          }

          final status = (res['status'] as num?)?.toInt();
          final code = res['code']?.toString();
          if (res['ok'] == true || status == 409 || code == 'FENCE_CONFLICT') {
            await removeOutboxItem(item.id);
          } else {
            final curIdx = _outbox.indexWhere((e) => e.id == item.id);
            if (curIdx >= 0) {
              _outbox[curIdx] = _outbox[curIdx].copyWith(
                lastError: (res['error'] ?? code ?? 'Dispatch failed').toString(),
              );
              await _store.saveOutbox(_outbox);
              notifyListeners();
            }
          }
        } catch (e) {
          final curIdx = _outbox.indexWhere((e2) => e2.id == item.id);
          if (curIdx >= 0) {
            _outbox[curIdx] = _outbox[curIdx].copyWith(lastError: e.toString());
            await _store.saveOutbox(_outbox);
            notifyListeners();
          }
        }
      }
    } finally {
      _flushingPeers.remove(envId);
    }
  }

  Future<Map<String, dynamic>> _sendDecideOverWs({
    required WebSocket ws,
    required String askId,
    required int fenceToken,
    required String action,
    required String channel,
    String? answerText,
    bool biometricVerified = false,
    String? idempotencyKey,
  }) async {
    final reqId = _nextUniqueId('mob');
    final actionPascal = switch (action) {
      'allow-once' => 'AllowOnce',
      'allow-always' => 'AllowAlways',
      'deny' => 'Deny',
      _ => 'Answer',
    };
    final signPayload = utf8.encode('$reqId:$askId:$fenceToken:$actionPascal');
    final sig = await _ed25519.sign(signPayload, keyPair: _keyPair!);
    final waiter = Completer<Map<String, dynamic>>();
    _pendingDecides[reqId] = waiter;

    ws.add(jsonEncode({
      'type': 'decide-ask',
      'requestId': reqId,
      'askId': askId,
      'fenceToken': fenceToken,
      'action': action,
      'channel': channel,
      if (answerText != null) 'answerText': answerText,
      'biometricVerified': biometricVerified,
      if (idempotencyKey != null) 'idempotencyKey': idempotencyKey,
      'signerEnvId': mobileEnvId,
      'signatureB64': base64Encode(sig.bytes),
    }));
    return waiter.future.timeout(const Duration(seconds: 6));
  }

  Future<Map<String, dynamic>> _sendPromptOverWs({
    required WebSocket ws,
    required String sessionId,
    required String text,
    String? idempotencyKey,
  }) async {
    final reqId = _nextUniqueId('pmt');
    final signPayload = utf8.encode('$reqId:$sessionId:$text');
    final sig = await _ed25519.sign(signPayload, keyPair: _keyPair!);
    final waiter = Completer<Map<String, dynamic>>();
    _pendingPrompts[reqId] = waiter;

    ws.add(jsonEncode({
      'type': 'send-prompt',
      'requestId': reqId,
      'sessionId': sessionId,
      'text': text,
      if (idempotencyKey != null) 'idempotencyKey': idempotencyKey,
      'signerEnvId': mobileEnvId,
      'signatureB64': base64Encode(sig.bytes),
    }));
    return waiter.future.timeout(const Duration(seconds: 6));
  }

  Future<Map<String, dynamic>> decideRemoteAsk({
    required ApprovalAskModel ask,
    required String action,
    String channel = 'mobile',
    String? answerText,
    bool biometricVerified = false,
  }) async {
    if (channel == 'wearable' && action != 'deny' && ask.riskLevel.isHighRisk) {
      throw StateError('403 HIGH_RISK_CIRCUIT_BREAKER: high/critical ask blocked on wearable');
    }
    await ensureIdentity();
    final peer = _peers[ask.environmentId];
    final ws = _sockets[ask.environmentId];
    if (ws == null || !(peer?.connected ?? false)) {
      final item = await enqueueOfflineAction(
        targetEnvId: ask.environmentId,
        kind: 'decide',
        fenceToken: ask.fenceToken,
        payload: {
          'askId': ask.askId,
          'fenceToken': ask.fenceToken,
          'action': action,
          'channel': channel,
          if (answerText != null) 'answerText': answerText,
          'biometricVerified': biometricVerified,
        },
      );
      return {
        'ok': false,
        'queued': true,
        'offline': true,
        'outboxId': item.id,
      };
    }
    return _sendDecideOverWs(
      ws: ws,
      askId: ask.askId,
      fenceToken: ask.fenceToken,
      action: action,
      channel: channel,
      answerText: answerText,
      biometricVerified: biometricVerified,
    );
  }

  Future<Map<String, dynamic>> decideAsk({
    required ApprovalAskModel ask,
    required String action,
    String channel = 'mobile',
    String? answerText,
    bool biometricVerified = false,
  }) =>
      decideRemoteAsk(
        ask: ask,
        action: action,
        channel: channel,
        answerText: answerText,
        biometricVerified: biometricVerified,
      );

  Future<Map<String, dynamic>> sendSessionReply({
    required UnifiedSessionModel session,
    required String text,
  }) async {
    await ensureIdentity();
    final peer = _peers[session.environmentId];
    final ws = _sockets[session.environmentId];
    if (ws == null || !(peer?.connected ?? false)) {
      final item = await enqueueOfflineAction(
        targetEnvId: session.environmentId,
        kind: 'prompt',
        payload: {
          'sessionId': session.id,
          'text': text,
        },
      );
      return {
        'ok': false,
        'queued': true,
        'offline': true,
        'state': 'queued-offline',
        'reason': 'offline-outbox',
        'outboxId': item.id,
      };
    }
    return _sendPromptOverWs(ws: ws, sessionId: session.id, text: text);
  }

  Future<Map<String, dynamic>> sendPrompt({
    required UnifiedSessionModel session,
    required String text,
  }) =>
      sendSessionReply(session: session, text: text);

  String buildPtySpawnSignPayload(String requestId, String cwd, int cols, int rows) =>
      '$requestId:$cwd:$cols:$rows';

  String buildDeviceTaskSignPayload(
    String requestId,
    String action,
    String paramsJson,
    String summary,
  ) =>
      '$requestId:$action:$paramsJson:$summary';

  /// Verifies Ed25519 signature of an inbound PC `device-task-dispatch` frame and enqueues it
  /// for explicit user SafetyGate consent before any Android action is executed.
  Future<void> handleInboundDeviceTaskFrame({
    required PairingPayloadModel peer,
    required WebSocket ws,
    required Map<String, dynamic> msg,
  }) async {
    final requestId = msg['requestId']?.toString() ?? '';
    final action = msg['action']?.toString().trim().toLowerCase() ?? '';
    final paramsJson = msg['paramsJson']?.toString() ?? '{}';
    final summary = msg['summary']?.toString() ?? '';
    final signerEnvId = msg['signerEnvId']?.toString() ?? '';
    final signatureB64 = msg['signatureB64']?.toString() ?? '';

    void sendError(String status, String code, String error) {
      ws.add(jsonEncode({
        'type': 'device-task-result',
        'requestId': requestId,
        'ok': false,
        'status': status,
        'code': code,
        'error': error,
      }));
    }

    if (requestId.isEmpty || action.isEmpty) {
      sendError('failed', 'INVALID_DEVICE_TASK', 'Missing requestId or action');
      return;
    }
    if (signerEnvId != peer.environmentId) {
      sendError('denied', 'INVALID_PEER_SIGNATURE', 'Signer environmentId mismatch');
      return;
    }

    final pubBytes = _fromHex(peer.publicKeyHex);
    if (pubBytes == null) {
      sendError('denied', 'INVALID_PEER_SIGNATURE', 'Invalid paired peer Ed25519 public key');
      return;
    }

    var sigOk = false;
    try {
      final sigBytes = base64Decode(signatureB64);
      final signPayload = utf8.encode(
        buildDeviceTaskSignPayload(requestId, action, paramsJson, summary),
      );
      sigOk = await _ed25519.verify(
        signPayload,
        signature: Signature(
          sigBytes,
          publicKey: SimplePublicKey(pubBytes, type: KeyPairType.ed25519),
        ),
      );
    } catch (_) {
      sigOk = false;
    }

    if (!sigOk) {
      sendError('denied', 'INVALID_PEER_SIGNATURE', 'Ed25519 signature verification failed');
      return;
    }

    Map<String, dynamic> parsedParams = const {};
    try {
      final decoded = jsonDecode(paramsJson);
      if (decoded is Map) {
        parsedParams = Map<String, dynamic>.from(decoded);
      }
    } catch (_) {
      parsedParams = const {};
    }

    _pendingDeviceTasks.removeWhere((t) => t.requestId == requestId);
    _deviceTaskReplySockets[requestId] = ws;
    _pendingDeviceTasks.insert(
      0,
      InboundDeviceTask(
        requestId: requestId,
        fromEnvId: peer.environmentId,
        fromHostLabel: peer.hostLabel,
        action: action,
        params: parsedParams,
        summary: summary.isNotEmpty ? summary : 'Remote task `$action` from ${peer.hostLabel}',
        receivedAt: DateTime.now().millisecondsSinceEpoch,
        signatureVerified: true,
        status: 'pending_consent',
      ),
    );
    notifyListeners();
  }

  /// Resolves an inbound PC device task after explicit user decision on the phone SafetyGate UI,
  /// executing via [CompanionBridge] only on approval and returning `device-task-result` over WSS.
  Future<Map<String, dynamic>> resolveInboundDeviceTask({
    required String requestId,
    required bool approve,
    String? reason,
  }) async {
    final idx = _pendingDeviceTasks.indexWhere((t) => t.requestId == requestId);
    if (idx < 0) {
      return const {'ok': false, 'code': 'TASK_NOT_FOUND', 'error': 'Inbound task not found'};
    }
    final task = _pendingDeviceTasks[idx];
    final ws = _deviceTaskReplySockets.remove(requestId) ?? _sockets[task.fromEnvId];

    Map<String, dynamic> wireResult;
    if (!approve) {
      task.status = 'denied';
      _pendingDeviceTasks.removeAt(idx);
      wireResult = {
        'type': 'device-task-result',
        'requestId': task.requestId,
        'ok': false,
        'status': 'denied',
        'code': 'USER_DENIED',
        'error': reason ?? 'Denied by user on Android Companion SafetyGate',
      };
      ws?.add(jsonEncode(wireResult));
      notifyListeners();
      return wireResult;
    }

    task.status = 'running';
    notifyListeners();

    Map<String, dynamic> nativeRes;
    try {
      switch (task.action) {
        case 'capture_ui_tree':
          nativeRes = await _companionBridge.captureUiTree(
            maxNodes: (task.params['maxNodes'] as num?)?.toInt() ?? 60,
            maxDepth: (task.params['maxDepth'] as num?)?.toInt() ?? 8,
          );
          break;
        case 'list_apps':
          final apps = await _companionBridge.listInstalledApps(
            query: task.params['query']?.toString(),
            limit: (task.params['limit'] as num?)?.toInt() ?? 60,
          );
          nativeRes = {
            'ok': true,
            'code': 'OK',
            'apps': apps
                .map((a) => {
                      'packageName': a.packageName,
                      'label': a.label,
                      'sensitiveBlocked': a.sensitiveBlocked,
                    })
                .toList(),
          };
          break;
        case 'get_notifications':
          final notes = await _companionBridge.getNotifications(
            limit: (task.params['limit'] as num?)?.toInt() ?? 20,
          );
          nativeRes = {
            'ok': true,
            'code': 'OK',
            'notifications': notes
                .map((n) => {
                      'id': n.id,
                      'packageName': n.packageName,
                      'title': n.title,
                      'text': n.text,
                      'postedAt': n.postedAt,
                    })
                .toList(),
          };
          break;
        case 'launch_app':
          nativeRes = await _companionBridge.launchApp(
            task.params['packageName']?.toString() ?? '',
            confirmed: true,
          );
          break;
        case 'open_deeplink':
          nativeRes = await _companionBridge.openDeepLink(
            task.params['uri']?.toString() ?? '',
            confirmed: true,
          );
          break;
        case 'execute_action':
          final subAction = task.params['action']?.toString() ?? '';
          final subParams = task.params['params'] is Map
              ? Map<String, dynamic>.from(task.params['params'] as Map)
              : Map<String, dynamic>.from(task.params);
          nativeRes = await _companionBridge.executeAction(
            action: subAction,
            params: subParams,
            confirmed: true,
          );
          break;
        case 'read_clipboard':
          nativeRes = await _companionBridge.readClipboard();
          break;
        case 'write_clipboard':
          nativeRes = await _companionBridge.writeClipboard(
            task.params['text']?.toString() ?? '',
            confirmed: true,
          );
          break;
        default:
          nativeRes = {
            'ok': false,
            'code': 'UNSUPPORTED_ACTION',
            'message': 'Unsupported Companion action `${task.action}`',
          };
      }
    } catch (e) {
      nativeRes = {'ok': false, 'code': 'EXECUTION_ERROR', 'message': e.toString()};
    }

    final ok = nativeRes['ok'] == true;
    final code = nativeRes['code']?.toString() ?? (ok ? 'OK' : 'EXECUTION_FAILED');
    final deniedByGate = !ok &&
        (code == 'SENSITIVE_PACKAGE_BLOCKED' ||
            code == 'SENSITIVE_TEXT_BLOCKED' ||
            code == 'EMERGENCY_STOP_ACTIVE' ||
            code == 'AUTOMATION_DISABLED');
    final finalStatus = ok ? 'completed' : (deniedByGate ? 'denied' : 'failed');

    task.status = finalStatus;
    _pendingDeviceTasks.removeWhere((t) => t.requestId == task.requestId);

    wireResult = {
      'type': 'device-task-result',
      'requestId': task.requestId,
      'ok': ok,
      'status': finalStatus,
      'code': code,
      if (ok) 'result': nativeRes,
      if (!ok) 'error': nativeRes['message']?.toString() ?? nativeRes['error']?.toString() ?? code,
    };
    ws?.add(jsonEncode(wireResult));
    notifyListeners();
    return wireResult;
  }

  Future<Map<String, dynamic>> spawnRemotePty({
    required String environmentId,
    required String cwd,
    int cols = 96,
    int rows = 24,
  }) async {
    await ensureIdentity();
    final ws = _sockets[environmentId];
    if (ws == null) {
      throw StateError('Peer $environmentId is not connected');
    }
    final reqId = _nextUniqueId('pty');
    final signPayload = utf8.encode(buildPtySpawnSignPayload(reqId, cwd, cols, rows));
    final sig = await _ed25519.sign(signPayload, keyPair: _keyPair!);
    final waiter = Completer<Map<String, dynamic>>();
    _pendingPtySpawns[reqId] = waiter;

    ws.add(jsonEncode({
      'type': 'pty-spawn',
      'requestId': reqId,
      'cwd': cwd,
      'cols': cols,
      'rows': rows,
      'signerEnvId': mobileEnvId,
      'signatureB64': base64Encode(sig.bytes),
    }));
    return waiter.future.timeout(const Duration(seconds: 6));
  }

  void sendPtyInput({
    required String environmentId,
    required String ptyId,
    required String data,
  }) {
    final ws = _sockets[environmentId];
    if (ws == null) return;
    ws.add(jsonEncode({
      'type': 'pty-input',
      'ptyId': ptyId,
      'dataB64': base64Encode(utf8.encode(data)),
    }));
  }

  void resizePty({
    required String environmentId,
    required String ptyId,
    required int cols,
    required int rows,
  }) {
    final ws = _sockets[environmentId];
    if (ws == null) return;
    ws.add(jsonEncode({
      'type': 'pty-resize',
      'ptyId': ptyId,
      'cols': cols,
      'rows': rows,
    }));
  }

  void killRemotePty({
    required String environmentId,
    required String ptyId,
  }) {
    final ws = _sockets[environmentId];
    if (ws == null) return;
    ws.add(jsonEncode({
      'type': 'pty-kill',
      'ptyId': ptyId,
    }));
  }

  @override
  void dispose() {
    _disposed = true;
    for (final sub in _socketSubs.values) {
      sub.cancel();
    }
    _socketSubs.clear();
    for (final ws in _sockets.values) {
      ws.close();
    }
    _sockets.clear();
    _ptyOutputs.close();
    super.dispose();
  }
}
