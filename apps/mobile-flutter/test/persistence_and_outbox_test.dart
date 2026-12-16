import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:magpie_deck_mobile/l10n/strings.dart';
import 'package:magpie_deck_mobile/models/contracts.dart';
import 'package:magpie_deck_mobile/screens/cockpit_screen.dart';
import 'package:magpie_deck_mobile/screens/pairing_wearable_screen.dart';
import 'package:magpie_deck_mobile/services/local_store.dart';
import 'package:magpie_deck_mobile/services/mesh_client.dart';
import 'package:magpie_deck_mobile/services/native_bridge.dart';

String _makePairingUri({
  required String envId,
  required String hostLabel,
  String pubHex = 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
  String tlsPin = 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',
  String url = 'wss://100.64.0.10:3479/mesh/v1',
}) {
  final payload = {
    'environmentId': envId,
    'hostLabel': hostLabel,
    'publicKeyHex': pubHex,
    'tlsPinSha256': tlsPin,
    'routes': [
      {'type': 'tailscale', 'url': url},
    ],
    'oneTimeSecret': 'sec_test_123',
    'expiresAt': 9999999999999,
  };
  final b64 = base64Url.encode(utf8.encode(jsonEncode(payload))).replaceAll('=', '');
  return 'magpie-deck://pair#pair=$b64';
}

void main() {
  test('cold-restart persistence preserves Ed25519 identity, paired peers, and unpair removal', () async {
    final tmpDir = await Directory.systemTemp.createTemp('magpie_persist_test_');
    try {
      final store1 = MobileLocalStore(baseDir: tmpDir);
      final mesh1 = MeshClient(
        store: store1,
        wsConnector: (url, pin) => Future<WebSocket>.error(const SocketException('offline')),
      );
      await mesh1.ensureIdentity();
      final pub1 = mesh1.publicKeyHex;
      expect(pub1.length, 64);

      final uri = _makePairingUri(envId: 'env_pc_4090', hostLabel: 'Workstation-4090');
      // pairAndConnect persists the peer even when remote route is unreachable
      await expectLater(
        () => mesh1.pairAndConnect(uri),
        throwsA(isA<StateError>()),
      );
      expect(mesh1.peers.length, 1);

      // Simulate cold restart with brand new MeshClient on the same directory
      final store2 = MobileLocalStore(baseDir: tmpDir);
      final mesh2 = MeshClient(store: store2);
      await mesh2.ensureIdentity();
      await mesh2.restorePersistedState();

      expect(mesh2.publicKeyHex, pub1);
      expect(mesh2.peers.length, 1);
      expect(mesh2.peers.first.peer.environmentId, 'env_pc_4090');
      expect(mesh2.peers.first.peer.hostLabel, 'Workstation-4090');
      expect(mesh2.peers.first.authorityRole, 'execution-host');

      // Unpair persists removal across restart
      await mesh2.unpairPeer('env_pc_4090');
      final mesh3 = MeshClient(store: MobileLocalStore(baseDir: tmpDir));
      await mesh3.restorePersistedState();
      expect(mesh3.peers, isEmpty);

      mesh1.dispose();
      mesh2.dispose();
      mesh3.dispose();
    } finally {
      if (tmpDir.existsSync()) {
        tmpDir.deleteSync(recursive: true);
      }
    }
  });

  test('offline outbox persists across restart, sends request-sync, and removes 409 FENCE_CONFLICT safely',
      () async {
    final tmpDir = await Directory.systemTemp.createTemp('magpie_outbox_test_');
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final receivedTypes = <String>[];
    final syncPayloadCompleter = Completer<Map<String, dynamic>>();
    final decideCompleter = Completer<Map<String, dynamic>>();

    const remoteEnvId = 'env_pc_host';
    const remotePubHex = 'cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc';

    final serverSub = server.listen((HttpRequest req) async {
      final ws = await WebSocketTransformer.upgrade(req);
      ws.add(jsonEncode({
        'type': 'challenge',
        'nonceB64': base64Encode([1, 2, 3, 4]),
        'serverEnvId': remoteEnvId,
        'serverPubHex': remotePubHex,
        'hostLabel': 'Home-4090',
      }));
      ws.listen((dynamic raw) {
        final msg = jsonDecode(raw as String) as Map<String, dynamic>;
        final type = msg['type']?.toString() ?? '';
        receivedTypes.add(type);
        if (type == 'auth') {
          ws.add(jsonEncode({
            'type': 'auth-ok',
            'serverEnvId': remoteEnvId,
            'hostLabel': 'Home-4090',
            'trustedPeers': [],
            'snapshot': {
              'environmentId': remoteEnvId,
              'hostLabel': 'Home-4090',
              'authorityRole': 'execution-host',
              'epoch': 4,
              'seq': 19,
              'at': 1700000000,
              'sessions': [],
              'asks': [],
              'quotas': {
                'claude': {'remainingPct': 64},
              },
            },
          }));
        } else if (type == 'request-sync') {
          if (!syncPayloadCompleter.isCompleted) {
            syncPayloadCompleter.complete(msg);
          }
        } else if (type == 'decide-ask') {
          if (!decideCompleter.isCompleted) {
            decideCompleter.complete(msg);
          }
          ws.add(jsonEncode({
            'type': 'decide-ask-result',
            'requestId': msg['requestId'],
            'ok': false,
            'status': 409,
            'code': 'FENCE_CONFLICT',
            'error': 'stale fence token',
          }));
        }
      });
    });

    try {
      final store1 = MobileLocalStore(baseDir: tmpDir);
      await store1.saveSyncState({
        remoteEnvId: const SyncCursor(epoch: 3, seq: 11),
      });

      final mesh1 = MeshClient(store: store1);
      await mesh1.ensureIdentity();

      // Queue offline decide when peer is disconnected
      final ask = ApprovalAskModel(
        askId: 'ask_stale_1',
        sessionId: 'sess_1',
        environmentId: remoteEnvId,
        hostLabel: 'Home-4090',
        fenceToken: 5,
        toolName: 'Bash',
        summary: 'ls -la',
        rawArgs: 'ls -la',
        riskLevel: RiskLevel.low,
      );
      final queuedRes = await mesh1.decideRemoteAsk(ask: ask, action: 'allow-once');
      expect(queuedRes['queued'], isTrue);
      expect(mesh1.outbox.length, 1);

      // Cold restart MeshClient #2 with real loopback WS connector
      final mesh2 = MeshClient(
        store: MobileLocalStore(baseDir: tmpDir),
        wsConnector: (url, pin) => WebSocket.connect('ws://127.0.0.1:${server.port}/mesh/v1'),
      );
      await mesh2.restorePersistedState();
      expect(mesh2.outbox.length, 1);
      expect(mesh2.outbox.first.fenceToken, 5);

      final uri = _makePairingUri(
        envId: remoteEnvId,
        hostLabel: 'Home-4090',
        pubHex: remotePubHex,
      );
      await mesh2.pairAndConnect(uri);

      final syncMsg = await syncPayloadCompleter.future.timeout(const Duration(seconds: 3));
      expect(syncMsg['lastEpoch'], 3);
      expect(syncMsg['lastSeq'], 11);

      final decideMsg = await decideCompleter.future.timeout(const Duration(seconds: 3));
      expect(decideMsg['askId'], 'ask_stale_1');
      expect(decideMsg['fenceToken'], 5);

      // Wait briefly for flushOutboxForPeer to process 409 FENCE_CONFLICT and persist removal
      for (var i = 0; i < 20 && mesh2.outbox.isNotEmpty; i++) {
        await Future<void>.delayed(const Duration(milliseconds: 25));
      }
      expect(mesh2.outbox, isEmpty);
      expect(await MobileLocalStore(baseDir: tmpDir).loadOutbox(), isEmpty);
      expect(mesh2.peers.first.quotas['claude']['remainingPct'], 64);
      expect(mesh2.syncState[remoteEnvId]?.epoch, 4);
      expect(mesh2.syncState[remoteEnvId]?.seq, 19);

      mesh1.dispose();
      mesh2.dispose();
    } finally {
      await serverSub.cancel();
      await server.close(force: true);
      if (tmpDir.existsSync()) {
        tmpDir.deleteSync(recursive: true);
      }
    }
  });

  testWidgets('CockpitScreen renders Execution Host badge, quota pills, and Outbox banner with Discard',
      (WidgetTester tester) async {
    late Directory tmpDir;
    late MeshClient mesh;
    await tester.runAsync(() async {
      tmpDir = await Directory.systemTemp.createTemp('magpie_widget_test_');
      final store = MobileLocalStore(baseDir: tmpDir);
      final payload = PairingPayloadModel.fromJson({
        'environmentId': 'env_pc_ui',
        'hostLabel': 'Studio-4090',
        'publicKeyHex': 'a' * 64,
        'tlsPinSha256': 'b' * 64,
        'routes': [
          {'type': 'tailscale', 'url': 'wss://100.64.0.10:3479/mesh/v1'},
        ],
        'oneTimeSecret': 'sec',
        'expiresAt': 9999999999999,
      });
      await store.savePeers([payload]);

      mesh = MeshClient(store: store);
      await mesh.restorePersistedState();
      mesh.peers.first.quotas = {
        'codex': {'remainingPct': 82},
      };
      await mesh.enqueueOfflineAction(
        targetEnvId: 'env_pc_ui',
        kind: 'prompt',
        payload: {'sessionId': 's1', 'text': 'status check'},
      );
    });

    try {
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: AnimatedBuilder(
              animation: mesh,
              builder: (context, _) => CockpitScreen(mesh: mesh, l10n: const L10n(false)),
            ),
          ),
        ),
      );
      await tester.pump();

      expect(find.text('Execution Host'), findsOneWidget);
      expect(find.text('codex: 82%'), findsOneWidget);
      expect(find.textContaining('Offline Outbox'), findsOneWidget);
      expect(find.text('Retry'), findsOneWidget);
      expect(find.text('Discard'), findsOneWidget);

      await tester.tap(find.text('Discard'));
      await tester.pump();
      expect(mesh.outbox, isEmpty);

      mesh.dispose();
    } finally {
      if (tmpDir.existsSync()) {
        tmpDir.deleteSync(recursive: true);
      }
    }
  });

  testWidgets('PairingWearableScreen labels Tier-1 RemoteInput Ready vs Tier-2 bridge status',
      (WidgetTester tester) async {
    late Directory tmpDir;
    await tester.runAsync(() async {
      tmpDir = await Directory.systemTemp.createTemp('magpie_wear_widget_');
    });
    try {
      final mesh = MeshClient(store: MobileLocalStore(baseDir: tmpDir));
      final bridge = NativeBridge();

      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: PairingWearableScreen(
              mesh: mesh,
              bridge: bridge,
              l10n: const L10n(false),
            ),
          ),
        ),
      );
      await tester.pump();

      expect(find.textContaining('Tier-1 Quick Reply (RemoteInput)'), findsOneWidget);
      expect(find.textContaining('Xiaomi / Huawei / OPPO / vivo / Samsung / Garmin'), findsOneWidget);
      expect(find.textContaining('Tier-2 Watch Native Bridge'), findsOneWidget);

      bridge.dispose();
      mesh.dispose();
    } finally {
      if (tmpDir.existsSync()) {
        tmpDir.deleteSync(recursive: true);
      }
    }
  });
}
