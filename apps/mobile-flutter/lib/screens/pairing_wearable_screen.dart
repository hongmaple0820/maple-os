import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:mobile_scanner/mobile_scanner.dart';
import '../l10n/strings.dart';
import '../models/contracts.dart';
import '../services/mesh_client.dart';
import '../services/native_bridge.dart';

class PairingWearableScreen extends StatefulWidget {
  final MeshClient mesh;
  final NativeBridge bridge;
  final L10n l10n;

  const PairingWearableScreen({
    super.key,
    required this.mesh,
    required this.bridge,
    required this.l10n,
  });

  @override
  State<PairingWearableScreen> createState() => _PairingWearableScreenState();
}

class _PairingWearableScreenState extends State<PairingWearableScreen> {
  final TextEditingController _uriCtrl = TextEditingController();
  bool _keepAlive = false;
  bool _scanningQr = false;
  String _iosPolicy = 'zero-cloud';
  String? _message;
  Map<String, dynamic> _capabilities = const {'tier1a': true, 'tier1b': true};

  @override
  void initState() {
    super.initState();
    unawaited(_loadCapabilities());
  }

  Future<void> _loadCapabilities() async {
    try {
      final caps = await widget.bridge.queryWearableCapabilities();
      if (mounted) {
        setState(() => _capabilities = caps);
      }
    } catch (_) {
      // Keep safe Tier-1 defaults on desktop/test runners
    }
  }

  Future<void> _connectUri(String uri) async {
    try {
      await widget.mesh.pairAndConnect(uri);
      if (mounted) {
        setState(() {
          _message = 'Connected Pinned-TLS WSS peer';
          _scanningQr = false;
        });
      }
    } catch (e) {
      if (mounted) {
        setState(() => _message = e.toString());
      }
    }
  }

  String _formatTier2Status(bool active, bool sdkLinked) {
    if (active) return 'Active (SDK + Host Ready)';
    if (sdkLinked) return 'SDK Linked (Watch App Standby)';
    return 'Standby (Tier-1 RemoteInput Active)';
  }

  @override
  Widget build(BuildContext context) {
    final asks = widget.mesh.allAsks;
    final peers = widget.mesh.peers;
    final sampleFrame = WearableFrameModel(
      ts: DateTime.now().millisecondsSinceEpoch ~/ 1000,
      busy: widget.mesh.allSessions.where((s) => s.phase == SessionPhase.running).length,
      qMin: 255,
      ask: asks.isNotEmpty ? asks.first : null,
    ).encodeCompact();

    final tier1a = _capabilities['tier1a'] != false;
    final tier1b = _capabilities['tier1b'] != false;
    final velaReady = _capabilities['tier2Vela'] == true;
    final velaSdk = _capabilities['tier2VelaSdkLinked'] == true;
    final huaweiReady = _capabilities['tier2Huawei'] == true;
    final huaweiSdk = _capabilities['tier2HuaweiSdkLinked'] == true;

    return ListView(
      padding: const EdgeInsets.all(16),
      children: [
        if (_message != null)
          Card(
            child: Padding(
              padding: const EdgeInsets.all(12),
              child: Text(_message!),
            ),
          ),
        Card(
          child: Padding(
            padding: const EdgeInsets.all(14),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(widget.l10n.pairQrBtn, style: Theme.of(context).textTheme.titleMedium),
                const SizedBox(height: 8),
                if (_scanningQr)
                  SizedBox(
                    height: 220,
                    child: MobileScanner(
                      onDetect: (capture) {
                        final raw = capture.barcodes.firstOrNull?.rawValue;
                        if (raw != null && raw.contains('#pair=')) {
                          _uriCtrl.text = raw;
                          _connectUri(raw);
                        }
                      },
                    ),
                  ),
                Row(
                  children: [
                    FilledButton.icon(
                      icon: Icon(_scanningQr ? Icons.close : Icons.qr_code_scanner),
                      label: Text(_scanningQr ? 'Close Camera' : widget.l10n.pairQrBtn),
                      onPressed: () => setState(() => _scanningQr = !_scanningQr),
                    ),
                  ],
                ),
                const SizedBox(height: 10),
                Row(
                  children: [
                    Expanded(
                      child: TextField(
                        controller: _uriCtrl,
                        decoration: InputDecoration(
                          hintText: widget.l10n.pasteUriHint,
                          isDense: true,
                          border: const OutlineInputBorder(),
                        ),
                      ),
                    ),
                    const SizedBox(width: 8),
                    FilledButton(
                      onPressed: () => _connectUri(_uriCtrl.text),
                      child: Text(widget.l10n.connectBtn),
                    ),
                  ],
                ),
              ],
            ),
          ),
        ),
        if (peers.isNotEmpty) ...[
          const SizedBox(height: 12),
          Card(
            child: Padding(
              padding: const EdgeInsets.all(14),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(widget.l10n.pairedHostsTitle, style: Theme.of(context).textTheme.titleMedium),
                  const SizedBox(height: 8),
                  for (final p in peers)
                    ListTile(
                      contentPadding: EdgeInsets.zero,
                      title: Row(
                        children: [
                          Expanded(child: Text(p.peer.hostLabel.isEmpty ? p.peer.environmentId : p.peer.hostLabel)),
                          Chip(
                            label: Text(
                              p.authorityRole == 'execution-host' ? widget.l10n.executionHostBadge : p.authorityRole,
                              style: const TextStyle(fontSize: 11),
                            ),
                            visualDensity: VisualDensity.compact,
                          ),
                        ],
                      ),
                      subtitle: Text('${p.peer.environmentId} · ${p.connected ? "WSS" : "Offline"}'),
                      trailing: Row(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          if (!p.connected)
                            TextButton(
                              onPressed: () async {
                                try {
                                  await widget.mesh.reconnectPeer(p.peer.environmentId);
                                } catch (e) {
                                  if (mounted) setState(() => _message = e.toString());
                                }
                              },
                              child: Text(widget.l10n.reconnectBtn),
                            ),
                          TextButton(
                            onPressed: () => widget.mesh.unpairPeer(p.peer.environmentId),
                            child: Text(widget.l10n.unpairBtn),
                          ),
                        ],
                      ),
                    ),
                ],
              ),
            ),
          ),
        ],
        const SizedBox(height: 12),
        if (defaultTargetPlatform == TargetPlatform.android)
          Card(
            child: Column(
              children: [
                SwitchListTile(
                  title: Text(widget.l10n.androidKeepAlive),
                  value: _keepAlive,
                  onChanged: (val) async {
                    final ok = await widget.bridge.setAndroidKeepAlive(val);
                    setState(() => _keepAlive = ok ? val : _keepAlive);
                  },
                ),
                ListTile(
                  title: Text(widget.l10n.batteryOpt),
                  trailing: const Icon(Icons.battery_saver),
                  onTap: () => widget.bridge.requestBatteryOptimizationExemption(),
                ),
              ],
            ),
          )
        else
          Card(
            child: Padding(
              padding: const EdgeInsets.all(14),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(widget.l10n.iosPolicyTitle, style: Theme.of(context).textTheme.titleMedium),
                  RadioListTile<String>(
                    title: Text(widget.l10n.iosZeroCloudDesc, style: const TextStyle(fontSize: 13)),
                    value: 'zero-cloud',
                    groupValue: _iosPolicy,
                    onChanged: (v) => setState(() => _iosPolicy = v ?? 'zero-cloud'),
                  ),
                  RadioListTile<String>(
                    title: Text(widget.l10n.iosWakePushDesc, style: const TextStyle(fontSize: 13)),
                    value: 'wake-push',
                    groupValue: _iosPolicy,
                    onChanged: (v) => setState(() => _iosPolicy = v ?? 'wake-push'),
                  ),
                ],
              ),
            ),
          ),
        const SizedBox(height: 12),
        Card(
          child: Padding(
            padding: const EdgeInsets.all(14),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(widget.l10n.tier1SectionTitle, style: const TextStyle(fontWeight: FontWeight.bold)),
                const SizedBox(height: 6),
                Row(
                  children: [
                    Chip(
                      label: Text('Tier-1A Mirror: ${tier1a ? "Ready" : "Off"}', style: const TextStyle(fontSize: 11)),
                      visualDensity: VisualDensity.compact,
                    ),
                    const SizedBox(width: 6),
                    Chip(
                      label: Text('Tier-1B RemoteInput: ${tier1b ? "Ready" : "Off"}',
                          style: const TextStyle(fontSize: 11)),
                      visualDensity: VisualDensity.compact,
                    ),
                  ],
                ),
                const SizedBox(height: 6),
                Text(widget.l10n.tier1ReadySummary, style: Theme.of(context).textTheme.bodySmall),
                const Divider(height: 20),
                Text(widget.l10n.tier2SectionTitle, style: const TextStyle(fontWeight: FontWeight.bold)),
                const SizedBox(height: 6),
                if (defaultTargetPlatform == TargetPlatform.iOS)
                  Text('Apple Watch (WatchConnectivity): Standby / Native Bridge',
                      style: Theme.of(context).textTheme.bodySmall)
                else ...[
                  Text('Xiaomi Vela Interconnect: ${_formatTier2Status(velaReady, velaSdk)}',
                      style: Theme.of(context).textTheme.bodySmall),
                  const SizedBox(height: 4),
                  Text('Huawei Wear Engine: ${_formatTier2Status(huaweiReady, huaweiSdk)}',
                      style: Theme.of(context).textTheme.bodySmall),
                ],
              ],
            ),
          ),
        ),
        const SizedBox(height: 12),
        Card(
          child: Padding(
            padding: const EdgeInsets.all(14),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                const Text('Wearable < 512B Sync Frame (Tier-1A / 1B / 2)',
                    style: TextStyle(fontWeight: FontWeight.bold)),
                const SizedBox(height: 8),
                SelectableText(sampleFrame, style: const TextStyle(fontFamily: 'monospace', fontSize: 12)),
              ],
            ),
          ),
        ),
      ],
    );
  }
}
