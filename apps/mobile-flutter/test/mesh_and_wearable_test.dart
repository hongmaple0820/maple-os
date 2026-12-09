import 'dart:convert';
import 'package:flutter_test/flutter_test.dart';
import 'package:magpie_deck_mobile/models/contracts.dart';
import 'package:magpie_deck_mobile/services/mesh_client.dart';

void main() {
  test('truth honesty forces mtime sessions to unknown and unverified', () {
    final sess = UnifiedSessionModel.fromJson({
      'id': 's1',
      'environmentId': 'env_1',
      'hostLabel': '4090',
      'client': 'aider',
      'title': 'test',
      'projectPath': '/repo',
      'phase': 'running',
      'source': {'kind': 'mtime', 'verified': true, 'observedAt': 100},
    });
    expect(sess.phase, SessionPhase.unknown);
    expect(sess.verified, isFalse);
    expect(sess.unknownReason, 'no-truth-source');
  });

  test('parsePairingUri validates #pair= fragment and blocks plaintext downgrade & query leak', () {
    final mesh = MeshClient();
    final okJson = {
      'environmentId': 'env_remote_1',
      'hostLabel': 'Home-4090',
      'publicKeyHex': 'a' * 64,
      'tlsPinSha256': 'b' * 64,
      'routes': [
        {'type': 'tailscale', 'url': 'wss://100.64.0.10:3479/mesh/v1'}
      ],
      'oneTimeSecret': 'sec123',
      'expiresAt': 9999999999999,
    };
    final b64 = base64Url.encode(utf8.encode(jsonEncode(okJson))).replaceAll('=', '');
    final parsed = mesh.parsePairingUri('magpie-deck://pair#pair=$b64');
    expect(parsed.environmentId, 'env_remote_1');

    expect(() => mesh.parsePairingUri('magpie-deck://pair?pair=$b64#pair=$b64'), throwsArgumentError);

    final badJson = Map<String, dynamic>.from(okJson)
      ..['routes'] = [
        {'type': 'custom', 'url': 'ws://100.64.0.10:3479/mesh/v1'}
      ];
    final badB64 = base64Url.encode(utf8.encode(jsonEncode(badJson))).replaceAll('=', '');
    expect(() => mesh.parsePairingUri('magpie-deck://pair#pair=$badB64'), throwsArgumentError);
  });

  test('wearable compact frame stays <= 512 bytes and blocks rk>=2 allow', () {
    final ask = ApprovalAskModel(
      askId: 'ask_1',
      sessionId: 'sess_1',
      environmentId: 'env_1',
      hostLabel: '4090',
      fenceToken: 7,
      toolName: 'Bash',
      summary: '高危指令验证测试' * 40,
      rawArgs: 'git push --force',
      riskLevel: RiskLevel.critical,
    );
    final raw = WearableFrameModel(ts: 1700000000, busy: 2, qMin: 255, ask: ask).encodeCompact();
    expect(utf8.encode(raw).length, lessThanOrEqualTo(512));
    expect(WearableFrameModel.isWearableAllowBlocked(ask.riskLevel), isTrue);
  });

  test('mesh client builds canonical pty-spawn signing payload', () {
    final mesh = MeshClient();
    expect(mesh.buildPtySpawnSignPayload('p1', '/repo/magpie', 96, 24), 'p1:/repo/magpie:96:24');
  });
}
