// The line that says Cloud's server failed this device's last check, at the
// head of a chat on it and under a new chat's home chooser, which opens
// Verification, where it says why.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show HomeKind, HomeView, SettingsView;
import 'package:flutter/material.dart';
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxIcons, LxPalette, LxRadius, Space;

/// What the line says.
const hostFailedText = "Cloud's server failed a check";

/// Whether `home` is the cloud home and its host failed this device's last
/// check, as `settings` have it. A pass is the common state, so nothing
/// outside Settings says it.
bool hostFailed(SettingsView? settings, HomeView? home) =>
    home?.kind == HomeKind.cloud &&
    settings?.verification.cloudHome.failed != null;

/// The line, which opens Verification on a tap.
class HostFailedLine extends StatelessWidget {
  const HostFailedLine({super.key, required this.onTap});

  /// Opens Verification.
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final style = context.fonts.fontUI.copyWith(
      fontSize: Fonts.size100,
      color: p.error,
    );
    // Its own node, named by its words without the mark, so that a row it
    // sits in doesn't take its label and tap.
    return Semantics(
      container: true,
      button: true,
      label: "$hostFailedText. See why",
      onTap: this.onTap,
      excludeSemantics: true,
      child: InkWell(
        onTap: this.onTap,
        borderRadius: BorderRadius.circular(LxRadius.r200),
        child: Padding(
          padding: const EdgeInsets.symmetric(vertical: Space.s100),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Container(
                width: 16,
                height: 16,
                decoration: BoxDecoration(
                  color: p.error.withValues(alpha: 0.15),
                  shape: BoxShape.circle,
                ),
                child: Icon(LxIcons.close, size: 12, color: p.error),
              ),
              const SizedBox(width: Space.s200),
              Flexible(
                child: Text.rich(
                  TextSpan(
                    text: "$hostFailedText. ",
                    children: const [
                      TextSpan(
                        text: "See why",
                        style: TextStyle(decoration: TextDecoration.underline),
                      ),
                    ],
                  ),
                  style: style,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
