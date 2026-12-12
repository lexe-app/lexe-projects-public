// The verified line: the cloud home's last check by this device, at the head
// of a chat on it and under its row in the homes list, which opens
// Verification, where the facts are.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show HomeKind, HomeView, HostCheckView, SettingsView;
import 'package:flutter/material.dart';
import 'package:lexe_bot/date_format.dart' as date_format;
import 'package:lexe_bot/style.dart'
    show Fonts, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/components.dart' show seconds;

/// The line's words while the cloud home's host failed a check.
const hostFailed = "The host failed a check";

/// Whether the line shows for the cloud home's last `check`: not before any
/// check, nor after only a development build's pass, which proves nothing. A
/// failure after the last pass shows over it.
bool verifiedShown(HostCheckView check) =>
    check.failed != null || check.passed?.proof != null;

/// What the line says of `check`, which it shows: that the host failed, or by
/// whom, unless `short`, and when it was verified, at `now`.
String verifiedText(HostCheckView check, {bool short = false, DateTime? now}) {
  final passed = check.passed;
  if (check.failed != null || passed == null) return hostFailed;
  final by = short ? "Verified" : "Verified by this device";
  return "$by ${date_format.formatWhenAgo(passed.at, now: now)}";
}

/// The cloud home's last check, from `settings`, for the line of a chat on
/// `home` or of its row: none for a computer, or where the line says nothing.
HostCheckView? verifiedCheck(SettingsView? settings, HomeView? home) {
  final check = settings?.verification.cloudHome;
  if (home?.kind != HomeKind.cloud || check == null) return null;
  return verifiedShown(check) ? check : null;
}

/// The line for `check`, which [verifiedShown]; tapping it opens
/// Verification. A pass's time moves on with the shared [seconds].
class VerifiedLine extends StatelessWidget {
  const VerifiedLine({
    super.key,
    required this.check,
    required this.onTap,
    this.short = false,
  });

  final HostCheckView check;

  /// Opens Verification.
  final VoidCallback onTap;

  /// Without by whom, for a narrow row.
  final bool short;

  @override
  Widget build(BuildContext context) {
    if (this.check.failed != null) return this._line(context, hostFailed);
    return ListenableBuilder(
      listenable: seconds,
      builder: (context, _) =>
          this._line(context, verifiedText(this.check, short: this.short)),
    );
  }

  Widget _line(BuildContext context, String text) {
    final p = LxPalette.of(context);
    final failed = this.check.failed != null;
    final tone = failed ? p.error : p.success;
    // Its own node, named by its words without the mark, so that a row it
    // sits in doesn't take its label and tap.
    return Semantics(
      container: true,
      button: true,
      label: "$text. See what was checked.",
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
                  color: tone.withValues(alpha: 0.15),
                  shape: BoxShape.circle,
                ),
                child: Icon(
                  failed ? LxIcons.close : LxIcons.check,
                  size: 12,
                  color: tone,
                ),
              ),
              const SizedBox(width: Space.s200),
              Flexible(
                child: Text(
                  text,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: Fonts.fontUI.copyWith(
                    fontSize: Fonts.size100,
                    color: failed ? p.error : p.fgSecondary,
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
