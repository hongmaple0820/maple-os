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

  Future<void> _connectUri(String uri) async {
    try {
      await widget.mesh.pairAndConnect(uri);
      setState(() {
        _message = 'Connected Pinned-TLS WSS peer';
        _scanningQr = false;
      });
    } catch (e) {
      setState(() => _message = e.toString());
    }
  }

  @override
  Widget build(BuildContext context) {
    final asks = widget.mesh.allAsks;
    final sampleFrame = WearableFrameModel(
      ts: DateTime.now().millisecondsSinceEpoch ~/ 1000,
      busy: widget.mesh.allSessions.where((s) => s.phase == SessionPhase.running).length,
      qMin: 255,
      ask: asks.isNotEmpty ? asks.first : null,
    ).encodeCompact();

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
