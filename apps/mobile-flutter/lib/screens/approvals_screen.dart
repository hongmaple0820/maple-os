import 'package:flutter/material.dart';
import 'package:local_auth/local_auth.dart';
import '../l10n/strings.dart';
import '../models/contracts.dart';
import '../services/mesh_client.dart';
import '../widgets/outbox_banner.dart';

class ApprovalsScreen extends StatefulWidget {
  final MeshClient mesh;
  final L10n l10n;

  const ApprovalsScreen({super.key, required this.mesh, required this.l10n});

  @override
  State<ApprovalsScreen> createState() => _ApprovalsScreenState();
}

class _ApprovalsScreenState extends State<ApprovalsScreen> {
  final LocalAuthentication _auth = LocalAuthentication();
  final Map<String, TextEditingController> _answerCtrls = {};
  String? _statusMsg;

  Future<void> _decide(ApprovalAskModel ask, String action, {String? answerText}) async {
    bool bio = false;
    if (ask.riskLevel.isHighRisk && action != 'deny') {
      final supported = await _auth.isDeviceSupported();
      if (supported) {
        bio = await _auth.authenticate(
          localizedReason: widget.l10n.confirmBiometric,
          options: const AuthenticationOptions(biometricOnly: false, stickyAuth: true),
        );
        if (!bio) {
          setState(() => _statusMsg = 'Biometric confirmation cancelled');
          return;
        }
      } else {
        setState(() => _statusMsg = 'Device biometric hardware required for high-risk mobile approval');
        return;
      }
    }

    try {
      final res = await widget.mesh.decideRemoteAsk(
        ask: ask,
        action: action,
        channel: 'mobile',
        answerText: answerText,
        biometricVerified: bio,
      );
      setState(() => _statusMsg = res['ok'] == true
          ? 'Resolved #${ask.fenceToken}'
          : (res['queued'] == true
              ? widget.l10n.queuedOfflineMsg
              : '${res['code']}: ${res['error']}'));
    } catch (e) {
      setState(() => _statusMsg = e.toString());
    }
  }

  @override
  Widget build(BuildContext context) {
    final asks = widget.mesh.allAsks;
    return ListView(
      padding: const EdgeInsets.all(16),
      children: [
        OfflineOutboxBanner(mesh: widget.mesh, l10n: widget.l10n),
        if (_statusMsg != null)
          Card(
            child: Padding(
              padding: const EdgeInsets.all(12),
              child: Text(_statusMsg!),
            ),
          ),
        Text(widget.l10n.pendingTitle, style: Theme.of(context).textTheme.titleMedium),
        const SizedBox(height: 8),
        if (asks.isEmpty)
          const Card(
            child: Padding(
              padding: EdgeInsets.all(20),
              child: Text('No pending cross-host approvals.'),
            ),
          ),
        for (final ask in asks)
          Dismissible(
            key: ValueKey('${ask.askId}_${ask.fenceToken}'),
            confirmDismiss: (dir) async {
              if (dir == DismissDirection.startToEnd) {
                if (ask.riskLevel.isHighRisk) {
                  await _openHighRiskSheet(ask);
                  return false;
                }
                await _decide(ask, 'allow-once');
                return true;
              } else {
                await _decide(ask, 'deny');
                return true;
              }
            },
            background: Container(
              color: Colors.green.withValues(alpha: 0.2),
              alignment: Alignment.centerLeft,
              padding: const EdgeInsets.only(left: 20),
              child: Text(widget.l10n.allowOnce),
            ),
            secondaryBackground: Container(
              color: Colors.red.withValues(alpha: 0.2),
              alignment: Alignment.centerRight,
              padding: const EdgeInsets.only(right: 20),
              child: Text(widget.l10n.deny),
            ),
            child: Card(
              margin: const EdgeInsets.only(bottom: 10),
              child: Padding(
                padding: const EdgeInsets.all(14),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Row(
                      mainAxisAlignment: MainAxisAlignment.spaceBetween,
                      children: [
                        Text('${ask.hostLabel} · ${ask.toolName}', style: const TextStyle(fontWeight: FontWeight.bold)),
                        Chip(label: Text('${ask.riskLevel.name} #${ask.fenceToken}')),
                      ],
                    ),
                    if (ask.riskLevel.isHighRisk)
                      Padding(
                        padding: const EdgeInsets.only(top: 4),
                        child: Text(
                          widget.l10n.highRiskBanner,
                          style: TextStyle(color: Theme.of(context).colorScheme.error, fontSize: 12),
                        ),
                      ),
                    const SizedBox(height: 6),
                    Text(ask.summary),
                    if (ask.rawArgs.isNotEmpty) ...[
                      const SizedBox(height: 6),
                      Container(
                        width: double.infinity,
                        padding: const EdgeInsets.all(8),
                        color: Colors.black26,
                        child: Text(ask.rawArgs, style: const TextStyle(fontFamily: 'monospace', fontSize: 12)),
                      ),
                    ],
                    const SizedBox(height: 8),
                    if (ask.kind == 'question')
                      Row(
                        children: [
                          Expanded(
                            child: TextField(
                              controller: _answerCtrls.putIfAbsent(ask.askId, TextEditingController.new),
                              decoration: const InputDecoration(
                                hintText: 'Type answer for agent question…',
                                isDense: true,
                                border: OutlineInputBorder(),
                              ),
                            ),
                          ),
                          const SizedBox(width: 8),
                          FilledButton(
                            onPressed: () {
                              final txt = (_answerCtrls[ask.askId]?.text ?? '').trim();
                              if (txt.isNotEmpty) {
                                _decide(ask, 'answer', answerText: txt);
                              }
                            },
                            child: Text(widget.l10n.sendBtn),
                          ),
                        ],
                      )
                    else
                      Row(
                        children: [
                          if (!ask.riskLevel.isHighRisk)
                            FilledButton.tonal(
                              onPressed: () => _decide(ask, 'allow-once'),
                              child: Text(widget.l10n.allowOnce),
                            )
                          else
                            FilledButton(
                              onPressed: () => _openHighRiskSheet(ask),
                              child: Text(widget.l10n.confirmBiometric),
                            ),
                          const SizedBox(width: 8),
                          OutlinedButton(
                            onPressed: () => _decide(ask, 'deny'),
                            child: Text(widget.l10n.deny),
                          ),
                        ],
                      ),
                  ],
                ),
              ),
            ),
          ),
      ],
    );
  }

  Future<void> _openHighRiskSheet(ApprovalAskModel ask) async {
    await showModalBottomSheet<void>(
      context: context,
      builder: (ctx) => Padding(
        padding: const EdgeInsets.all(20),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text('${ask.riskLevel.name.toUpperCase()} · #${ask.fenceToken}',
                style: Theme.of(ctx).textTheme.titleMedium),
            const SizedBox(height: 8),
            Text(ask.summary),
            const SizedBox(height: 8),
            SelectableText(ask.rawArgs, style: const TextStyle(fontFamily: 'monospace')),
            const SizedBox(height: 16),
            Row(
              children: [
                FilledButton(
                  onPressed: () async {
                    Navigator.pop(ctx);
                    await _decide(ask, 'allow-once');
                  },
                  child: Text(widget.l10n.confirmBiometric),
                ),
                const SizedBox(width: 8),
                OutlinedButton(
                  onPressed: () async {
                    Navigator.pop(ctx);
                    await _decide(ask, 'deny');
                  },
                  child: Text(widget.l10n.deny),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
