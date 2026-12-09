import 'package:flutter/material.dart';

class MagpiePalette {
  final Color bg;
  final Color surface;
  final Color card;
  final Color border;
  final Color text;
  final Color muted;
  final Color primary;
  final Color ok;
  final Color warn;
  final Color danger;

  const MagpiePalette({
    required this.bg,
    required this.surface,
    required this.card,
    required this.border,
    required this.text,
    required this.muted,
    required this.primary,
    required this.ok,
    required this.warn,
    required this.danger,
  });

  static const obsidian = MagpiePalette(
    bg: Color(0xFF141518),
    surface: Color(0xFF1C1D22),
    card: Color(0xFF21232A),
    border: Color(0x1FFFFFFF),
    text: Color(0xFFF4F4F7),
    muted: Color(0xFF9EA3B0),
    primary: Color(0xFF34D399),
    ok: Color(0xFF34D399),
    warn: Color(0xFFF59E0B),
    danger: Color(0xFFF87171),
  );

  static const ceramic = MagpiePalette(
    bg: Color(0xFFF4F5F8),
    surface: Color(0xFFFFFFFF),
    card: Color(0xFFFFFFFF),
    border: Color(0x14000000),
    text: Color(0xFF141518),
    muted: Color(0xFF646978),
    primary: Color(0xFF059669),
    ok: Color(0xFF10B981),
    warn: Color(0xFFD97706),
    danger: Color(0xFFDC2626),
  );
}

ThemeData buildMagpieTheme(bool dark) {
  final p = dark ? MagpiePalette.obsidian : MagpiePalette.ceramic;
  return ThemeData(
    useMaterial3: true,
    brightness: dark ? Brightness.dark : Brightness.light,
    scaffoldBackgroundColor: p.bg,
    cardColor: p.card,
    colorScheme: ColorScheme(
      brightness: dark ? Brightness.dark : Brightness.light,
      primary: p.primary,
      onPrimary: dark ? Colors.black : Colors.white,
      secondary: p.primary,
      onSecondary: dark ? Colors.black : Colors.white,
      error: p.danger,
      onError: Colors.white,
      surface: p.surface,
      onSurface: p.text,
    ),
    dividerColor: p.border,
  );
}
