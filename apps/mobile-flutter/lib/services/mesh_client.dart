import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';
import 'package:cryptography/cryptography.dart';
import 'package:flutter/foundation.dart';

import '../models/contracts.dart';

class ConnectedPeerState {
  final PairingPayloadModel peer;
  bool connected;
  int? latencyMs;
  List<UnifiedSessionModel> sessions;
  List<ApprovalAskModel> asks;
  String? lastError;

  ConnectedPeerState({
    required this.peer,
    this.connected = false,
    this.latencyMs,
    this.sessions = const [],
    this.asks = const [],
    this.lastError,
  });
}

class MeshClient extends ChangeNotifier {
  static final _ed25519 = Ed25519();

  final String mobileEnvId;
  SimpleKeyPair? _keyPair;
  String _publicKeyHex = '';

  final Map<String, ConnectedPeerState> _peers = {};
  final Map<String, WebSocket> _sockets = {};
  final Map<String, Completer<Map<String, dynamic>>> _pendingDecides = {};
  final Map<String, Completer<Map<String, dynamic>>> _pendingPrompts = {};
  final Map<String, Completer<Map<String, dynamic>>> _pendingPtySpawns = {};
  final StreamController<Map<String, dynamic>> _ptyOutputs =
      StreamController<Map<String, dynamic>>.broadcast();

  Stream<Map<String, dynamic>> get ptyOutputs => _ptyOutputs.stream;

  MeshClient({this.mobileEnvId = 'env_mobile_flutter'});

  List<ConnectedPeerState> get peers => _peers.values.toList(growable: false);

  List<UnifiedSessionModel> get allSessions =>
      _peers.values.expand((p) => p.sessions).toList(growable: false);

  List<ApprovalAskModel> get allAsks =>
      _peers.values.expand((p) => p.asks).toList(growable: false);

  Future<void> ensureIdentity() async {
    if (_keyPair != null) return;
    final kp = await _ed25519.newKeyPair();
    final pub = await kp.extractPublicKey();
    _keyPair = kp;
    _publicKeyHex = pub.bytes.map((b) => b.toRadixString(16).padLeft(2, '0')).join();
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
    if (payload.environmentId == mobileEnvId || payload.publicKeyHex == _publicKeyHex) {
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
    final peerState = ConnectedPeerState(peer: payload);
    _peers[payload.environmentId] = peerState;
    notifyListeners();

    String? lastErr;
    for (final route in payload.routes) {
      try {
        await _connectSingleRoute(payload, route.url, peerState);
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
    // Force every server certificate (even CA-signed) through explicit TOFU SHA-256 leaf pinning
    final httpClient = HttpClient(context: SecurityContext(withTrustedRoots: false))
      ..connectionTimeout = const Duration(seconds: 5)
      ..badCertificateCallback = (X509Certificate cert, String host, int port) {
        final actualPin = sha256.convert(cert.der).toString().toLowerCase();
        return actualPin == expectedPin;
      };

    final ws = await WebSocket.connect(wssUrl, customClient: httpClient);
    _sockets[payload.environmentId] = ws;

    final completer = Completer<void>();
    ws.listen(
      (dynamic raw) async {
        final msg = jsonDecode(raw as String) as Map<String, dynamic>;
        final type = msg['type']?.toString();
        if (type == 'challenge') {
          if (msg['serverEnvId'] != payload.environmentId || msg['serverPubHex'] != payload.publicKeyHex) {
            ws.close();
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
          _applySnapshot(state, msg['snapshot'] as Map<String, dynamic>?);
          if (!completer.isCompleted) completer.complete();
        } else if (type == 'auth-error') {
          if (!completer.isCompleted) {
            completer.completeError(StateError('${msg['code']}: ${msg['message']}'));
          }
        } else if (type == 'snapshot-sync') {
          _applySnapshot(state, msg['snapshot'] as Map<String, dynamic>?);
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
        }
      },
      onDone: () {
        state.connected = false;
        _sockets.remove(payload.environmentId);
        notifyListeners();
      },
      onError: (Object err) {
        state.connected = false;
        state.lastError = err.toString();
        if (!completer.isCompleted) completer.completeError(err);
        notifyListeners();
      },
    );

    return completer.future.timeout(const Duration(seconds: 6));
  }

  void _applySnapshot(ConnectedPeerState state, Map<String, dynamic>? snap) {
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
    notifyListeners();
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
    final ws = _sockets[ask.environmentId];
    if (ws == null) {
      throw StateError('Peer ${ask.environmentId} is not connected');
    }
    final reqId = 'mob_${DateTime.now().microsecondsSinceEpoch}';
    final actionPascal = switch (action) {
      'allow-once' => 'AllowOnce',
      'allow-always' => 'AllowAlways',
      'deny' => 'Deny',
      _ => 'Answer',
    };
    final signPayload = utf8.encode('$reqId:${ask.askId}:${ask.fenceToken}:$actionPascal');
    final sig = await _ed25519.sign(signPayload, keyPair: _keyPair!);
    final waiter = Completer<Map<String, dynamic>>();
    _pendingDecides[reqId] = waiter;

    ws.add(jsonEncode({
      'type': 'decide-ask',
      'requestId': reqId,
      'askId': ask.askId,
      'fenceToken': ask.fenceToken,
      'action': action,
      'channel': channel,
      if (answerText != null) 'answerText': answerText,
      'biometricVerified': biometricVerified,
      'signerEnvId': mobileEnvId,
      'signatureB64': base64Encode(sig.bytes),
    }));
    return waiter.future.timeout(const Duration(seconds: 6));
  }

  Future<Map<String, dynamic>> sendSessionReply({
    required UnifiedSessionModel session,
    required String text,
  }) async {
    await ensureIdentity();
    final ws = _sockets[session.environmentId];
    if (ws == null) {
      throw StateError('Peer ${session.environmentId} is not connected');
    }
    final reqId = 'pmt_${DateTime.now().microsecondsSinceEpoch}';
    final signPayload = utf8.encode('$reqId:${session.id}:$text');
    final sig = await _ed25519.sign(signPayload, keyPair: _keyPair!);
    final waiter = Completer<Map<String, dynamic>>();
    _pendingPrompts[reqId] = waiter;

    ws.add(jsonEncode({
      'type': 'send-prompt',
      'requestId': reqId,
      'sessionId': session.id,
      'text': text,
      'signerEnvId': mobileEnvId,
      'signatureB64': base64Encode(sig.bytes),
    }));
    return waiter.future.timeout(const Duration(seconds: 6));
  }

  String buildPtySpawnSignPayload(String requestId, String cwd, int cols, int rows) =>
      '$requestId:$cwd:$cols:$rows';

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
    final reqId = 'pty_${DateTime.now().microsecondsSinceEpoch}';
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
    for (final ws in _sockets.values) {
      ws.close();
    }
    _ptyOutputs.close();
    super.dispose();
  }
}
