import 'dart:convert';

enum SessionPhase { running, waiting, idle, ended, unknown }

enum SourceKind { events, tap, registry, transcript, mtime, none }

enum RiskLevel { low, medium, high, critical }

extension RiskLevelExt on RiskLevel {
  int get rank => switch (this) {
        RiskLevel.low => 0,
        RiskLevel.medium => 1,
        RiskLevel.high => 2,
        RiskLevel.critical => 3,
      };
  bool get isHighRisk => rank >= 2;
}

class UnifiedSessionModel {
  final String id;
  final String environmentId;
  final String hostLabel;
  final String client;
  final String title;
  final String projectPath;
  final SessionPhase phase;
  final SourceKind sourceKind;
  final bool verified;
  final String? unknownReason;
  final int updatedAt;

  UnifiedSessionModel({
    required this.id,
    required this.environmentId,
    required this.hostLabel,
    required this.client,
    required this.title,
    required this.projectPath,
    required SessionPhase phase,
    required this.sourceKind,
    required bool verified,
    this.unknownReason,
    required this.updatedAt,
  })  : // Strict Truth Honesty invariant: mtime-only sessions MUST remain unknown & unverified
        phase = sourceKind == SourceKind.mtime ? SessionPhase.unknown : phase,
        verified = sourceKind == SourceKind.mtime ? false : verified;

  factory UnifiedSessionModel.fromJson(Map<String, dynamic> j) {
    final src = (j['source'] as Map<String, dynamic>?) ?? const {};
    final skStr = (src['kind'] ?? 'none').toString();
    final sk = SourceKind.values.firstWhere(
      (e) => e.name == skStr,
      orElse: () => SourceKind.none,
    );
    final phStr = (j['phase'] ?? 'unknown').toString();
    final ph = SessionPhase.values.firstWhere(
      (e) => e.name == phStr,
      orElse: () => SessionPhase.unknown,
    );
    final unk = j['unknown'] as Map<String, dynamic>?;
    return UnifiedSessionModel(
      id: (j['id'] ?? '').toString(),
      environmentId: (j['environmentId'] ?? '').toString(),
      hostLabel: (j['hostLabel'] ?? 'local').toString(),
      client: (j['client'] ?? '').toString(),
      title: (j['title'] ?? '').toString(),
      projectPath: (j['projectPath'] ?? '').toString(),
      phase: ph,
      sourceKind: sk,
      verified: src['verified'] == true,
      unknownReason: sk == SourceKind.mtime ? 'no-truth-source' : unk?['reason']?.toString(),
      updatedAt: (j['updatedAt'] as num?)?.toInt() ?? 0,
    );
  }
}

class ApprovalAskModel {
  final String askId;
  final String sessionId;
  final String environmentId;
  final String hostLabel;
  final String kind;
  final int fenceToken;
  final String toolName;
  final String summary;
  final String rawArgs;
  final RiskLevel riskLevel;

  const ApprovalAskModel({
    required this.askId,
    required this.sessionId,
    required this.environmentId,
    required this.hostLabel,
    this.kind = 'approval',
    required this.fenceToken,
    required this.toolName,
    required this.summary,
    required this.rawArgs,
    required this.riskLevel,
  });

  factory ApprovalAskModel.fromJson(Map<String, dynamic> j, {String fallbackHost = 'node'}) {
    final rStr = (j['riskLevel'] ?? 'low').toString();
    final r = RiskLevel.values.firstWhere((e) => e.name == rStr, orElse: () => RiskLevel.low);
    return ApprovalAskModel(
      askId: (j['askId'] ?? '').toString(),
      sessionId: (j['sessionId'] ?? '').toString(),
      environmentId: (j['environmentId'] ?? '').toString(),
      hostLabel: (j['hostLabel'] ?? fallbackHost).toString(),
      kind: (j['kind'] ?? 'approval').toString(),
      fenceToken: (j['fenceToken'] as num?)?.toInt() ?? 0,
      toolName: (j['toolName'] ?? 'Tool').toString(),
      summary: (j['summary'] ?? '').toString(),
      rawArgs: (j['rawArgs'] ?? '').toString(),
      riskLevel: r,
    );
  }
}

class MeshRouteModel {
  final String type;
  final String url;
  const MeshRouteModel({required this.type, required this.url});

  factory MeshRouteModel.fromJson(Map<String, dynamic> j) => MeshRouteModel(
        type: (j['type'] ?? 'custom').toString(),
        url: (j['url'] ?? '').toString(),
      );

  Map<String, dynamic> toJson() => {
        'type': type,
        'url': url,
      };
}

class PairingPayloadModel {
  final String environmentId;
  final String hostLabel;
  final String publicKeyHex;
  final String tlsPinSha256;
  final List<MeshRouteModel> routes;
  final String oneTimeSecret;
  final int expiresAt;

  const PairingPayloadModel({
    required this.environmentId,
    required this.hostLabel,
    required this.publicKeyHex,
    required this.tlsPinSha256,
    required this.routes,
    required this.oneTimeSecret,
    required this.expiresAt,
  });

  factory PairingPayloadModel.fromJson(Map<String, dynamic> j) {
    final routesRaw = (j['routes'] as List<dynamic>? ?? const []);
    return PairingPayloadModel(
      environmentId: (j['environmentId'] ?? '').toString(),
      hostLabel: (j['hostLabel'] ?? '').toString(),
      publicKeyHex: (j['publicKeyHex'] ?? '').toString(),
      tlsPinSha256: (j['tlsPinSha256'] ?? '').toString(),
      routes: routesRaw.map((e) => MeshRouteModel.fromJson(Map<String, dynamic>.from(e as Map))).toList(),
      oneTimeSecret: (j['oneTimeSecret'] ?? '').toString(),
      expiresAt: (j['expiresAt'] as num?)?.toInt() ?? 0,
    );
  }

  Map<String, dynamic> toJson() => {
        'environmentId': environmentId,
        'hostLabel': hostLabel,
        'publicKeyHex': publicKeyHex,
        'tlsPinSha256': tlsPinSha256,
        'routes': routes.map((r) => r.toJson()).toList(),
        'oneTimeSecret': oneTimeSecret,
        'expiresAt': expiresAt,
      };
}

class WearableFrameModel {
  static const int maxBytes = 512;
  final int v;
  final int ts;
  final int busy;
  final int qMin;
  final ApprovalAskModel? ask;

  const WearableFrameModel({
    this.v = 1,
    required this.ts,
    required this.busy,
    required this.qMin,
    this.ask,
  });

  /// Encodes strict `< 512B` frame; `qMin == 255` preserves honest unknown percentage.
  String encodeCompact() {
    String summary = ask?.summary ?? '';
    for (final cap in [120, 48, 16, 0]) {
      final cut = summary.length <= cap ? summary : summary.substring(0, cap);
      final map = <String, dynamic>{
        'v': v,
        'ts': ts,
        'busy': busy,
        'qMin': qMin == 255 ? 255 : qMin.clamp(0, 100),
        if (ask != null)
          'ask': {
            'id': ask!.askId,
            'ft': ask!.fenceToken,
            'nd': ask!.hostLabel,
            'ag': ask!.toolName,
            'rk': ask!.riskLevel.rank,
            'sm': cut,
          },
      };
      final raw = jsonEncode(map);
      if (utf8.encode(raw).length <= maxBytes) {
        return raw;
      }
    }
    return jsonEncode({'v': v, 'ts': ts, 'busy': busy, 'qMin': qMin == 255 ? 255 : qMin.clamp(0, 100)});
  }

  /// High-risk circuit breaker: wearable channel MUST NEVER emit `allow` when `rk >= 2`.
  static bool isWearableAllowBlocked(RiskLevel risk) => risk.isHighRisk;
}
