import 'package:flutter/material.dart';

import '../l10n/strings.dart';
import '../services/local_store.dart';
import '../services/mesh_client.dart';

class OfflineOutboxBanner extends StatefulWidget {
  final MeshClient mesh;
  final L10n l10n;

  const OfflineOutboxBanner({
    super.key,
    required this.mesh,
    required this.l10n,
  });

  @override
  State<OfflineOutboxBanner> createState() => _OfflineOutboxBannerState();
}

class _OfflineOutboxBannerState extends State<OfflineOutboxBanner> {
  final Set<String> _retryingIds = {};

  Future<void> _retryItem(OutboxItem item) async {
    if (_retryingIds.contains(item.id)) return;
    setState(() => _retryingIds.add(item.id));
    try {
      final peer = widget.mesh.peers
          .where((p) => p.peer.environmentId == item.targetEnvId)
          .firstOrNull;
      if (peer != null && !peer.connected) {
        try {
          await widget.mesh.reconnectPeer(item.targetEnvId);
        } catch (_) {
          // flushOutboxForPeer safely preserves item if still offline
        }
      }
      await widget.mesh.flushOutboxForPeer(item.targetEnvId);
    } finally {
      if (mounted) {
        setState(() => _retryingIds.remove(item.id));
      }
    }
  }

  String _describeItem(OutboxItem item) {
    if (item.kind == 'decide') {
      final action = (item.payload['action'] ?? 'decide').toString();
      final askId = (item.payload['askId'] ?? '').toString();
      final ft = item.fenceToken != null ? ' #${item.fenceToken}' : '';
      return 'decide($action)$ft · $askId';
    }
    final text = (item.payload['text'] ?? '').toString();
    final preview = text.length > 36 ? '${text.substring(0, 36)}…' : text;
    return 'prompt · $preview';
  }

  @override
  Widget build(BuildContext context) {
    final items = widget.mesh.outbox;
    if (items.isEmpty) return const SizedBox.shrink();

    final cs = Theme.of(context).colorScheme;
    return Card(
      margin: const EdgeInsets.only(bottom: 12),
      color: cs.secondaryContainer.withValues(alpha: 0.35),
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                Icon(Icons.outbox_outlined, size: 18, color: cs.primary),
                const SizedBox(width: 8),
                Expanded(
                  child: Text(
                    '${widget.l10n.outboxBannerTitle} · ${widget.l10n.outboxPendingCount(items.length)}',
                    style: const TextStyle(fontWeight: FontWeight.bold),
                  ),
                ),
              ],
            ),
            const SizedBox(height: 8),
            for (final item in items)
              Padding(
                padding: const EdgeInsets.only(top: 6),
                child: Row(
                  children: [
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            '${item.targetEnvId} · ${_describeItem(item)}',
                            style: Theme.of(context).textTheme.bodySmall,
                          ),
                          if (item.lastError != null && item.lastError!.isNotEmpty)
                            Text(
                              item.lastError!,
                              style: TextStyle(fontSize: 11, color: cs.error),
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                            ),
                        ],
                      ),
                    ),
                    TextButton(
                      onPressed: _retryingIds.contains(item.id)
                          ? null
                          : () => _retryItem(item),
                      child: Text(widget.l10n.retryBtn),
                    ),
                    TextButton(
                      onPressed: () => widget.mesh.removeOutboxItem(item.id),
                      child: Text(widget.l10n.discardBtn),
                    ),
                  ],
                ),
              ),
          ],
        ),
      ),
    );
  }
}
