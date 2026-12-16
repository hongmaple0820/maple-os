import 'package:flutter/services.dart';

class CompanionStatusModel {
  final String platform;
  final bool accessibilityEnabled;
  final bool accessibilityConnected;
  final bool notificationListenerEnabled;
  final bool notificationListenerConnected;
  final bool notificationCaptureEnabled;
  final bool overlayPermissionGranted;
  final bool hudOverlayRunning;
  final bool automationEnabled;
  final bool emergencyStopActive;
  final String? foregroundPackage;
  final int auditCount;

  const CompanionStatusModel({
    this.platform = 'unsupported',
    this.accessibilityEnabled = false,
    this.accessibilityConnected = false,
    this.notificationListenerEnabled = false,
    this.notificationListenerConnected = false,
    this.notificationCaptureEnabled = false,
    this.overlayPermissionGranted = false,
    this.hudOverlayRunning = false,
    this.automationEnabled = false,
    this.emergencyStopActive = false,
    this.foregroundPackage,
    this.auditCount = 0,
  });

  factory CompanionStatusModel.fromMap(Map<Object?, Object?> raw) {
    return CompanionStatusModel(
      platform: (raw['platform'] ?? 'unsupported').toString(),
      accessibilityEnabled: raw['accessibilityEnabled'] == true,
      accessibilityConnected: raw['accessibilityConnected'] == true,
      notificationListenerEnabled: raw['notificationListenerEnabled'] == true,
      notificationListenerConnected: raw['notificationListenerConnected'] == true,
      notificationCaptureEnabled: raw['notificationCaptureEnabled'] == true,
      overlayPermissionGranted: raw['overlayPermissionGranted'] == true,
      hudOverlayRunning: raw['hudOverlayRunning'] == true,
      automationEnabled: raw['automationEnabled'] == true,
      emergencyStopActive: raw['emergencyStopActive'] == true,
      foregroundPackage: raw['foregroundPackage']?.toString(),
      auditCount: (raw['auditCount'] is num) ? (raw['auditCount'] as num).toInt() : 0,
    );
  }

  bool get isAndroidSupported => platform == 'android';
}

class CompanionNotificationItem {
  final String id;
  final String packageName;
  final String title;
  final String text;
  final int postedAt;

  const CompanionNotificationItem({
    required this.id,
    required this.packageName,
    required this.title,
    required this.text,
    required this.postedAt,
  });

  factory CompanionNotificationItem.fromMap(Map<Object?, Object?> raw) {
    return CompanionNotificationItem(
      id: (raw['id'] ?? '').toString(),
      packageName: (raw['packageName'] ?? '').toString(),
      title: (raw['title'] ?? '').toString(),
      text: (raw['text'] ?? '').toString(),
      postedAt: (raw['postedAt'] is num) ? (raw['postedAt'] as num).toInt() : 0,
    );
  }
}

class CompanionAppItem {
  final String packageName;
  final String label;
  final bool sensitiveBlocked;

  const CompanionAppItem({
    required this.packageName,
    required this.label,
    required this.sensitiveBlocked,
  });

  factory CompanionAppItem.fromMap(Map<Object?, Object?> raw) {
    return CompanionAppItem(
      packageName: (raw['packageName'] ?? '').toString(),
      label: (raw['label'] ?? '').toString(),
      sensitiveBlocked: raw['sensitiveBlocked'] == true,
    );
  }
}

class CompanionAuditItem {
  final int tsMs;
  final String action;
  final String? targetPackage;
  final String summary;
  final String verdict;
  final String riskLevel;
  final String code;
  final String reason;

  const CompanionAuditItem({
    required this.tsMs,
    required this.action,
    required this.targetPackage,
    required this.summary,
    required this.verdict,
    required this.riskLevel,
    required this.code,
    required this.reason,
  });

  factory CompanionAuditItem.fromMap(Map<Object?, Object?> raw) {
    return CompanionAuditItem(
      tsMs: (raw['tsMs'] is num) ? (raw['tsMs'] as num).toInt() : 0,
      action: (raw['action'] ?? '').toString(),
      targetPackage: raw['targetPackage']?.toString(),
      summary: (raw['summary'] ?? '').toString(),
      verdict: (raw['verdict'] ?? '').toString(),
      riskLevel: (raw['riskLevel'] ?? 'low').toString(),
      code: (raw['code'] ?? '').toString(),
      reason: (raw['reason'] ?? '').toString(),
    );
  }
}

/// Clean-room Flutter bridge to native Android Companion Agent (`magpie.deck/companion`).
class CompanionBridge {
  static const MethodChannel _defaultChannel = MethodChannel('magpie.deck/companion');
  final MethodChannel _channel;

  const CompanionBridge({MethodChannel? channel}) : _channel = channel ?? _defaultChannel;

  Future<CompanionStatusModel> getStatus() async {
    try {
      final raw = await _channel.invokeMapMethod<Object?, Object?>('getStatus');
      if (raw == null) return const CompanionStatusModel();
      return CompanionStatusModel.fromMap(raw);
    } on MissingPluginException {
      return const CompanionStatusModel();
    }
  }

  Future<bool> setPolicy({
    bool? automationEnabled,
    bool? emergencyStopActive,
    bool? notificationCaptureEnabled,
    List<String>? allowedNotificationPackages,
  }) async {
    try {
      final args = <String, dynamic>{};
      if (automationEnabled != null) args['automationEnabled'] = automationEnabled;
      if (emergencyStopActive != null) args['emergencyStopActive'] = emergencyStopActive;
      if (notificationCaptureEnabled != null) {
        args['notificationCaptureEnabled'] = notificationCaptureEnabled;
      }
      if (allowedNotificationPackages != null) {
        args['allowedNotificationPackages'] = allowedNotificationPackages;
      }
      final res = await _channel.invokeMethod<bool>('setPolicy', args);
      return res ?? false;
    } on MissingPluginException {
      return false;
    }
  }

  Future<bool> triggerEmergencyStop({String reason = 'Emergency stop tapped by user'}) async {
    try {
      final res = await _channel.invokeMethod<bool>('triggerEmergencyStop', {'reason': reason});
      return res ?? false;
    } on MissingPluginException {
      return false;
    }
  }

  Future<bool> openSystemSetting(String target) async {
    try {
      final res = await _channel.invokeMethod<bool>('openSystemSetting', {'target': target});
      return res ?? false;
    } on MissingPluginException {
      return false;
    }
  }

  Future<Map<String, dynamic>> captureUiTree({int maxNodes = 60, int maxDepth = 8}) async {
    try {
      final raw = await _channel.invokeMapMethod<Object?, Object?>('captureUiTree', {
        'maxNodes': maxNodes,
        'maxDepth': maxDepth,
      });
      if (raw == null) {
        return const {'ok': false, 'code': 'UNAVAILABLE', 'message': 'No response from native bridge'};
      }
      return raw.map((k, v) => MapEntry(k.toString(), v));
    } on MissingPluginException {
      return const {
        'ok': false,
        'code': 'PLATFORM_UNSUPPORTED',
        'message': 'Android Accessibility Service is only available on Android devices.',
      };
    }
  }

  Future<Map<String, dynamic>> executeAction({
    required String action,
    Map<String, dynamic> params = const {},
    bool confirmed = false,
  }) async {
    try {
      final raw = await _channel.invokeMapMethod<Object?, Object?>('executeAction', {
        'action': action,
        'params': params,
        'confirmed': confirmed,
      });
      if (raw == null) {
        return const {'ok': false, 'code': 'UNAVAILABLE', 'message': 'No response from native bridge'};
      }
      return raw.map((k, v) => MapEntry(k.toString(), v));
    } on MissingPluginException {
      return const {
        'ok': false,
        'code': 'PLATFORM_UNSUPPORTED',
        'message': 'Local device control requires Android Companion runtime.',
      };
    }
  }

  Future<List<CompanionAppItem>> listInstalledApps({String? query, int limit = 60}) async {
    try {
      final raw = await _channel.invokeListMethod<Object?>('listInstalledApps', {
        if (query != null && query.trim().isNotEmpty) 'query': query.trim(),
        'limit': limit,
      });
      if (raw == null) return const [];
      return raw
          .whereType<Map<Object?, Object?>>()
          .map(CompanionAppItem.fromMap)
          .toList();
    } on MissingPluginException {
      return const [];
    }
  }

  Future<Map<String, dynamic>> launchApp(String packageName, {bool confirmed = false}) async {
    try {
      final raw = await _channel.invokeMapMethod<Object?, Object?>('launchApp', {
        'packageName': packageName,
        'confirmed': confirmed,
      });
      if (raw == null) {
        return const {'ok': false, 'code': 'UNAVAILABLE', 'message': 'Launch returned empty result'};
      }
      return raw.map((k, v) => MapEntry(k.toString(), v));
    } on MissingPluginException {
      return const {
        'ok': false,
        'code': 'PLATFORM_UNSUPPORTED',
        'message': 'App launch requires Android Companion runtime.',
      };
    }
  }

  Future<Map<String, dynamic>> openDeepLink(String uri, {bool confirmed = false}) async {
    try {
      final raw = await _channel.invokeMapMethod<Object?, Object?>('openDeepLink', {
        'uri': uri,
        'confirmed': confirmed,
      });
      if (raw == null) {
        return const {'ok': false, 'code': 'UNAVAILABLE', 'message': 'Deep link returned empty result'};
      }
      return raw.map((k, v) => MapEntry(k.toString(), v));
    } on MissingPluginException {
      return const {
        'ok': false,
        'code': 'PLATFORM_UNSUPPORTED',
        'message': 'Deep link dispatch requires Android Companion runtime.',
      };
    }
  }

  Future<List<CompanionNotificationItem>> getNotifications({int limit = 20}) async {
    try {
      final raw = await _channel.invokeListMethod<Object?>('getNotifications', {'limit': limit});
      if (raw == null) return const [];
      return raw
          .whereType<Map<Object?, Object?>>()
          .map(CompanionNotificationItem.fromMap)
          .toList();
    } on MissingPluginException {
      return const [];
    }
  }

  Future<Map<String, dynamic>> readClipboard() async {
    try {
      final raw = await _channel.invokeMapMethod<Object?, Object?>('readClipboard');
      if (raw == null) {
        return const {'ok': false, 'code': 'UNAVAILABLE', 'message': 'Clipboard unavailable'};
      }
      return raw.map((k, v) => MapEntry(k.toString(), v));
    } on MissingPluginException {
      return const {
        'ok': false,
        'code': 'PLATFORM_UNSUPPORTED',
        'message': 'Clipboard bridge requires Android Companion runtime.',
      };
    }
  }

  Future<Map<String, dynamic>> writeClipboard(String text, {bool confirmed = false}) async {
    try {
      final raw = await _channel.invokeMapMethod<Object?, Object?>('writeClipboard', {
        'text': text,
        'confirmed': confirmed,
      });
      if (raw == null) {
        return const {'ok': false, 'code': 'UNAVAILABLE', 'message': 'Clipboard write failed'};
      }
      return raw.map((k, v) => MapEntry(k.toString(), v));
    } on MissingPluginException {
      return const {
        'ok': false,
        'code': 'PLATFORM_UNSUPPORTED',
        'message': 'Clipboard write requires Android Companion runtime.',
      };
    }
  }

  Future<bool> clearNotifications() async {
    try {
      final res = await _channel.invokeMethod<bool>('clearNotifications');
      return res ?? false;
    } on MissingPluginException {
      return false;
    }
  }

  Future<Map<String, dynamic>> setMobileHudOverlay({
    required bool enabled,
    int busy = 0,
    int asks = 0,
    String label = 'MapleOS',
  }) async {
    try {
      final raw = await _channel.invokeMapMethod<Object?, Object?>('setMobileHudOverlay', {
        'enabled': enabled,
        'busy': busy,
        'asks': asks,
        'label': label,
      });
      if (raw == null) return const {'ok': false, 'code': 'UNAVAILABLE'};
      return raw.map((k, v) => MapEntry(k.toString(), v));
    } on MissingPluginException {
      return const {'ok': false, 'code': 'PLATFORM_UNSUPPORTED'};
    }
  }

  Future<List<CompanionAuditItem>> getAuditLog({int limit = 30}) async {
    try {
      final raw = await _channel.invokeListMethod<Object?>('getAuditLog', {'limit': limit});
      if (raw == null) return const [];
      return raw
          .whereType<Map<Object?, Object?>>()
          .map(CompanionAuditItem.fromMap)
          .toList();
    } on MissingPluginException {
      return const [];
    }
  }
}
