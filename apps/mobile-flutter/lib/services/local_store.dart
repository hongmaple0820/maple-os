import 'dart:convert';
import 'dart:io';

import '../models/contracts.dart';

class StoredIdentity {
  final String seedHex;
  final String publicKeyHex;

  const StoredIdentity({
    required this.seedHex,
    required this.publicKeyHex,
  });

  factory StoredIdentity.fromJson(Map<String, dynamic> j) => StoredIdentity(
        seedHex: (j['seedHex'] ?? '').toString(),
        publicKeyHex: (j['publicKeyHex'] ?? '').toString(),
      );

  Map<String, dynamic> toJson() => {
        'seedHex': seedHex,
        'publicKeyHex': publicKeyHex,
      };
}

class SyncCursor {
  final int epoch;
  final int seq;

  const SyncCursor({
    required this.epoch,
    required this.seq,
  });

  factory SyncCursor.fromJson(Map<String, dynamic> j) => SyncCursor(
        epoch: (j['epoch'] as num?)?.toInt() ?? 0,
        seq: (j['seq'] as num?)?.toInt() ?? 0,
      );

  Map<String, dynamic> toJson() => {
        'epoch': epoch,
        'seq': seq,
      };
}

class OutboxItem {
  final String id;
  final String targetEnvId;
  final String kind; // 'decide' | 'prompt'
  final int? fenceToken;
  final String idempotencyKey;
  final Map<String, dynamic> payload;
  final int createdAt;
  final int attempts;
  final String? lastError;

  const OutboxItem({
    required this.id,
    required this.targetEnvId,
    required this.kind,
    this.fenceToken,
    required this.idempotencyKey,
    required this.payload,
    required this.createdAt,
    this.attempts = 0,
    this.lastError,
  });

  OutboxItem copyWith({
    int? attempts,
    String? lastError,
    bool clearLastError = false,
  }) =>
      OutboxItem(
        id: id,
        targetEnvId: targetEnvId,
        kind: kind,
        fenceToken: fenceToken,
        idempotencyKey: idempotencyKey,
        payload: payload,
        createdAt: createdAt,
        attempts: attempts ?? this.attempts,
        lastError: clearLastError ? null : (lastError ?? this.lastError),
      );

  factory OutboxItem.fromJson(Map<String, dynamic> j) => OutboxItem(
        id: (j['id'] ?? '').toString(),
        targetEnvId: (j['targetEnvId'] ?? '').toString(),
        kind: (j['kind'] ?? 'decide').toString(),
        fenceToken: (j['fenceToken'] as num?)?.toInt(),
        idempotencyKey: (j['idempotencyKey'] ?? '').toString(),
        payload: j['payload'] is Map
            ? Map<String, dynamic>.from(j['payload'] as Map)
            : const <String, dynamic>{},
        createdAt: (j['createdAt'] as num?)?.toInt() ?? 0,
        attempts: (j['attempts'] as num?)?.toInt() ?? 0,
        lastError: j['lastError']?.toString(),
      );

  Map<String, dynamic> toJson() => {
        'id': id,
        'targetEnvId': targetEnvId,
        'kind': kind,
        if (fenceToken != null) 'fenceToken': fenceToken,
        'idempotencyKey': idempotencyKey,
        'payload': payload,
        'createdAt': createdAt,
        'attempts': attempts,
        if (lastError != null) 'lastError': lastError,
      };
}

/// Pure-Dart atomic JSON persistence store (`dart:io` + `dart:convert`), zero Gradle plugin dependencies.
class MobileLocalStore {
  final Directory? _explicitBaseDir;
  Directory? _resolvedDir;

  MobileLocalStore({Directory? baseDir}) : _explicitBaseDir = baseDir;

  Directory get baseDir => _resolvedDir ??= _resolveBaseDir();

  static Directory _resolveDefaultTempDir() =>
      Directory('${Directory.systemTemp.path}${Platform.pathSeparator}magpie_deck_mobile');

  Directory _resolveBaseDir() {
    if (_explicitBaseDir != null) {
      return _explicitBaseDir;
    }
    if (Platform.isAndroid) {
      final pkg = _readAndroidPackageName();
      if (pkg != null && pkg.isNotEmpty) {
        for (final root in ['/data/user/0/$pkg/files', '/data/data/$pkg/files']) {
          try {
            final rootDir = Directory(root);
            if (rootDir.existsSync()) {
              final target = Directory('$root/magpie_deck_mobile');
              target.createSync(recursive: true);
              return target;
            }
          } catch (_) {
            // Try next candidate or fallback to systemTemp.
          }
        }
      }
    }
    return _resolveDefaultTempDir();
  }

  static String? _readAndroidPackageName() {
    try {
      final cmdline = File('/proc/self/cmdline');
      if (!cmdline.existsSync()) return null;
      final raw = cmdline.readAsStringSync();
      final pkg = raw.split('\x00').first.trim();
      if (pkg.isEmpty || pkg.contains('/') || pkg.contains(' ')) return null;
      return pkg;
    } catch (_) {
      return null;
    }
  }

  File get _identityFile => File('${baseDir.path}${Platform.pathSeparator}identity.json');
  File get _peersFile => File('${baseDir.path}${Platform.pathSeparator}peers.json');
  File get _syncStateFile => File('${baseDir.path}${Platform.pathSeparator}sync_state.json');
  File get _outboxFile => File('${baseDir.path}${Platform.pathSeparator}outbox.json');

  void ensureInitializedSync() {
    if (!baseDir.existsSync()) {
      baseDir.createSync(recursive: true);
    }
  }

  Future<void> ensureInitialized() async {
    ensureInitializedSync();
  }

  void _writeAtomicSync(File target, Object? data) {
    ensureInitializedSync();
    final tmp = File(
      '${target.path}.tmp.$pid.${DateTime.now().microsecondsSinceEpoch}',
    );
    try {
      tmp.writeAsStringSync(jsonEncode(data), flush: true);
      tmp.renameSync(target.path);
    } catch (e) {
      try {
        if (tmp.existsSync()) tmp.deleteSync();
      } catch (_) {}
      rethrow;
    }
  }

  dynamic _readJsonSync(File file) {
    if (!file.existsSync()) return null;
    try {
      final raw = file.readAsStringSync();
      if (raw.trim().isEmpty) return null;
      return jsonDecode(raw);
    } catch (_) {
      return null;
    }
  }

  StoredIdentity? loadIdentitySync() {
    final decoded = _readJsonSync(_identityFile);
    if (decoded is! Map) return null;
    final parsed = StoredIdentity.fromJson(Map<String, dynamic>.from(decoded));
    if (parsed.seedHex.isEmpty || parsed.publicKeyHex.isEmpty) return null;
    return parsed;
  }

  Future<StoredIdentity?> loadIdentity() async => loadIdentitySync();

  void saveIdentitySync(StoredIdentity identity) {
    _writeAtomicSync(_identityFile, identity.toJson());
  }

  Future<void> saveIdentity(StoredIdentity identity) async => saveIdentitySync(identity);

  List<PairingPayloadModel> loadPeersSync() {
    final decoded = _readJsonSync(_peersFile);
    if (decoded is! List) return const [];
    final out = <PairingPayloadModel>[];
    for (final entry in decoded) {
      if (entry is Map) {
        final peer = PairingPayloadModel.fromJson(Map<String, dynamic>.from(entry));
        if (peer.environmentId.isNotEmpty) {
          out.add(peer);
        }
      }
    }
    return out;
  }

  Future<List<PairingPayloadModel>> loadPeers() async => loadPeersSync();

  void savePeersSync(List<PairingPayloadModel> peers) {
    _writeAtomicSync(_peersFile, peers.map((p) => p.toJson()).toList());
  }

  Future<void> savePeers(List<PairingPayloadModel> peers) async => savePeersSync(peers);

  Map<String, SyncCursor> loadSyncStateSync() {
    final decoded = _readJsonSync(_syncStateFile);
    if (decoded is! Map) return {};
    final out = <String, SyncCursor>{};
    decoded.forEach((key, value) {
      if (value is Map) {
        out[key.toString()] = SyncCursor.fromJson(Map<String, dynamic>.from(value));
      }
    });
    return out;
  }

  Future<Map<String, SyncCursor>> loadSyncState() async => loadSyncStateSync();

  void saveSyncStateSync(Map<String, SyncCursor> state) {
    final map = <String, dynamic>{};
    state.forEach((k, v) => map[k] = v.toJson());
    _writeAtomicSync(_syncStateFile, map);
  }

  Future<void> saveSyncState(Map<String, SyncCursor> state) async => saveSyncStateSync(state);

  List<OutboxItem> loadOutboxSync() {
    final decoded = _readJsonSync(_outboxFile);
    if (decoded is! List) return const [];
    final out = <OutboxItem>[];
    for (final entry in decoded) {
      if (entry is Map) {
        final item = OutboxItem.fromJson(Map<String, dynamic>.from(entry));
        if (item.id.isNotEmpty && item.targetEnvId.isNotEmpty) {
          out.add(item);
        }
      }
    }
    return out;
  }

  Future<List<OutboxItem>> loadOutbox() async => loadOutboxSync();

  void saveOutboxSync(List<OutboxItem> items) {
    _writeAtomicSync(_outboxFile, items.map((i) => i.toJson()).toList());
  }

  Future<void> saveOutbox(List<OutboxItem> items) async => saveOutboxSync(items);
}
