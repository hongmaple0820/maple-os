import 'package:flutter/material.dart';
import '../l10n/strings.dart';
import '../models/contracts.dart';
import '../services/mesh_client.dart';
import '../widgets/outbox_banner.dart';

class CockpitScreen extends StatefulWidget {
  final MeshClient mesh;
  final L10n l10n;

  const CockpitScreen({super.key, required this.mesh, required this.l10n});

  @override
  State<CockpitScreen> createState() => _CockpitScreenState();
}

class _CockpitScreenState extends State<CockpitScreen> {
  String _selectedEnv = 'all';

  List<String> _formatQuotaPills(Map<String, dynamic> quotas) {
    final pills = <String>[];
    for (final entry in quotas.entries) {
      final key = entry.key;
      final val = entry.value;
      if (val == null) continue;
      if (val is Map) {
        final pct = val['remainingPct'] ?? val['percent'] ?? val['pct'];
        final usd = val['costUsd'] ?? val['spentUsd'];
        final label = (val['label'] ?? key).toString();
        final parts = <String>[];
        if (pct is num) parts.add('${pct.round()}%');
        if (usd is num) parts.add('\$${usd.toStringAsFixed(2)}');
        if (parts.isNotEmpty) {
          pills.add('$label: ${parts.join(' · ')}');
        }
      } else if (val is num || val is String) {
        final str = val.toString().trim();
        if (str.isNotEmpty) {
          pills.add('$key: $str');
        }
      }
    }
    return pills;
  }

  @override
  Widget build(BuildContext context) {
    final peers = widget.mesh.peers;
    final allSessions = widget.mesh.allSessions;
    final filtered = _selectedEnv == 'all'
        ? allSessions
        : allSessions.where((s) => s.environmentId == _selectedEnv).toList();
    final running =
        filtered.where((s) => s.phase == SessionPhase.running || s.phase == SessionPhase.waiting).length;

    return ListView(
      padding: const EdgeInsets.all(16),
      children: [
        OfflineOutboxBanner(mesh: widget.mesh, l10n: widget.l10n),
        SingleChildScrollView(
          scrollDirection: Axis.horizontal,
          child: Row(
            children: [
              ChoiceChip(
                label: Text('${widget.l10n.allNodes} (${allSessions.length})'),
                selected: _selectedEnv == 'all',
                onSelected: (_) => setState(() => _selectedEnv = 'all'),
              ),
              const SizedBox(width: 8),
              for (final p in peers) ...[
                ChoiceChip(
                  label: Text('${p.peer.hostLabel} · ${p.connected ? "WSS" : "Offline"}'),
                  selected: _selectedEnv == p.peer.environmentId,
                  onSelected: (_) => setState(() => _selectedEnv = p.peer.environmentId),
                ),
                const SizedBox(width: 8),
              ],
            ],
          ),
        ),
        const SizedBox(height: 12),
        if (peers.isNotEmpty) ...[
          for (final p in peers)
            if (_selectedEnv == 'all' || _selectedEnv == p.peer.environmentId)
              _buildPeerCard(context, p),
          const SizedBox(height: 4),
        ],
        Row(
          children: [
            Expanded(
              child: Card(
                child: Padding(
                  padding: const EdgeInsets.all(14),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text('Active / Total', style: Theme.of(context).textTheme.labelSmall),
                      const SizedBox(height: 4),
                      Text('$running / ${filtered.length}', style: Theme.of(context).textTheme.headlineSmall),
                    ],
                  ),
                ),
              ),
            ),
            const SizedBox(width: 8),
            Expanded(
              child: Card(
                child: Padding(
                  padding: const EdgeInsets.all(14),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text('Pending Asks', style: Theme.of(context).textTheme.labelSmall),
                      const SizedBox(height: 4),
                      Text('${widget.mesh.allAsks.length}', style: Theme.of(context).textTheme.headlineSmall),
                    ],
                  ),
                ),
              ),
            ),
          ],
        ),
        const SizedBox(height: 12),
        if (filtered.isEmpty)
          Card(
            child: Padding(
              padding: const EdgeInsets.all(20),
              child: Text(widget.l10n.pasteUriHint),
            ),
          ),
        for (final s in filtered)
          Card(
            margin: const EdgeInsets.only(bottom: 8),
            child: ListTile(
              title: Text(s.title.isEmpty ? s.id : s.title, maxLines: 1, overflow: TextOverflow.ellipsis),
              subtitle: Text(
                '${s.hostLabel} · ${s.client} · source:${s.sourceKind.name}${s.unknownReason != null ? " (${s.unknownReason})" : ""}',
              ),
              trailing: Chip(label: Text(s.phase.name)),
            ),
          ),
      ],
    );
  }

  Widget _buildPeerCard(BuildContext context, ConnectedPeerState p) {
    final quotaPills = _formatQuotaPills(p.quotas);
    final roleLabel =
        p.authorityRole == 'execution-host' ? widget.l10n.executionHostBadge : p.authorityRole;
    final cs = Theme.of(context).colorScheme;

    return Card(
      margin: const EdgeInsets.only(bottom: 8),
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                Icon(
                  p.connected ? Icons.cloud_done_outlined : Icons.cloud_off_outlined,
                  size: 18,
                  color: p.connected ? cs.primary : cs.error,
                ),
                const SizedBox(width: 8),
                Expanded(
                  child: Text(
                    p.peer.hostLabel.isEmpty ? p.peer.environmentId : p.peer.hostLabel,
                    style: const TextStyle(fontWeight: FontWeight.bold),
                  ),
                ),
                Chip(
                  label: Text(roleLabel, style: const TextStyle(fontSize: 11)),
                  visualDensity: VisualDensity.compact,
                ),
              ],
            ),
            const SizedBox(height: 4),
            Text(
              '${p.peer.environmentId} · ${p.connected ? "WSS" : "Offline"}${p.epoch > 0 || p.seq > 0 ? " · e${p.epoch}/s${p.seq}" : ""}',
              style: Theme.of(context).textTheme.bodySmall,
            ),
            if (quotaPills.isNotEmpty) ...[
              const SizedBox(height: 8),
              Wrap(
                spacing: 6,
                runSpacing: 6,
                children: [
                  for (final pill in quotaPills)
                    Chip(
                      label: Text(pill, style: const TextStyle(fontSize: 11)),
                      visualDensity: VisualDensity.compact,
                    ),
                ],
              ),
            ],
            if (!p.connected) ...[
              const SizedBox(height: 6),
              Row(
                mainAxisAlignment: MainAxisAlignment.end,
                children: [
                  TextButton(
                    onPressed: () async {
                      try {
                        await widget.mesh.reconnectPeer(p.peer.environmentId);
                      } catch (_) {}
                    },
                    child: Text(widget.l10n.reconnectBtn),
                  ),
                  TextButton(
                    onPressed: () => widget.mesh.unpairPeer(p.peer.environmentId),
                    child: Text(widget.l10n.unpairBtn),
                  ),
                ],
              ),
            ],
          ],
        ),
      ),
    );
  }
}
