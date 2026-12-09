import 'package:flutter/material.dart';
import '../l10n/strings.dart';
import '../models/contracts.dart';
import '../services/mesh_client.dart';

class CockpitScreen extends StatefulWidget {
  final MeshClient mesh;
  final L10n l10n;

  const CockpitScreen({super.key, required this.mesh, required this.l10n});

  @override
  State<CockpitScreen> createState() => _CockpitScreenState();
}

class _CockpitScreenState extends State<CockpitScreen> {
  String _selectedEnv = 'all';

  @override
  Widget build(BuildContext context) {
    final peers = widget.mesh.peers;
    final allSessions = widget.mesh.allSessions;
    final filtered = _selectedEnv == 'all'
        ? allSessions
        : allSessions.where((s) => s.environmentId == _selectedEnv).toList();
    final running = filtered.where((s) => s.phase == SessionPhase.running || s.phase == SessionPhase.waiting).length;

    return ListView(
      padding: const EdgeInsets.all(16),
      children: [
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
}
