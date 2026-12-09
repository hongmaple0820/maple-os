import 'dart:async';
import 'package:flutter/services.dart';
import '../models/contracts.dart';

class NativeBridge {
  static const _keepAliveChannel = MethodChannel('magpie.deck/keepalive');
  static const _wearableChannel = MethodChannel('magpie.deck/wearable');
  static const _velaChannel = MethodChannel('magpie.deck/vela');
  static const _huaweiChannel = MethodChannel('magpie.deck/huawei');
  static const _watchosChannel = MethodChannel('magpie.deck/watchos');

  final StreamController<Map<String, dynamic>> _wearableReplies =
      StreamController<Map<String, dynamic>>.broadcast();
  final StreamController<Map<String, dynamic>> _watchActions =
      StreamController<Map<String, dynamic>>.broadcast();

  Stream<Map<String, dynamic>> get wearableReplies => _wearableReplies.stream;
  Stream<Map<String, dynamic>> get watchActions => _watchActions.stream;

  NativeBridge() {
    _wearableChannel.setMethodCallHandler((call) async {
      if (call.method == 'onQuickReply' && call.arguments is Map) {
        _wearableReplies.add(Map<String, dynamic>.from(call.arguments as Map));
      }
      return null;
    });
    for (final ch in [_watchosChannel, _velaChannel, _huaweiChannel]) {
      ch.setMethodCallHandler((call) async {
        if (call.method == 'onWatchAction' && call.arguments is Map) {
          _watchActions.add(Map<String, dynamic>.from(call.arguments as Map));
        }
        return null;
      });
    }
  }

  void dispose() {
    _wearableReplies.close();
    _watchActions.close();
  }

  Future<bool> setAndroidKeepAlive(bool enabled) async {
    try {
      final res = await _keepAliveChannel.invokeMethod<bool>('setKeepAlive', {'enabled': enabled});
      return res ?? false;
    } on MissingPluginException {
      return false;
    }
  }

  Future<bool> requestBatteryOptimizationExemption() async {
    try {
      final res = await _keepAliveChannel.invokeMethod<bool>('requestBatteryExemption');
      return res ?? false;
    } on MissingPluginException {
      return false;
    }
  }

  Future<void> pushTier1Notification(ApprovalAskModel ask) async {
    try {
      await _wearableChannel.invokeMethod('postTier1Ask', {
        'askId': ask.askId,
        'fenceToken': ask.fenceToken,
        'hostLabel': ask.hostLabel,
        'toolName': ask.toolName,
        'summary': ask.summary,
        'riskLevel': ask.riskLevel.rank,
        'highRiskBlocked': ask.riskLevel.isHighRisk,
      });
    } on MissingPluginException {
      // Desktop preview or iOS without Android notification channel
    }
  }

  Future<void> triggerMobileHaptic(String waveform) async {
    try {
      await _wearableChannel.invokeMethod('playHaptic', {'waveform': waveform});
    } on MissingPluginException {
      // Ignore on unsupported host
    }
  }

  Future<Map<String, dynamic>> queryWearableCapabilities() async {
    try {
      final res = await _wearableChannel.invokeMapMethod<String, dynamic>('capabilities');
      return res ?? const {'tier1a': true, 'tier1b': true};
    } on MissingPluginException {
      return const {'tier1a': true, 'tier1b': false};
    }
  }

  /// Broadcasts a strict `<= 512B` compact frame to available Tier-2 flagship wrist apps
  /// (Xiaomi Vela / Huawei Wear Engine / Apple Watch), smoothly falling back to Tier-1 when absent.
  Future<void> syncTier2Frame(WearableFrameModel frame) async {
    final json = frame.encodeCompact();
    for (final ch in [_velaChannel, _huaweiChannel, _watchosChannel]) {
      try {
        await ch.invokeMethod('sendFrame', {'frameJson': json});
      } on MissingPluginException {
        // Channel absent on this OS/device — Tier-1 notification bridge remains active
      }
    }
  }
}
