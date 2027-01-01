// The opening that an account's first chat starts from, which a new chat's
// page draws as the agent's message, and its quiet line that connects mail.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ConnectableProvider,
        DismissConnectionIntent,
        DrawnOpening,
        Grant,
        HomeView,
        OpeningNewChatView,
        SettingsView;
import 'package:flutter/material.dart';
import 'package:lexe_bot/cfg.dart' as cfg;
import 'package:lexe_bot/connections.dart'
    show ConnectStep, providersOf, saysEnded, startsAgain;
import 'package:lexe_bot/store.dart' show ClientStore, NewChatPicks;
import 'package:lexe_bot/style.dart' show Fonts, FontsOf, LxPalette, Space;
import 'package:lexe_bot/widget/components.dart' show LxLogo, Spinner;
import 'package:lexe_bot/widget/connections.dart'
    show ConnectFlowStatus, ConnectSteps;
import 'package:lexe_bot/widget/ghost.dart' show LxGhost;

/// The opening that a new chat on `home` starts from, if it does.
OpeningNewChatView? openingOf(HomeView? home) => switch (home?.newChat) {
  final OpeningNewChatView opening => opening,
  _ => null,
};

/// What a message from this opening can quote.
DrawnOpening? drawnOpening(HomeView? home) {
  final opening = openingOf(home);
  if (home == null || opening == null) return null;
  return DrawnOpening(
    home: home.id,
    greeting: opening.greeting,
    paragraphs: opening.paragraphs,
  );
}

/// The opening's words, as a reply of the agent's reads: the greeting, bold,
/// with the ghost before it unless the tagged wordmark already shows it. The
/// greeting is the page's heading, which reads itself out with `announced`
/// where the platform takes no announcements.
class OpeningMessage extends StatelessWidget {
  const OpeningMessage({
    super.key,
    required this.opening,
    this.announced = false,
    this.flavor = cfg.flavor,
  });

  final OpeningNewChatView opening;
  final bool announced;
  final String flavor;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final tagged = cfg.flavorTag(this.flavor) != null;
    final body = context.fonts.fontBody.copyWith(color: p.foreground);
    final greeting = body.copyWith(
      fontSize: Fonts.size400,
      fontVariations: [context.fonts.weightSemiBold],
      height: 1.35,
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        if (tagged) ...[
          Center(
            child: LxLogo(size: Fonts.size800, flavor: this.flavor),
          ),
          const SizedBox(height: Space.s400),
        ],
        Semantics(
          header: true,
          liveRegion: this.announced,
          child: Text.rich(
            TextSpan(
              children: [
                if (!tagged)
                  WidgetSpan(
                    alignment: PlaceholderAlignment.baseline,
                    baseline: TextBaseline.alphabetic,
                    child: LxGhost(
                      fontSize: Fonts.size400,
                      color: p.foreground,
                    ),
                  ),
                TextSpan(text: this.opening.greeting),
              ],
            ),
            style: greeting,
            // A widget in the text would split its semantics node.
            semanticsLabel: this.opening.greeting,
          ),
        ),
        for (final paragraph in this.opening.paragraphs) ...[
          const SizedBox(height: Space.s300),
          Text(paragraph, style: body),
        ],
      ],
    );
  }
}

/// The opening's quiet line, `line`, which connects mail to `home`. Pressed,
/// it gives way to the steps, at each provider that connects mail, for mail
/// alone, once what the home can connect is known; once mail is connected,
/// the client starts the account's first chat. A flow already running on the
/// home shows in its place.
class ConnectLine extends StatefulWidget {
  const ConnectLine({
    super.key,
    required this.home,
    required this.settings,
    required this.line,
    required this.opening,
    required this.picks,
    required this.store,
  });

  final HomeView home;

  /// As [ConnectSteps.settings].
  final SettingsView? settings;
  final String line;
  final DrawnOpening opening;
  final ValueGetter<NewChatPicks> picks;
  final ClientStore store;

  @override
  State<ConnectLine> createState() => _ConnectLineState();
}

class _ConnectLineState extends State<ConnectLine> {
  /// The line was pressed.
  bool open = false;

  /// The step before a sign-in, while it shows.
  ConnectStep? step;

  void show(ConnectStep? step) {
    final home = this.widget.home;
    if (step != null && saysEnded(home.connect.flow)) {
      this.widget.store.dispatch(DismissConnectionIntent(home: home.id));
    }
    this.setState(() => this.step = step);
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final shown = this.widget;
    final home = shown.home;
    final flow = home.connect.flow;
    bool current() =>
        shown.store.sendHold(null) == null &&
        drawnOpening(shown.store.selectedHome) == shown.opening &&
        openingOf(shown.store.selectedHome)?.connect == shown.line;

    // A finished flow may be from Settings. Only a press here asks for mail.
    if (!this.open && startsAgain(flow)) {
      return TextButton(
        onPressed: () => this.setState(() => this.open = true),
        style: TextButton.styleFrom(
          foregroundColor: p.fgSecondary,
          padding: EdgeInsets.zero,
          textStyle: context.fonts.fontUI.copyWith(height: 1.4),
          alignment: Alignment.centerLeft,
        ),
        child: Text(this.widget.line),
      );
    }

    final (providers, why) = providersOf(home);
    final quiet = context.fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size200,
      height: 1.35,
    );
    final mail = [
      for (final p in providers ?? const <ConnectableProvider>[])
        if (p.grants.contains(Grant.mail))
          ConnectableProvider(provider: p.provider, grants: const [Grant.mail]),
    ];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (flow != null)
          ConnectFlowStatus(
            current: current,
            home: home.id,
            flow: flow,
            store: this.widget.store,
          ),
        if (startsAgain(flow)) ...[
          if (flow != null) const SizedBox(height: Space.s300),
          if (why != null)
            Text(why, style: quiet)
          else if (providers == null)
            Row(
              children: [
                const Spinner(),
                const SizedBox(width: Space.s200),
                Flexible(
                  child: Text('Checking what you can connect…', style: quiet),
                ),
              ],
            )
          else
            ConnectSteps(
              current: current,
              home: home.id,
              settings: this.widget.settings,
              providers: mail,
              step: this.step,
              show: this.show,
              store: this.widget.store,
              firstChat: (
                opening: this.widget.opening,
                picks: this.widget.picks,
              ),
              reveal: true,
            ),
        ],
      ],
    );
  }
}
