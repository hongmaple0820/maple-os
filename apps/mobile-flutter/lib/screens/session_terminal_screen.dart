import 'dart:async';
import 'package:flutter/material.dart';
import 'package:xterm/xterm.dart';
import '../l10n/strings.dart';
import '../services/mesh_client.dart';

class SessionTerminalScreen extends StatefulWidget {
  final MeshClient mesh;
  final L10n l10n;

  const SessionTerminalScreen({super.key, required this.mesh, required this.l10n});

  @override
  State<SessionTerminalScreen> createState() => _SessionTerminalScreenState();
}

class _SessionTerminalScreenState extends State<SessionTerminalScreen> {
  final Terminal _terminal = Terminal(maxLines: 2000);
  final TextEditingController _inputCtrl = TextEditingController();
  StreamSubscription<Map<String, dynamic>>? _ptySub;
  String? _selectedSessionId;
  String? _activePtyId;
  String? _activePtyEnvId;

  @override
  void initState() {
    super.initState();
    _terminal.write('Magpie Deck Remote Session & PTY Console ready.\r\n');
    _ptySub = widget.mesh.ptyOutputs.listen((ev) {
      if (ev['ptyId'] == _activePtyId && ev['envId'] == _activePtyEnvId) {
        _terminal.write(ev['text']?.toString() ?? '');
      }
    });
    _terminal.onOutput = (data) {
      if (_activePtyId != null && _activePtyEnvId != null) {
        widget.mesh.sendPtyInput(
          environmentId: _activePtyEnvId!,
          ptyId: _activePtyId!,
          data: data,
        );
      }
    };
    _terminal.onResize = (width, height, pixelWidth, pixelHeight) {
      if (_activePtyId != null && _activePtyEnvId != null) {
        widget.mesh.resizePty(
          environmentId: _activePtyEnvId!,
          ptyId: _activePtyId!,
          cols: width,
          rows: height,
        );
      }
    };
  }

  @override
  void dispose() {
    _ptySub?.cancel();
    _inputCtrl.dispose();
    super.dispose();
  }

  void _sendRaw(String seq) {
    if (_activePtyId != null && _activePtyEnvId != null) {
      widget.mesh.sendPtyInput(
        environmentId: _activePtyEnvId!,
        ptyId: _activePtyId!,
        data: seq,
      );
      return;
    }
    _terminal.textInput(seq);
  }

  Future<void> _connectRemotePty() async {
    final sessions = widget.mesh.allSessions;
    final target = sessions.where((s) => s.id == _selectedSessionId).firstOrNull ?? sessions.firstOrNull;
    final envId = target?.environmentId ?? widget.mesh.peers.firstOrNull?.peer.environmentId;
    if (envId == null) {
      _terminal.write('\r\n< error: no paired PC peer connected\r\n');
      return;
    }
    final cwd = (target != null && target.projectPath.isNotEmpty) ? target.projectPath : '.';
    try {
      final res = await widget.mesh.spawnRemotePty(environmentId: envId, cwd: cwd);
      if (res['ok'] == true && res['ptyId'] != null) {
        setState(() {
          _activePtyEnvId = envId;
          _activePtyId = res['ptyId'] as String;
        });
        _terminal.write('\r\n< attached remote PTY $_activePtyId on $envId ($cwd)\r\n');
      } else {
        _terminal.write('\r\n< PTY refused: ${res['error'] ?? 'unknown'}\r\n');
      }
    } catch (e) {
      _terminal.write('\r\n< PTY error: $e\r\n');
    }
  }

  void _disconnectRemotePty() {
    if (_activePtyId != null && _activePtyEnvId != null) {
      widget.mesh.killRemotePty(environmentId: _activePtyEnvId!, ptyId: _activePtyId!);
      _terminal.write('\r\n< closed remote PTY $_activePtyId\r\n');
    }
    setState(() {
      _activePtyId = null;
      _activePtyEnvId = null;
    });
  }

  Future<void> _dispatchLine(String txt) async {
    if (_activePtyId != null && _activePtyEnvId != null) {
      widget.mesh.sendPtyInput(
        environmentId: _activePtyEnvId!,
        ptyId: _activePtyId!,
        data: '$txt\r',
      );
      return;
    }
    final sessions = widget.mesh.allSessions;
    final target = sessions.where((s) => s.id == _selectedSessionId).firstOrNull ?? sessions.firstOrNull;
    if (target == null) {
      _sendRaw('$txt\r');
      return;
    }
    _terminal.write('\r\n> [${target.hostLabel}/${target.client}] $txt\r\n');
    try {
      final res = await widget.mesh.sendSessionReply(session: target, text: txt);
      _terminal.write('< ${res['state'] ?? 'ok'} (${res['messageId'] ?? res['reason'] ?? ''})\r\n');
    } catch (e) {
      _terminal.write('< error: $e\r\n');
    }
  }

  @override
  Widget build(BuildContext context) {
    final sessions = widget.mesh.allSessions;
    final quickKeys = <(String, String)>[
      ('Ctrl+C', '\x03'),
      ('Tab', '\t'),
      ('Esc', '\x1b'),
      ('↑', '\x1b[A'),
      ('↓', '\x1b[B'),
      ('y', 'y\r'),
      ('n', 'n\r'),
    ];

    return Column(
      children: [
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
          child: Row(
            children: [
              Expanded(
                child: Text(
                  _activePtyId != null
                      ? 'PTY: $_activePtyId @ $_activePtyEnvId'
                      : 'Channel Reply Mode',
                  style: Theme.of(context).textTheme.bodySmall,
                ),
              ),
              if (_activePtyId == null)
                FilledButton.tonal(
                  onPressed: _connectRemotePty,
                  child: const Text('Connect PTY'),
                )
              else
                OutlinedButton(
                  onPressed: _disconnectRemotePty,
                  child: const Text('Close PTY'),
                ),
            ],
          ),
        ),
        if (sessions.isNotEmpty)
          SingleChildScrollView(
            scrollDirection: Axis.horizontal,
            padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 4),
            child: Row(
              children: [
                for (final s in sessions) ...[
                  ChoiceChip(
                    label: Text('${s.hostLabel}·${s.client}: ${s.title.isEmpty ? s.id : s.title}'),
                    selected: (_selectedSessionId ?? sessions.first.id) == s.id,
                    onSelected: (_) => setState(() => _selectedSessionId = s.id),
                  ),
                  const SizedBox(width: 6),
                ],
              ],
            ),
          ),
        Expanded(
          child: TerminalView(_terminal, autofocus: false),
        ),
        Container(
          padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 6),
          color: Theme.of(context).cardColor,
          child: Column(
            children: [
              SingleChildScrollView(
                scrollDirection: Axis.horizontal,
                child: Row(
                  children: [
                    for (final k in quickKeys)
                      Padding(
                        padding: const EdgeInsets.only(right: 6),
                        child: ActionChip(
                          label: Text(k.$1),
                          onPressed: () => _sendRaw(k.$2),
                        ),
                      ),
                  ],
                ),
              ),
              const SizedBox(height: 6),
              Row(
                children: [
                  Expanded(
                    child: TextField(
                      controller: _inputCtrl,
                      decoration: InputDecoration(
                        hintText: widget.l10n.terminalHint,
                        isDense: true,
                        border: const OutlineInputBorder(),
                      ),
                    ),
                  ),
                  const SizedBox(width: 8),
                  FilledButton(
                    onPressed: () {
                      final txt = _inputCtrl.text.trim();
                      if (txt.isEmpty) return;
                      _inputCtrl.clear();
                      _dispatchLine(txt);
                    },
                    child: Text(widget.l10n.sendBtn),
                  ),
                ],
              ),
            ],
          ),
        ),
      ],
    );
  }
}
