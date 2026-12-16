import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:magpie_deck_mobile/l10n/strings.dart';
import 'package:magpie_deck_mobile/screens/companion_screen.dart';
import 'package:magpie_deck_mobile/services/companion_bridge.dart';
import 'package:magpie_deck_mobile/services/mesh_client.dart';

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

    expect(find.textContaining('Mobile HUD'), findsOneWidget);
    expect(find.text('急停'), findsOneWidget);

    await tester.tap(find.text('急停'));
    await tester.pumpAndSettle();

    expect(stopCalls, 1);
    expect(find.textContaining('急停锁定中'), findsOneWidget);
    mesh.dispose();
  });
}
