import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:cryptography/cryptography.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:magpie_deck_mobile/l10n/strings.dart';
import 'package:magpie_deck_mobile/models/contracts.dart';
import 'package:magpie_deck_mobile/screens/companion_screen.dart';
import 'package:magpie_deck_mobile/services/companion_bridge.dart';
import 'package:magpie_deck_mobile/services/mesh_client.dart';

class _FakeMeshSocket extends Stream<dynamic> implements WebSocket {
  final StreamController<dynamic> _inbound = StreamController<dynamic>.broadcast();
  final List<Map<String, dynamic>> sentMessages = [];

  @override
  void add(dynamic data) {
    if (data is String) {
      sentMessages.add(jsonDecode(data) as Map<String, dynamic>);
    }
  }

  @override
  StreamSubscription<dynamic> listen(
    void Function(dynamic event)? onData, {
    Function? onError,
    void Function()? onDone,
    bool? cancelOnError,
  }) =>
      _inbound.stream.listen(
        onData,
        onError: onError,
        onDone: onDone,
        cancelOnError: cancelOnError,
      );

  @override
  Future<dynamic> close([int? code, String? reason]) async {
    await _inbound.close();
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  const channel = MethodChannel('magpie.deck/companion');

  tearDown(() {
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, null);
  });

  test('CompanionBridge parses status, notifications, apps, and handles missing plugin honestly', () async {
    // 1. Without handler -> honest unsupported fallback
    const bridge = CompanionBridge();
    final unsupported = await bridge.getStatus();
    expect(unsupported.isAndroidSupported, isFalse);
    expect(unsupported.automationEnabled, isFalse);

    final treeFallback = await bridge.captureUiTree();
    expect(treeFallback['ok'], isFalse);
    expect(treeFallback['code'], 'PLATFORM_UNSUPPORTED');

    // 2. With mock Android native channel -> full roundtrip
    var emergencyStopped = false;
    var automationEnabled = false;
    var overlayRunning = false;

    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, (call) async {
      switch (call.method) {
        case 'getStatus':
          return {
            'platform': 'android',
            'accessibilityEnabled': true,
            'accessibilityConnected': true,
            'notificationListenerEnabled': true,
            'notificationListenerConnected': true,
            'notificationCaptureEnabled': true,
            'overlayPermissionGranted': true,
            'hudOverlayRunning': overlayRunning,
            'automationEnabled': automationEnabled,
            'emergencyStopActive': emergencyStopped,
            'foregroundPackage': 'com.example.notes',
            'auditCount': 2,
          };
        case 'setPolicy':
          final args = call.arguments as Map<Object?, Object?>;
          if (args['automationEnabled'] is bool) {
            automationEnabled = args['automationEnabled'] as bool;
          }
          return true;
        case 'triggerEmergencyStop':
          emergencyStopped = true;
          automationEnabled = false;
          return true;
        case 'setMobileHudOverlay':
          final args = call.arguments as Map<Object?, Object?>;
          overlayRunning = args['enabled'] == true;
          return {'ok': true, 'running': overlayRunning};
        case 'captureUiTree':
          return {
            'ok': true,
            'packageName': 'com.example.notes',
            'count': 12,
            'redactedPasswordFields': 1,
            'nodes': const [],
          };
        case 'getNotifications':
          return [
            {
              'id': 'n1',
              'packageName': 'com.example.chat',
              'title': 'Team Notice',
              'text': 'Your verification code is ••••••',
              'postedAt': 1700000000,
            }
          ];
        case 'getAuditLog':
          return [
            {
              'tsMs': 1700000000,
              'action': 'launch_app',
              'targetPackage': 'com.eg.android.AlipayGphone',
              'summary': 'Alipay',
              'verdict': 'denied',
              'riskLevel': 'critical',
              'code': 'SENSITIVE_PACKAGE_BLOCKED',
              'reason': 'Target package is protected by SafetyGate denylist',
            }
          ];
        default:
          return null;
      }
    });

    final status = await bridge.getStatus();
    expect(status.isAndroidSupported, isTrue);
    expect(status.accessibilityConnected, isTrue);
    expect(status.foregroundPackage, 'com.example.notes');

    await bridge.setPolicy(automationEnabled: true);
    expect((await bridge.getStatus()).automationEnabled, isTrue);

    final hudRes = await bridge.setMobileHudOverlay(enabled: true, busy: 2, asks: 1);
    expect(hudRes['ok'], isTrue);
    expect((await bridge.getStatus()).hudOverlayRunning, isTrue);

    final tree = await bridge.captureUiTree();
    expect(tree['ok'], isTrue);
    expect(tree['redactedPasswordFields'], 1);

    final notes = await bridge.getNotifications();
    expect(notes.length, 1);
    expect(notes.first.text, contains('••••••'));

    final audits = await bridge.getAuditLog();
    expect(audits.single.code, 'SENSITIVE_PACKAGE_BLOCKED');

    await bridge.triggerEmergencyStop();
    final afterStop = await bridge.getStatus();
    expect(afterStop.emergencyStopActive, isTrue);
    expect(afterStop.automationEnabled, isFalse);
  });

  testWidgets('CompanionScreen renders Mobile HUD bar and triggers emergency stop', (tester) async {
    var stopCalls = 0;
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, (call) async {
      switch (call.method) {
        case 'getStatus':
          return {
            'platform': 'android',
            'accessibilityEnabled': true,
            'accessibilityConnected': true,
            'notificationListenerEnabled': false,
            'notificationListenerConnected': false,
            'notificationCaptureEnabled': false,
            'overlayPermissionGranted': false,
            'hudOverlayRunning': false,
            'automationEnabled': false,
            'emergencyStopActive': stopCalls > 0,
            'auditCount': stopCalls,
          };
        case 'triggerEmergencyStop':
          stopCalls += 1;
          return true;
        case 'getNotifications':
        case 'getAuditLog':
          return const [];
        default:
          return null;
      }
    });

    final mesh = MeshClient();
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: CompanionScreen(
            mesh: mesh,
            companion: const CompanionBridge(),
            l10n: const L10n(true),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    expect(find.textContaining('Mobile HUD ·'), findsOneWidget);
    expect(find.text('急停'), findsOneWidget);

    await tester.tap(find.text('急停'));
    await tester.pumpAndSettle();

    expect(stopCalls, 1);
    expect(find.textContaining('急停锁定中'), findsOneWidget);
    mesh.dispose();
  });

  test('MeshClient verifies Ed25519 signature on inbound PC device tasks, enforces explicit consent, and returns results over WSS', () async {
    final ed = Ed25519();
    final pcKp = await ed.newKeyPair();
    final pcPub = await pcKp.extractPublicKey();
    final pcPubHex = pcPub.bytes.map((b) => b.toRadixString(16).padLeft(2, '0')).join();

    final fakePeer = PairingPayloadModel(
      environmentId: 'env_pc_host',
      hostLabel: 'Workstation-PC',
      publicKeyHex: pcPubHex,
      tlsPinSha256: 'a' * 64,
      routes: const [MeshRouteModel(type: 'lan', url: 'wss://127.0.0.1:3479/mesh/v1')],
      oneTimeSecret: 'sec',
      expiresAt: 9999999999999,
    );

    final launchedPkgs = <String>[];
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, (call) async {
      switch (call.method) {
        case 'launchApp':
          final args = call.arguments as Map<Object?, Object?>;
          expect(args['confirmed'], isTrue);
          final pkg = args['packageName'].toString();
          launchedPkgs.add(pkg);
          return {'ok': true, 'code': 'OK', 'packageName': pkg};
        case 'captureUiTree':
          return {'ok': true, 'packageName': 'com.example.notes', 'count': 4, 'redactedPasswordFields': 1};
        default:
          return null;
      }
    });

    final fakeWs = _FakeMeshSocket();
    final mesh = MeshClient();
    mesh.attachCompanionBridge(const CompanionBridge());

    // 1. Invalid signature is rejected immediately without enqueuing or calling native bridge
    await mesh.handleInboundDeviceTaskFrame(
      peer: fakePeer,
      ws: fakeWs,
      msg: {
        'type': 'device-task-dispatch',
        'requestId': 'dt_bad_1',
        'action': 'launch_app',
        'paramsJson': '{"packageName":"com.example.notes"}',
        'summary': 'Tampered request',
        'signerEnvId': fakePeer.environmentId,
        'signatureB64': base64Encode(List<int>.filled(64, 0)),
      },
    );
    expect(mesh.pendingDeviceTasks, isEmpty);
    expect(launchedPkgs, isEmpty);
    expect(fakeWs.sentMessages.last['type'], 'device-task-result');
    expect(fakeWs.sentMessages.last['code'], 'INVALID_PEER_SIGNATURE');

    // 2. Valid Ed25519 signature enqueues for explicit user consent (NOT executed until approved)
    const reqId = 'dt_good_1';
    const action = 'launch_app';
    const paramsJson = '{"packageName":"com.example.notes"}';
    const summary = 'Open Notes app';
    final sig = await ed.sign(
      utf8.encode(mesh.buildDeviceTaskSignPayload(reqId, action, paramsJson, summary)),
      keyPair: pcKp,
    );

    await mesh.handleInboundDeviceTaskFrame(
      peer: fakePeer,
      ws: fakeWs,
      msg: {
        'type': 'device-task-dispatch',
        'requestId': reqId,
        'action': action,
        'paramsJson': paramsJson,
        'summary': summary,
        'signerEnvId': fakePeer.environmentId,
        'signatureB64': base64Encode(sig.bytes),
      },
    );
    expect(mesh.pendingDeviceTasks.length, 1);
    expect(mesh.pendingDeviceTasks.first.signatureVerified, isTrue);
    expect(launchedPkgs, isEmpty, reason: 'Must wait for explicit user consent');

    // 3. Explicit approval executes via CompanionBridge(confirmed: true) and returns completed outcome
    final approveOutcome = await mesh.resolveInboundDeviceTask(
      requestId: reqId,
      approve: true,
    );
    expect(approveOutcome['ok'], isTrue);
    expect(approveOutcome['status'], 'completed');
    expect(launchedPkgs, ['com.example.notes']);
    expect(mesh.pendingDeviceTasks, isEmpty);
    expect(fakeWs.sentMessages.last['type'], 'device-task-result');
    expect(fakeWs.sentMessages.last['requestId'], reqId);
    expect(fakeWs.sentMessages.last['ok'], isTrue);
    expect(fakeWs.sentMessages.last['status'], 'completed');

    // 4. Explicit denial returns USER_DENIED with zero native execution
    const denyReqId = 'dt_deny_1';
    final denySig = await ed.sign(
      utf8.encode(mesh.buildDeviceTaskSignPayload(denyReqId, action, paramsJson, summary)),
      keyPair: pcKp,
    );
    await mesh.handleInboundDeviceTaskFrame(
      peer: fakePeer,
      ws: fakeWs,
      msg: {
        'type': 'device-task-dispatch',
        'requestId': denyReqId,
        'action': action,
        'paramsJson': paramsJson,
        'summary': summary,
        'signerEnvId': fakePeer.environmentId,
        'signatureB64': base64Encode(denySig.bytes),
      },
    );
    final denyOutcome = await mesh.resolveInboundDeviceTask(
      requestId: denyReqId,
      approve: false,
    );
    expect(denyOutcome['ok'], isFalse);
    expect(denyOutcome['status'], 'denied');
    expect(denyOutcome['code'], 'USER_DENIED');
    expect(launchedPkgs, ['com.example.notes']);
    expect(fakeWs.sentMessages.last['type'], 'device-task-result');
    expect(fakeWs.sentMessages.last['requestId'], denyReqId);
    expect(fakeWs.sentMessages.last['status'], 'denied');
    expect(fakeWs.sentMessages.last['code'], 'USER_DENIED');

    mesh.dispose();
    await fakeWs.close();
  });

  test('CompanionBridge derives mascot mood/bubble accurately and forwards floating pet params', () async {
    expect(
      CompanionBridge.deriveOverlayMood(
        emergencyStopActive: true,
        pendingDeviceTasks: 2,
        pendingAsks: 3,
        busySessions: 1,
      ),
      'halted',
    );
    expect(
      CompanionBridge.deriveOverlayMood(
        emergencyStopActive: false,
        pendingDeviceTasks: 1,
        pendingAsks: 2,
        busySessions: 1,
      ),
      'alert',
    );
    expect(
      CompanionBridge.deriveOverlayMood(
        emergencyStopActive: false,
        pendingDeviceTasks: 0,
        pendingAsks: 2,
        busySessions: 1,
      ),
      'waiting',
    );
    expect(
      CompanionBridge.deriveOverlayMood(
        emergencyStopActive: false,
        pendingDeviceTasks: 0,
        pendingAsks: 0,
        busySessions: 2,
      ),
      'working',
    );
    expect(
      CompanionBridge.deriveOverlayMood(
        emergencyStopActive: false,
        pendingDeviceTasks: 0,
        pendingAsks: 0,
        busySessions: 0,
        hasConnectedPeer: false,
      ),
      'sleeping',
    );

    expect(
      CompanionBridge.deriveOverlayBubble(
        emergencyStopActive: false,
        latestDeviceTaskAction: 'launch_app',
      ),
      contains('launch_app'),
    );
    expect(
      CompanionBridge.deriveOverlayBubble(
        emergencyStopActive: false,
        latestAskToolName: 'Bash',
        latestAskHighRisk: true,
      ),
      contains('高危'),
    );

    Map<Object?, Object?>? lastOverlayArgs;
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, (call) async {
      if (call.method == 'setMobileHudOverlay') {
        lastOverlayArgs = call.arguments as Map<Object?, Object?>;
        return {'ok': true, 'running': true, 'mode': lastOverlayArgs!['mode'], 'skin': lastOverlayArgs!['skin']};
      }
      if (call.method == 'getStatus') {
        return {
          'platform': 'android',
          'overlayPermissionGranted': true,
          'hudOverlayRunning': true,
          'hudOverlayMode': 'pet',
          'hudOverlaySkin': 'spirit',
          'hudOverlayMood': 'alert',
          'hudOverlayAutoEdgeHide': false,
        };
      }
      if (call.method == 'consumeInitialTab') {
        return 3;
      }
      return null;
    });

    const bridge = CompanionBridge();
    final res = await bridge.setMobileHudOverlay(
      enabled: true,
      busy: 2,
      asks: 1,
      pendingDeviceTasks: 1,
      mode: 'pet',
      mood: 'alert',
      skin: 'spirit',
      bubble: 'PC 请求手机授权：capture_ui_tree',
      autoEdgeHide: false,
    );
    expect(res['ok'], isTrue);
    expect(lastOverlayArgs?['mode'], 'pet');
    expect(lastOverlayArgs?['mood'], 'alert');
    expect(lastOverlayArgs?['skin'], 'spirit');
    expect(lastOverlayArgs?['pendingDeviceTasks'], 1);
    expect(lastOverlayArgs?['autoEdgeHide'], isFalse);
    expect(lastOverlayArgs?['bubble'], 'PC 请求手机授权：capture_ui_tree');

    final st = await bridge.getStatus();
    expect(st.hudOverlayMode, 'pet');
    expect(st.hudOverlaySkin, 'spirit');
    expect(st.hudOverlayMood, 'alert');
    expect(st.hudOverlayAutoEdgeHide, isFalse);
    expect(await bridge.consumeInitialTab(), 3);

    // Verify native -> Flutter onOverlayNavigate stream dispatch
    final navTabs = <int>[];
    final sub = bridge.watchOverlayNavigations().listen(navTabs.add);
    final encoded = const StandardMethodCodec().encodeMethodCall(
      const MethodCall('onOverlayNavigate', {'tabIndex': 1}),
    );
    await TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .handlePlatformMessage(channel.name, encoded, (_) {});
    await Future<void>.delayed(Duration.zero);
    expect(navTabs, [1]);
    await sub.cancel();
  });

  testWidgets('CompanionScreen updates floating pet mode and skin via native channel', (tester) async {
    var running = true;
    var mode = 'pet';
    var skin = 'cyber';
    var autoEdgeHide = true;
    final calls = <Map<String, dynamic>>[];

    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, (call) async {
      switch (call.method) {
        case 'getStatus':
          return {
            'platform': 'android',
            'overlayPermissionGranted': true,
            'hudOverlayRunning': running,
            'hudOverlayMode': mode,
            'hudOverlaySkin': skin,
            'hudOverlayMood': 'idle',
            'hudOverlayAutoEdgeHide': autoEdgeHide,
          };
        case 'setMobileHudOverlay':
          final args = Map<String, dynamic>.from(call.arguments as Map);
          calls.add(args);
          running = args['enabled'] == true;
          mode = (args['mode'] ?? mode).toString();
          skin = (args['skin'] ?? skin).toString();
          autoEdgeHide = args['autoEdgeHide'] != false;
          return {'ok': true, 'running': running, 'mode': mode, 'skin': skin};
        case 'getNotifications':
        case 'getAuditLog':
          return const [];
        default:
          return null;
      }
    });

    final mesh = MeshClient();
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: CompanionScreen(
            mesh: mesh,
            companion: const CompanionBridge(),
            l10n: const L10n(true),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    expect(find.text('悬浮桌宠'), findsOneWidget);
    expect(find.text('状态胶囊'), findsOneWidget);

    await tester.ensureVisible(find.text('状态胶囊'));
    await tester.tap(find.text('状态胶囊'));
    await tester.pumpAndSettle();

    await tester.ensureVisible(find.text('INK'));
    await tester.tap(find.text('INK'));
    await tester.pumpAndSettle();

    expect(calls.length, greaterThanOrEqualTo(2));
    expect(calls.first['mode'], 'pill');
    expect(calls.last['skin'], 'ink');

    mesh.dispose();
  });
}
