// Small widgets that the screens share.

import 'dart:async' show Timer, unawaited;
import 'dart:math' show max, min;
import 'dart:ui' as ui show Gradient;

import 'package:app_rs_dart/ffi/app_rs.dart' as rs;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart' show Pays;
import 'package:flutter/cupertino.dart' show CupertinoScrollBehavior;
import 'package:flutter/foundation.dart'
    show defaultTargetPlatform, visibleForTesting;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderProxyBox;
import 'package:flutter/semantics.dart' show SemanticsService;
import 'package:flutter/services.dart'
    show Clipboard, ClipboardData, HardwareKeyboard, LogicalKeyboardKey;
import 'package:lexe_bot/cfg.dart' as cfg;
import 'package:lexe_bot/date_format.dart' show formatWaited;
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxBreakpoints, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/ghost.dart' show LxGhost;
import 'package:lexe_bot/widget/notices.dart' show NoticeDialog, noticeSender;

/// Desktop platforms: pointer, hover, keyboard shortcuts and a menu bar.
bool get isDesktop => switch (defaultTargetPlatform) {
  TargetPlatform.macOS ||
  TargetPlatform.windows ||
  TargetPlatform.linux => true,
  _ => false,
};

/// Gives a phone action a 44-point target without enlarging its icon.
const phoneIconTarget = ButtonStyle(
  minimumSize: WidgetStatePropertyAll(Size.square(44)),
  visualDensity: VisualDensity.standard,
  tapTargetSize: MaterialTapTargetSize.shrinkWrap,
);

/// Apple's platforms, whose shortcuts use Command where others use Control.
bool get isApple => switch (defaultTargetPlatform) {
  TargetPlatform.macOS || TargetPlatform.iOS => true,
  _ => false,
};

/// Where the app's user pays for the plan and extra credits. A store lets an
/// app sell what it unlocks by the store's own billing alone, so on iOS that
/// is Apple's In-App Purchase, and in the builds for Google Play and the Mac
/// App Store ([forStore]), which sell nothing, the web.
Pays get pays => switch (defaultTargetPlatform) {
  TargetPlatform.iOS => Pays.throughApple,
  _ when forStore => Pays.elsewhere,
  _ => Pays.here,
};

/// Whether the app takes a payment here, by card or wallet.
bool get takesPayment => pays == Pays.here;

/// Whether this is a store's build, Google Play's or the Mac App Store's,
/// as [cfg.googlePlay] and [cfg.macAppStore] say; tests set it.
@visibleForTesting
bool forStore = cfg.googlePlay || cfg.macAppStore;

/// Whether the step before an account's first use on a device shows here.
/// No platform shows it now, though iOS did last. Its page stays for a store
/// that requires the step.
bool get asksModelConsent => defaultTargetPlatform == modelConsentPlatform;

/// The platform that shows that step, if any; tests set it.
@visibleForTesting
TargetPlatform? modelConsentPlatform;

/// Copies `text`, and says so.
Future<void> copyText(BuildContext context, String text, {String? what}) async {
  final show = noticeSender(context);
  await Clipboard.setData(ClipboardData(text: text));
  show(
    SnackBar(
      content: Text("${what ?? "Text"} copied"),
      duration: const Duration(seconds: 2),
      width: isDesktop ? 280 : null,
    ),
    replace: true,
  );
}

/// Reads `message` to a screen reader, where the platform takes
/// announcements. Elsewhere, as on Android, a live region that shows it is
/// read instead, as a field's error is.
void announce(BuildContext context, String message) {
  if (!MediaQuery.supportsAnnounceOf(context)) return;
  unawaited(
    SemanticsService.sendAnnouncement(
      View.of(context),
      message,
      TextDirection.ltr,
    ),
  );
}

/// An account number without the spaces that group it, `1234567894`, as it
/// leaves the app.
String bareAccountNumber(String number) => number.replaceAll(RegExp(r"\s"), "");

/// An account number, shown in the core's groups, `1234 567 894`. The text
/// holds the digits alone, and the gaps are drawn as letter spacing, so
/// that a selection copies the number bare.
class AccountNumber extends StatelessWidget {
  const AccountNumber(this.number, {super.key, this.style});

  /// As the core gives it, its groups set apart by spaces.
  final String number;
  final TextStyle? style;

  @override
  Widget build(BuildContext context) {
    final style = DefaultTextStyle.of(context).style.merge(this.style);
    return SelectableText.rich(
      spacedGroups(context, this.number.trim().split(RegExp(r"\s+")), style),
      semanticsLabel: this.number,
    );
  }
}

/// `groups` of digits, in tabular figures and a space apart, though the text
/// holds no spaces. Each group but the last ends in letter spacing.
TextSpan spacedGroups(
  BuildContext context,
  List<String> groups,
  TextStyle style,
) {
  style = style.copyWith(fontFeatures: [Fonts.featTabularNumbers]);

  // Letter spacing isn't scaled with the text, so the gap is a space's width
  // as the text scaler draws it.
  final space = TextPainter(
    text: TextSpan(text: " ", style: style),
    textDirection: TextDirection.ltr,
    textScaler: MediaQuery.textScalerOf(context),
  )..layout();
  final gap = space.width;
  space.dispose();

  return TextSpan(
    style: style,
    children: [
      for (final group in groups.take(groups.length - 1)) ...[
        TextSpan(text: group.substring(0, group.length - 1)),
        TextSpan(
          text: group.substring(group.length - 1),
          style: TextStyle(letterSpacing: gap),
        ),
      ],
      TextSpan(text: groups.last),
    ],
  );
}

/// The ghost and name, with a deployment tag on staging and dev.
class LxLogo extends StatelessWidget {
  const LxLogo({
    super.key,
    this.size = Fonts.size500,
    this.flavor = cfg.flavor,
  });

  final double size;
  final String flavor;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final tag = cfg.flavorTag(this.flavor);
    final logo = Text.rich(
      TextSpan(
        children: [
          WidgetSpan(
            alignment: PlaceholderAlignment.baseline,
            baseline: TextBaseline.alphabetic,
            child: LxGhost(fontSize: this.size, color: p.foreground),
          ),
          const TextSpan(text: "lexe.bot"),
          if (tag != null)
            WidgetSpan(
              alignment: PlaceholderAlignment.middle,
              child: _FlavorTag(tag, size: this.size),
            ),
        ],
      ),
      style: context.fonts.fontLogo.copyWith(
        fontSize: this.size,
        color: p.foreground,
      ),
    );

    // Read the name and tag as one label, without the decorative ghost.
    return Semantics(
      label: tag == null ? "lexe.bot" : "lexe.bot $tag",
      excludeSemantics: true,
      child: tag == null ? logo : FittedBox(fit: BoxFit.scaleDown, child: logo),
    );
  }
}

/// The pill beside [LxLogo], sized to match the web wordmark.
class _FlavorTag extends StatelessWidget {
  const _FlavorTag(this.tag, {required this.size});

  final String tag;

  /// The wordmark's font size.
  final double size;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final fontSize = 0.6 * this.size;
    return Container(
      margin: EdgeInsets.only(left: 0.3 * this.size),
      padding: EdgeInsets.symmetric(
        horizontal: 0.5 * fontSize,
        vertical: 0.2 * fontSize,
      ),
      decoration: BoxDecoration(
        color: p.link,
        borderRadius: BorderRadius.circular(fontSize),
      ),
      child: Text(
        this.tag,
        // WidgetSpan already scales the whole pill with the name.
        textScaler: TextScaler.noScaling,
        style: context.fonts.fontUI.copyWith(
          fontSize: fontSize,
          height: 1.0,
          color: p.background,
          fontVariations: [context.fonts.weightSemiBold],
        ),
      ),
    );
  }
}

/// Asks to be sure of an act that can't be undone: `body`, under `title` if
/// it has one, with `cancel`, focused, so Enter takes it, and `action`, in
/// the error color. True once confirmed. With `settles`, it closes by itself
/// once that gives an answer.
Future<bool> confirmForGood(
  BuildContext context, {
  String? title,
  required String body,
  String cancel = "Cancel",
  required String action,
  Settles<bool>? settles,
}) async {
  final p = LxPalette.of(context);
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (context) => SelfAnswering(
      settles: settles,
      child: AppAlertDialog(
        title: title == null ? null : Text(title),
        // Untitled, it is the question.
        content: DialogWords(
          body,
          color: title == null ? p.foreground : p.fgSecondary,
        ),
        actions: [
          TextButton(
            autofocus: true,
            onPressed: () => Navigator.of(context).pop(false),
            child: Text(cancel),
          ),
          FilledButton(
            onPressed: () => Navigator.of(context).pop(true),
            style: forGoodFilled(p),
            child: Text(action),
          ),
        ],
      ),
    ),
  );
  return confirmed ?? false;
}

/// The style of a dialog's button that does what can't be undone. Focus, a
/// pointer and a press each tint the red, one over the other, so they tint it
/// away from the label's color, for a label that stays readable.
ButtonStyle forGoodFilled(LxPalette p) => FilledButton.styleFrom(
  backgroundColor: p.error,
  foregroundColor: p.background,
  overlayColor: p.foreground,
  minimumSize: const Size(96, 44),
);

/// An alert with room for its text and controls at accessibility text sizes.
class AppAlertDialog extends StatefulWidget {
  const AppAlertDialog({
    super.key,
    required this.actions,
    this.actionsOverflowButtonSpacing,
    this.actionsOverflowDirection,
    required this.content,
    this.insetPadding,
    this.pinActions = false,
    this.title,
  });

  final List<Widget> actions;
  final double? actionsOverflowButtonSpacing;
  final VerticalDirection? actionsOverflowDirection;
  final Widget content;
  final EdgeInsets? insetPadding;
  final bool pinActions;
  final Widget? title;

  static bool usesLargeText(BuildContext context) =>
      MediaQuery.textScalerOf(context).scale(Fonts.size500) > 40;

  static bool shortAboveKeyboard(BuildContext context) {
    final keyboard = MediaQuery.viewInsetsOf(context).bottom;
    final height = MediaQuery.sizeOf(context).height;
    return usesLargeText(context) && keyboard > 0 && height - keyboard < 540;
  }

  @override
  State<AppAlertDialog> createState() => _AppAlertDialogState();
}

class _AppAlertDialogState extends State<AppAlertDialog> {
  /// The actions' height once laid out, as wide under the content as in it.
  double actionsHeight = 0;

  /// The room under which pinned actions give up theirs around them, at large
  /// text.
  static const double _tight = 280;

  /// The room that a field of two lines needs, with its label over it.
  static double _fieldRoom(BuildContext context) {
    final theme = Theme.of(context);
    double line(TextStyle? style) =>
        textHeight(context, "", style: style, maxWidth: double.infinity);
    return line(context.fonts.fontUI.copyWith(fontSize: Fonts.size100)) +
        Space.s100 +
        2 * line(theme.textTheme.bodyLarge) +
        (theme.inputDecorationTheme.contentPadding?.vertical ?? 0);
  }

  /// The room at each side of the content, in line with the title's, which an
  /// [AlertDialog] narrows from 24 to 8 as the text doubles.
  static double _side(BuildContext context) {
    final scale = MediaQuery.textScalerOf(context).scale(14) / 14;
    return 24 - 16 * (scale.clamp(1, 2) - 1);
  }

  /// Keeps the focused field in view, with its label where both fit.
  bool _reveal(ScrollMetricsNotification notification) {
    final enlarged = MediaQuery.textScalerOf(this.context).scale(1) > 1;
    final keyboard = MediaQuery.viewInsetsOf(this.context).bottom;
    if (!enlarged || keyboard == 0 || notification.depth != 0) return false;

    // The dialog keeps shrinking after Flutter first reveals the caret.
    final field = FocusManager.instance.primaryFocus?.context;
    if (field == null ||
        field.findAncestorWidgetOfExactType<EditableText>() == null ||
        field.findAncestorStateOfType<_AppAlertDialogState>() != this) {
      return false;
    }
    var shown = field;
    field.visitAncestorElements((element) {
      if (element.widget is! WordedField) return element != this.context;
      final height = element.size?.height ?? double.infinity;
      if (height <= notification.metrics.viewportDimension) shown = element;
      return false;
    });
    unawaited(Scrollable.ensureVisible(shown, alignment: 0.5));
    return false;
  }

  @override
  Widget build(BuildContext context) =>
      NotificationListener<ScrollMetricsNotification>(
        onNotification: this._reveal,
        // Clears the keyboard as a Dialog would, but out here, so that what
        // the dialog shows goes by the room it has while the keyboard moves.
        child: AnimatedPadding(
          padding: MediaQuery.viewInsetsOf(context),
          duration: const Duration(milliseconds: 100),
          curve: Curves.decelerate,
          child: MediaQuery.removeViewInsets(
            context: context,
            removeLeft: true,
            removeTop: true,
            removeRight: true,
            removeBottom: true,
            child: LayoutBuilder(
              builder: (context, constraints) =>
                  this._dialog(context, constraints.maxHeight),
            ),
          ),
        ),
      );

  /// The dialog in `room`, its height with the margins around it.
  Widget _dialog(BuildContext context, double room) {
    final largeText = AppAlertDialog.usesLargeText(context);
    final pinned = this.widget.pinActions;
    final insetPadding =
        this.widget.insetPadding ??
        (largeText
            ? const EdgeInsets.symmetric(horizontal: 8, vertical: 4)
            // Pinned actions may fill the room above a keyboard.
            : pinned
            ? const EdgeInsets.symmetric(horizontal: 40, vertical: 4)
            : const EdgeInsets.symmetric(horizontal: 40, vertical: 24));
    final actionsPadding = largeText
        ? pinned && room < _tight
              ? const EdgeInsets.symmetric(horizontal: 12)
              : const EdgeInsets.fromLTRB(12, 4, 12, 8)
        : const EdgeInsets.fromLTRB(24, 0, 24, 24);

    // Under the content, the actions must leave it room for a field.
    final left =
        room -
        insetPadding.vertical -
        actionsPadding.vertical -
        this.actionsHeight;
    final scrollActions = !pinned && left < _fieldRoom(context);
    final actions = Measured(
      onHeight: (height) {
        if (!this.mounted || height == this.actionsHeight) return;
        this.setState(() => this.actionsHeight = height);
      },
      child: OverflowBar(
        alignment: MainAxisAlignment.end,
        spacing: 8,
        overflowAlignment: OverflowBarAlignment.end,
        overflowDirection:
            this.widget.actionsOverflowDirection ?? VerticalDirection.down,
        overflowSpacing: this.widget.actionsOverflowButtonSpacing ?? 0,
        children: [
          for (final action in this.widget.actions)
            _RoomyButtons.action(context, action),
        ],
      ),
    );
    return _RoomyButtons(
      child: AlertDialog(
        title: this.widget.title,
        titleTextStyle: largeText
            ? DialogTheme.of(
                context,
              ).titleTextStyle?.copyWith(fontSize: Fonts.size300)
            : null,
        titlePadding: largeText
            ? const EdgeInsets.fromLTRB(24, 16, 24, 0)
            : null,
        // Its sides are below, apart for the content and for the actions.
        contentPadding: largeText
            ? const EdgeInsets.symmetric(vertical: 12)
            : const EdgeInsets.only(top: 16, bottom: 24),
        insetPadding: insetPadding,
        clipBehavior: Clip.antiAlias,
        actionsPadding: actionsPadding,
        scrollable: true,
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: EdgeInsets.symmetric(horizontal: _side(context)),
              child: _HeightUnasked(child: this.widget.content),
            ),
            if (scrollActions)
              Padding(
                padding: EdgeInsets.fromLTRB(
                  actionsPadding.left,
                  Space.s300,
                  actionsPadding.right,
                  0,
                ),
                child: actions,
              ),
          ],
        ),
        actions: scrollActions ? null : [actions],
      ),
    );
  }
}

/// Gives the buttons in `child` labels that keep their words whole, and their
/// room above and below at any text size.
class _RoomyButtons extends StatelessWidget {
  const _RoomyButtons({required this.child});

  final Widget child;

  /// `style` with `padding`, and a label that keeps its words whole.
  static ButtonStyle _roomy(ButtonStyle? style, EdgeInsets padding) =>
      ButtonStyle(
        foregroundBuilder: (context, _, label) => switch (label) {
          Text(:final data?, :final style, :final textAlign) => WholeWords(
            data,
            style: style,
            textAlign: textAlign,
          ),
          _ => label ?? const SizedBox.shrink(),
        },
        padding: WidgetStatePropertyAll(padding),
      ).merge(style);

  /// `action`, one of a dialog's buttons at its foot, with that room if it is
  /// a text button.
  static Widget action(BuildContext context, Widget action) => TextButtonTheme(
    data: TextButtonThemeData(
      style: _roomy(
        TextButtonTheme.of(context).style,
        const EdgeInsets.symmetric(horizontal: Space.s300, vertical: 13),
      ),
    ),
    child: action,
  );

  @override
  Widget build(BuildContext context) {
    // What is left of a button 44 points tall beside its label.
    const padding = EdgeInsets.symmetric(horizontal: Space.s500, vertical: 14);
    return FilledButtonTheme(
      data: FilledButtonThemeData(
        style: _roomy(FilledButtonTheme.of(context).style, padding),
      ),
      child: OutlinedButtonTheme(
        data: OutlinedButtonThemeData(
          style: _roomy(OutlinedButtonTheme.of(context).style, padding),
        ),
        child: this.child,
      ),
    );
  }
}

/// `child`, whose height `onHeight` hears after each frame that changed it.
class Measured extends SingleChildRenderObjectWidget {
  const Measured({super.key, required this.onHeight, required super.child});

  final ValueChanged<double> onHeight;

  @override
  RenderObject createRenderObject(BuildContext context) =>
      RenderMeasured(this.onHeight);

  @override
  void updateRenderObject(BuildContext context, RenderMeasured renderObject) =>
      renderObject.onHeight = this.onHeight;
}

class RenderMeasured extends RenderProxyBox {
  RenderMeasured(this.onHeight);

  ValueChanged<double> onHeight;
  double? told;

  @override
  void performLayout() {
    super.performLayout();
    final height = this.size.height;
    if (height == this.told) return;
    this.told = height;
    WidgetsBinding.instance.addPostFrameCallback((_) => this.onHeight(height));
  }
}

/// An alert's content, which the alert asks how wide it is, and along the way
/// how tall, though its width doesn't depend on that. This answers for the
/// height, which a [LayoutBuilder] in the content can't.
class _HeightUnasked extends SingleChildRenderObjectWidget {
  const _HeightUnasked({required Widget super.child});

  @override
  RenderObject createRenderObject(BuildContext context) =>
      _RenderHeightUnasked();
}

class _RenderHeightUnasked extends RenderProxyBox {
  @override
  double computeMinIntrinsicHeight(double width) => 0;

  @override
  double computeMaxIntrinsicHeight(double width) => 0;
}

/// A form dialog with padded actions and a smaller heading at large text.
class FieldDialog extends StatelessWidget {
  const FieldDialog({
    super.key,
    required this.content,
    this.insetPadding,
    required this.onSubmit,
    this.pinActions = false,
    required this.submitLabel,
    required this.title,
  });

  final Widget content;
  final EdgeInsets? insetPadding;
  final VoidCallback onSubmit;
  final bool pinActions;
  final String submitLabel;
  final String title;

  @override
  Widget build(BuildContext context) {
    return AppAlertDialog(
      title: Text(this.title),
      insetPadding: this.insetPadding,
      pinActions: this.pinActions,
      content: this.content,
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          style: TextButton.styleFrom(
            padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 15),
            tapTargetSize: MaterialTapTargetSize.shrinkWrap,
            visualDensity: VisualDensity.standard,
          ),
          child: const Text("Cancel"),
        ),
        FilledButton(
          onPressed: this.onSubmit,
          style: FilledButton.styleFrom(
            minimumSize: const Size(96, 44),
            padding: const EdgeInsets.symmetric(
              horizontal: Space.s500,
              vertical: 14,
            ),
            tapTargetSize: MaterialTapTargetSize.shrinkWrap,
            visualDensity: VisualDensity.standard,
          ),
          child: Text(this.submitLabel),
        ),
      ],
    );
  }
}

/// What a dialog says, `text`, as wide as a dialog's text goes.
class DialogWords extends StatelessWidget {
  const DialogWords(this.text, {super.key, required this.color});

  final String text;
  final Color color;

  @override
  Widget build(BuildContext context) => SizedBox(
    width: 380,
    child: Text(
      this.text,
      style: context.fonts.fontUI.copyWith(color: this.color, height: 1.4),
    ),
  );
}

/// What answers a dialog without its user: once `on` tells of a change after
/// which `answer` gives one, the dialog closes with its value.
typedef Settles<T> = ({Listenable on, ({T? value})? Function() answer});

/// A dialog, `child`, which `settles` may answer, if given.
class SelfAnswering<T> extends StatefulWidget {
  const SelfAnswering({super.key, required this.settles, required this.child});

  final Settles<T>? settles;
  final Widget child;

  @override
  State<SelfAnswering<T>> createState() => _SelfAnsweringState<T>();
}

class _SelfAnsweringState<T> extends State<SelfAnswering<T>> {
  @override
  void initState() {
    super.initState();
    this.widget.settles?.on.addListener(this.check);
    // What it asks may have settled before it showed.
    WidgetsBinding.instance.addPostFrameCallback((_) => this.check());
  }

  @override
  void dispose() {
    this.widget.settles?.on.removeListener(this.check);
    super.dispose();
  }

  void check() {
    if (!this.mounted) return;
    final route = ModalRoute.of<T>(this.context);
    // Its user answered it, and it is on its way out.
    if (route == null || !route.isActive) return;
    final answer = this.widget.settles?.answer();
    if (answer == null) return;
    final navigator = Navigator.of(this.context);
    if (route.isCurrent) return navigator.pop(answer.value);
    // Another dialog came over it, which stays.
    navigator.removeRoute(route, answer.value);
  }

  @override
  Widget build(BuildContext context) => this.widget.child;
}

/// A Settings card’s inset, including its outline.
const double cardPadding = 25;

/// A card's title, in its type.
TextStyle cardTitleStyle(BuildContext context) => context.fonts.fontUI.copyWith(
  color: LxPalette.of(context).foreground,
  fontVariations: [context.fonts.weightSemiBold],
  letterSpacing: -0.24,
);

/// Sets the type and spacing of content inside a Settings card.
class InCard extends InheritedWidget {
  InCard({super.key, required Widget child})
    : super(child: _CardTiles(child: child));

  /// Whether `context` is in a card.
  static bool of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<InCard>() != null;

  /// `margin`, or none in a card.
  static EdgeInsets margin(BuildContext context, EdgeInsets margin) =>
      of(context) ? EdgeInsets.zero : margin;

  /// The weight of a label or a notice's title: bold, but not in a card,
  /// whose own title alone is.
  static FontVariation labelWeight(BuildContext context) =>
      of(context) ? context.fonts.weightMedium : context.fonts.weightSemiBold;

  @override
  bool updateShouldNotify(InCard old) => false;
}

/// Sets a card's words, fields and tiles in its type, a tile as tall as its
/// words.
class _CardTiles extends StatelessWidget {
  const _CardTiles({required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final theme = Theme.of(context);
    final text = theme.textTheme;
    const even = TextStyle(letterSpacing: 0);
    return Theme(
      // The styles that a field, or a box with ink of its own, starts from.
      data: theme.copyWith(
        textTheme: text.copyWith(
          bodyLarge: text.bodyLarge?.merge(even),
          bodyMedium: text.bodyMedium?.merge(even),
          bodySmall: text.bodySmall?.merge(even),
        ),
      ),
      child: ListTileTheme.merge(
        contentPadding: EdgeInsets.zero,
        minVerticalPadding: 0,
        minTileHeight: 0,
        titleTextStyle: context.fonts.fontUI.copyWith(
          color: p.foreground,
          fontSize: Fonts.size200,
          height: 1.5,
        ),
        child: DefaultTextStyle.merge(
          style: even,
          child: _PageTheme(
            theme: theme,
            tiles: ListTileTheme.of(context),
            child: this.child,
          ),
        ),
      ),
    );
  }
}

/// Gives a dialog opened from a card the page's themes: a dialog takes on
/// those around what opens it, and the card's are for the card alone.
class _PageTheme extends InheritedTheme {
  const _PageTheme({
    required this.theme,
    required this.tiles,
    required super.child,
  });

  final ThemeData theme;
  final ListTileThemeData tiles;

  @override
  Widget wrap(BuildContext context, Widget child) => Theme(
    data: this.theme,
    child: ListTileTheme(data: this.tiles, child: child),
  );

  @override
  bool updateShouldNotify(_PageTheme old) =>
      old.theme != this.theme || old.tiles != this.tiles;
}

/// Opens the page `page` builds: pushed on a phone, and in a dialog on a
/// wide screen, which `page` is told, as a dialog closes where a page goes
/// back. The dialog is `width` wide, by the window's width.
Future<void> openPage(
  BuildContext context,
  Widget Function(bool inDialog) page, {
  double Function(double window) width = _dialogWidth,
}) {
  final wide = MediaQuery.sizeOf(context).width >= LxBreakpoints.wide;
  if (!wide) {
    return Navigator.of(
      context,
    ).push(MaterialPageRoute(builder: (_) => page(false)));
  }
  final notices = NoticeDialog();
  return showDialog<void>(
    context: context,
    routeSettings: notices,
    builder: (context) => Dialog(
      clipBehavior: Clip.antiAlias,
      child: ConstrainedBox(
        constraints: BoxConstraints(
          maxWidth: width(MediaQuery.sizeOf(context).width),
          maxHeight: MediaQuery.sizeOf(context).height * 0.85,
        ),
        child: Builder(
          // Read the insets already adjusted by Dialog.
          builder: (context) => MediaQuery.removePadding(
            context: context,
            removeTop: true,
            child: ScaffoldMessenger(key: notices.messenger, child: page(true)),
          ),
        ),
      ),
    ),
  );
}

double _dialogWidth(double window) => 620;

/// What a page adds at its sides in a dialog, past its tiles' and labels' own
/// padding, so that it isn't cramped there.
const EdgeInsets dialogMargin = EdgeInsets.symmetric(horizontal: Space.s400);

/// `bar` with its title and buttons set in by `margin`, in line with a page
/// set in by the same.
PreferredSizeWidget insetAppBar(AppBar bar, EdgeInsets margin) => PreferredSize(
  preferredSize: bar.preferredSize,
  child: Padding(padding: margin, child: bar),
);

/// The body of a single page: a scrollable column of `body`, at most
/// [LxBreakpoints.mobile] wide and centered, and an optional `bottom`, such as
/// the page's buttons, which fills what is left of the viewport and sits at
/// its bottom, clear of the system's insets. From the Lexe app.
class ScrollableSinglePageBody extends StatelessWidget {
  const ScrollableSinglePageBody({
    super.key,
    required this.body,
    this.useFullWidth = false,
    this.padding = const EdgeInsets.symmetric(horizontal: Space.s600),
    this.margin = EdgeInsets.zero,
    this.bottom,
    this.bottomPadding = const EdgeInsets.only(bottom: Space.s600),
    this.lazy = true,
  });

  final List<Widget> body;

  /// Always the full width, as in a dialog, whose width the screen's doesn't
  /// tell.
  final bool useFullWidth;

  /// Around what scrolls, scrollbar and all.
  final EdgeInsets padding;

  /// Within what scrolls, so that it scrolls from its margins too, and its
  /// scrollbar stays at the edge.
  final EdgeInsets margin;

  final Widget? bottom;
  final EdgeInsets bottomPadding;

  /// Builds each of `body` only as it nears the view. Otherwise all of it is
  /// built at once, so that any of it can scroll itself into view.
  final bool lazy;

  @override
  Widget build(BuildContext context) {
    const maxWidth = LxBreakpoints.mobile;

    // Centers the page at most `maxWidth` wide.
    final width = MediaQuery.sizeOf(context).width;
    final innerPadding = this.useFullWidth || width <= maxWidth
        ? EdgeInsets.zero
        : EdgeInsets.symmetric(horizontal: 0.5 * (width - maxWidth));

    // Keeps the bottom widgets clear of system insets, like Android's
    // navigation bar, which edge-to-edge pages draw underneath.
    final bottomInset = MediaQuery.paddingOf(context).bottom;
    final bottomPadding = this.bottomPadding.copyWith(
      bottom: max(this.bottomPadding.bottom, bottomInset + Space.s200),
    );

    final bottom = this.bottom;
    final slivers = <Widget>[
      if (this.lazy)
        SliverList.list(children: this.body)
      else
        SliverToBoxAdapter(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: this.body,
          ),
        ),
      if (bottom != null)
        SliverFillRemaining(
          hasScrollBody: false,
          child: Align(
            alignment: Alignment.bottomCenter,
            child: Padding(padding: bottomPadding, child: bottom),
          ),
        ),
    ];

    return Padding(
      padding: this.padding,
      child: CustomScrollView(
        primary: true,
        scrollBehavior: const CupertinoScrollBehavior(),
        slivers: [
          for (final sliver in slivers)
            SliverPadding(
              padding: innerPadding + this.margin,
              sliver: this.useFullWidth
                  ? sliver
                  : SliverConstrainedCrossAxis(
                      maxExtent: maxWidth,
                      sliver: sliver,
                    ),
            ),
        ],
      ),
    );
  }
}

/// A page's title, beneath the app bar. From the Lexe app.
class HeadingText extends StatelessWidget {
  const HeadingText({
    super.key,
    required this.text,
    this.padding = const EdgeInsets.only(top: Space.s400, bottom: Space.s200),
  });

  final String text;
  final EdgeInsets padding;

  @override
  Widget build(BuildContext context) => Padding(
    padding: this.padding,
    child: Text(
      this.text,
      style: context.fonts.fontUI.copyWith(
        color: LxPalette.of(context).foreground,
        fontSize: Fonts.size600,
        fontVariations: [context.fonts.weightMedium],
        letterSpacing: -0.5,
        height: 1.0,
      ),
    ),
  );
}

/// What a page is for, beneath its [HeadingText]. From the Lexe app.
class SubheadingText extends StatelessWidget {
  const SubheadingText({super.key, required this.text});

  final String text;

  @override
  Widget build(BuildContext context) => Text(
    this.text,
    style: context.fonts.fontUI.copyWith(
      color: LxPalette.of(context).fgSecondary,
      fontSize: Fonts.size300,
      height: 1.2,
    ),
  );
}

/// Centers `child`, at most `maxWidth` wide.
class ReadableWidth extends StatelessWidget {
  const ReadableWidth({
    super.key,
    this.maxWidth = Space.readableWidth,
    required this.child,
  });

  final double maxWidth;
  final Widget child;

  @override
  Widget build(BuildContext context) => Center(
    child: ConstrainedBox(
      constraints: BoxConstraints(maxWidth: this.maxWidth),
      child: this.child,
    ),
  );
}

/// A small heading over a section of a list.
class SectionLabel extends StatelessWidget {
  const SectionLabel(this.label, {super.key, this.trailing});

  final String label;
  final Widget? trailing;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Padding(
      padding: const EdgeInsets.fromLTRB(
        Space.s400,
        Space.s400,
        Space.s300,
        Space.s200,
      ),
      child: OverflowBar(
        alignment: MainAxisAlignment.spaceBetween,
        overflowSpacing: Space.s100,
        children: [
          Text(
            this.label,
            style: context.fonts.fontUI.copyWith(
              color: p.fgSecondary,
              fontSize: Fonts.size100,
              letterSpacing: 0.4,
              fontVariations: [context.fonts.weightSemiBold],
            ),
          ),
          ?this.trailing,
        ],
      ),
    );
  }
}

/// The label above a group of settings or controls.
class PartTitle extends StatelessWidget {
  const PartTitle(this.title, {super.key});

  final String title;

  @override
  Widget build(BuildContext context) {
    final inCard = InCard.of(context);
    return Text(
      this.title,
      style: context.fonts.fontUI.copyWith(
        color: LxPalette.of(context).foreground,
        fontSize: inCard ? Fonts.size200 : Fonts.size100,
        fontVariations: [context.fonts.weightSemiBold],
        letterSpacing: inCard ? -0.21 : null,
      ),
    );
  }
}

/// A heading above controls in a Settings detail.
class PartHeading extends StatelessWidget {
  const PartHeading(this.title, {super.key});

  final String title;

  @override
  Widget build(BuildContext context) => Semantics(
    header: true,
    child: InCard.of(context)
        ? Padding(
            padding: const EdgeInsets.only(bottom: Space.s200),
            child: Text(
              this.title,
              style: context.fonts.fontUI.copyWith(
                color: LxPalette.of(context).foreground,
                fontSize: Fonts.size200,
                fontVariations: [context.fonts.weightMedium],
                height: 1.5,
              ),
            ),
          )
        : Padding(
            padding: const EdgeInsets.fromLTRB(
              Space.s400,
              Space.s200,
              Space.s400,
              0,
            ),
            child: PartTitle(this.title),
          ),
  );
}

/// A line of explanation or a warning beside a control.
class Description extends StatelessWidget {
  const Description(this.text, {super.key, this.color, this.intro = false});

  final String text;
  final Color? color;
  final bool intro;

  @override
  Widget build(BuildContext context) => Text(
    this.text,
    style: hintStyle(context, intro: this.intro).copyWith(
      color: this.color,
      // The page's own, which a tile's subtitle doesn't inherit.
      letterSpacing: Theme.of(context).textTheme.bodyMedium?.letterSpacing,
    ),
  );
}

/// What a [Description] is set in.
TextStyle hintStyle(BuildContext context, {bool intro = false}) {
  final inCard = InCard.of(context);
  return context.fonts.fontUI.copyWith(
    color: LxPalette.of(context).fgSecondary,
    fontSize: inCard && !intro ? Fonts.size100 : Fonts.size200,
    height: inCard ? 1.5 : 1.35,
  );
}

/// A paragraph's longest unbroken word and its width without wrapping, at
/// `textScaler` or the person's own text size.
({double word, double line}) textWidths(
  BuildContext context,
  String text, {
  TextStyle? style,
  TextScaler? textScaler,
}) {
  final painter = _painter(context, text, style, textScaler)..layout();
  final widths = (
    word: painter.minIntrinsicWidth,
    line: painter.maxIntrinsicWidth,
  );
  painter.dispose();
  return widths;
}

/// How tall a paragraph is within `maxWidth`, at the person's own text size.
double textHeight(
  BuildContext context,
  String text, {
  TextStyle? style,
  required double maxWidth,
}) {
  final painter = _painter(context, text, style, null)
    ..layout(maxWidth: maxWidth);
  final height = painter.height;
  painter.dispose();
  return height;
}

/// Whether each text's longest word fits on a line `width` points wide.
bool fitsWords(
  BuildContext context,
  double width,
  List<(String, TextStyle)> texts,
) => texts.every((text) {
  final (words, style) = text;
  return textWidths(context, words, style: style).word.ceil() <= width;
});

/// The scaler that shrinks `text` just enough for its longest word to fit on a
/// line `width` points wide, or null where the word fits as it is.
TextScaler? wordScaler(
  BuildContext context,
  double width,
  String text, {
  TextStyle? style,
}) {
  final size = DefaultTextStyle.of(context).style.merge(style).fontSize;
  final word = textWidths(context, text, style: style).word;
  if (size == null || width >= word || width <= 0) return null;
  return TextScaler.linear(
    MediaQuery.textScalerOf(context).scale(size) /
        size *
        // Leave room for the paragraph's pixel rounding.
        (width - 1).clamp(0, width) /
        word,
  );
}

/// A small `mark`, `width` points wide, and `gap` from it, `child`. The child
/// goes under the mark where a column beside the mark would split one of its
/// words and the full width would not: `fits` says, as by [fitsWords], whether
/// a width holds them whole. A child that `shrinks` a word too long for it goes
/// under the mark for that word too, to shrink it the least.
class Marked extends StatelessWidget {
  const Marked({
    super.key,
    required this.mark,
    required this.width,
    required this.gap,
    required this.fits,
    required this.child,
    this.align = CrossAxisAlignment.start,
    this.shrinks = false,
  });

  final Widget mark;
  final double width;
  final double gap;
  final bool Function(double width) fits;
  final Widget child;

  /// How the mark and the child stand beside each other.
  final CrossAxisAlignment align;
  final bool shrinks;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, room) {
      final full = room.maxWidth;
      if (this.fits(full - this.width - this.gap) ||
          !this.shrinks && !this.fits(full)) {
        return Row(
          crossAxisAlignment: this.align,
          spacing: this.gap,
          children: [
            this.mark,
            Expanded(child: this.child),
          ],
        );
      }
      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [this.mark, this.child],
      );
    },
  );
}

/// Measures `text` as `context` would draw it, to be disposed of.
TextPainter _painter(
  BuildContext context,
  String text,
  TextStyle? style,
  TextScaler? textScaler,
) => TextPainter(
  text: TextSpan(
    text: text,
    style: DefaultTextStyle.of(context).style.merge(style),
  ),
  textDirection: Directionality.of(context),
  locale: Localizations.maybeLocaleOf(context),
  textScaler: textScaler ?? MediaQuery.textScalerOf(context),
);

/// Wraps at word boundaries, reducing the type only when a word cannot fit
/// even on a line of its own.
class WholeWords extends StatelessWidget {
  const WholeWords(this.text, {super.key, this.style, this.textAlign});

  final String text;
  final TextStyle? style;
  final TextAlign? textAlign;

  @override
  Widget build(BuildContext context) => _Intrinsics(
    painter: (maxWidth) => _painter(
      context,
      this.text,
      this.style,
      wordScaler(context, maxWidth, this.text, style: this.style),
    ),
    child: LayoutBuilder(
      builder: (context, constraints) => Text(
        this.text,
        style: this.style,
        textAlign: this.textAlign,
        textScaler: wordScaler(
          context,
          constraints.maxWidth,
          this.text,
          style: this.style,
        ),
      ),
    ),
  );
}

/// Wraps the email addresses in a label, and the `host` it names, between
/// their parts, preserving the label for semantics and `find.text`.
///
/// A line ends after a separator of an address's local part, after its `@`
/// or before a dot of its domain, and after a domain's hyphen only where the
/// words around it don't fit on a line together. The type shrinks until the
/// longest part fits, but not below [_smallest]. Only a part too long even
/// then is split, each line filled in turn.
class AddressText extends StatelessWidget {
  const AddressText(
    this.label, {
    super.key,
    this.host,
    this.maxHeight = double.infinity,
    this.style,
    this.textAlign,
  });

  final String label;

  /// The name of a server in the label.
  final String? host;

  /// The type shrinks to keep within this height too, down to the same size.
  final double maxHeight;
  final TextStyle? style;
  final TextAlign? textAlign;

  static final _email = RegExp(r'([^\s@]+@)([^\s@]+)');

  // Where a part ends. Separators in a row stay together, and one at either
  // end of a name stays with the letters beside it.
  static final _localEnd = RegExp(r'(?<=[^.+_@-][.+_-]+)(?=[^.+_@-])');
  static final _domainEnd = RegExp(r'(?<=[^.])(?=\.[^.])');
  static final _hyphenEnd = RegExp(r'(?<=[^.-]-+)(?=[^.-])');
  static final _separators = RegExp(r'[.+_@-]+$');

  static bool containsAddress(String label) => _email.hasMatch(label);

  /// The parts of the address or the host that `match` found, each as the
  /// words between its domain's hyphens.
  static List<List<String>> _parts(Match match) {
    final local = match[1];
    final domain = match[2] ?? match[0]!;
    return [
      if (local != null)
        for (final part in local.split(_localEnd)) [part],
      for (final part in domain.split(_domainEnd)) part.split(_hyphenEnd),
    ];
  }

  /// The smallest type for a `size` that the person's setting scales: three
  /// quarters of body text at that setting, which fits a part of 12 letters
  /// in a Settings row on a phone 320 points wide. Never below standard text.
  static double _smallest(TextScaler scaler, double size) => min(
    scaler.scale(size),
    max(size, scaler.scale(min(size, Fonts.size200)) * 0.75),
  );

  /// Keeps a line from ending inside `part`.
  static String _joined(String part) => part.characters.join("\u2060");

  /// `part` in pieces that each fill a line, the last keeping its letter
  /// before the separators it ends in.
  static List<String> _split(String part, bool Function(String) fits) {
    final end = 1 + (_separators.stringMatch(part)?.length ?? 0);
    final pieces = <String>[];
    var rest = part.characters;
    while (rest.length > end && !fits(rest.string)) {
      var length = rest.length - end;
      while (length > 1 && !fits(rest.take(length).string)) {
        length--;
      }
      pieces.add(rest.take(length).string);
      rest = rest.skip(length);
    }
    return pieces..add(rest.string);
  }

  @override
  Widget build(BuildContext context) {
    final host = this.host;
    final pattern = host == null
        ? _email
        : RegExp("${_email.pattern}|${RegExp.escape(host)}");
    final words = [
      for (final match in pattern.allMatches(this.label))
        for (final part in _parts(match)) ...part,
    ];
    if (words.isEmpty) {
      return Text(this.label, style: this.style, textAlign: this.textAlign);
    }

    return _Intrinsics(
      painter: (_) => _painter(context, this.label, this.style, null),
      child: LayoutBuilder(
        builder: (context, constraints) =>
            this._fitted(context, constraints.maxWidth, pattern, words),
      ),
    );
  }

  /// The label within `maxWidth`, broken between the parts of what `pattern`
  /// finds in it, whose `words` a line may not split.
  Widget _fitted(
    BuildContext context,
    double maxWidth,
    RegExp pattern,
    List<String> words,
  ) {
    final scaler = MediaQuery.textScalerOf(context);
    final size =
        DefaultTextStyle.of(context).style.merge(this.style).fontSize ??
        kDefaultFontSize;
    final smallest = _smallest(scaler, size);
    var drawn = scaler.scale(size);
    TextScaler drawnScaler() => TextScaler.linear(drawn / size);
    double width(String text) => textWidths(
      context,
      _joined(text),
      style: this.style,
      textScaler: drawnScaler(),
    ).line;
    bool fits(String text) => width(text).ceilToDouble() <= maxWidth;

    String wrapped() => this.label.replaceAllMapped(
      pattern,
      (match) => [
        for (final part in _parts(match))
          if (fits(part.join()))
            part.join()
          else
            for (final word in part) ..._split(word, fits),
      ].map(_joined).join("\u200b"),
    );
    bool tooTall(String text) {
      if (this.maxHeight.isInfinite) return false;
      final painter = _painter(context, text, this.style, drawnScaler())
        ..layout(maxWidth: maxWidth);
      final height = painter.height;
      painter.dispose();
      return height >= this.maxHeight;
    }

    // Leave room for the paragraph's pixel rounding. Spacing between letters
    // doesn't shrink with them, so one pass may not do.
    while (drawn > smallest && !words.every(fits)) {
      final longest = words.map(width).reduce(max);
      drawn = max(smallest, drawn * (maxWidth - 1) / longest);
    }
    var text = wrapped();
    while (drawn > smallest && tooTall(text)) {
      drawn = max(smallest, drawn * 0.97);
      text = wrapped();
    }
    return Text.rich(
      TextSpan(text: text, semanticsLabel: this.label),
      style: this.style,
      textAlign: this.textAlign,
      textScaler: drawnScaler(),
    );
  }
}

/// Answers for the intrinsic and the dry size of its child, which a
/// [LayoutBuilder] can't, with those of the text that `painter` measures
/// within a width. A dialog that scrolls asks for the one, and [Balanced] for
/// the other.
class _Intrinsics extends SingleChildRenderObjectWidget {
  const _Intrinsics({required this.painter, required Widget super.child});

  final TextPainter Function(double maxWidth) painter;

  @override
  RenderObject createRenderObject(BuildContext context) =>
      _RenderIntrinsics(this.painter);

  @override
  void updateRenderObject(
    BuildContext context,
    _RenderIntrinsics renderObject,
  ) => renderObject
    ..painter = this.painter
    ..markNeedsLayout();
}

class _RenderIntrinsics extends RenderProxyBox {
  _RenderIntrinsics(this.painter);

  TextPainter Function(double maxWidth) painter;

  /// What `read` says of the text, laid out within `maxWidth`.
  T measure<T>(
    T Function(TextPainter) read, {
    double maxWidth = double.infinity,
  }) {
    final painter = this.painter(maxWidth)..layout(maxWidth: maxWidth);
    final measured = read(painter);
    painter.dispose();
    return measured;
  }

  @override
  double computeMinIntrinsicWidth(double height) =>
      this.measure((text) => text.minIntrinsicWidth);

  @override
  double computeMaxIntrinsicWidth(double height) =>
      this.measure((text) => text.maxIntrinsicWidth);

  @override
  double computeMinIntrinsicHeight(double width) =>
      this.measure((text) => text.height, maxWidth: width);

  @override
  double computeMaxIntrinsicHeight(double width) =>
      this.computeMinIntrinsicHeight(width);

  @override
  Size computeDryLayout(BoxConstraints constraints) => constraints.constrain(
    this.measure((text) => text.size, maxWidth: constraints.maxWidth),
  );
}

/// A card's button, smaller than a page's: the answers to an approval, and
/// the ways to connect mail or calendar.
ButtonStyle smallButton(BuildContext context) => ButtonStyle(
  minimumSize: const WidgetStatePropertyAll(Size(84, 38)),
  // The most that leaves a button with a 16-point icon at its least height.
  // A desktop's compact density takes 8 off both.
  padding: WidgetStatePropertyAll(
    EdgeInsets.symmetric(horizontal: Space.s400, vertical: isDesktop ? 15 : 11),
  ),
  textStyle: WidgetStatePropertyAll(
    context.fonts.fontButton.copyWith(fontSize: Fonts.size200),
  ),
  shape: WidgetStatePropertyAll(
    RoundedRectangleBorder(borderRadius: BorderRadius.circular(LxRadius.r300)),
  ),
);

/// [smallButton], or in a card [smallOutlined], the one size of small button
/// there.
ButtonStyle smallButtonOf(BuildContext context) => InCard.of(context)
    ? smallOutlined(context, touchTarget: true)
    : smallButton(context);

/// `style` for a button disabled while its work goes on, whose label stays as
/// easy to read as any text.
ButtonStyle busyButton(BuildContext context, [ButtonStyle? style]) =>
    ButtonStyle(
      foregroundColor: WidgetStatePropertyAll(LxPalette.of(context).foreground),
      // The label would fade from its usual color, which the fill now has.
      animationDuration: Duration.zero,
    ).merge(style);

/// A small, steady spinner.
class Spinner extends StatelessWidget {
  const Spinner({super.key, this.size = 14.0, this.color, this.label});

  final double size;
  final Color? color;

  /// What a screen reader says of it, where no text beside it does.
  final String? label;

  @override
  Widget build(BuildContext context) => SizedBox.square(
    dimension: this.size,
    child: CircularProgressIndicator(
      strokeWidth: this.size / 7.0,
      color: this.color ?? LxPalette.of(context).fgSecondary,
      semanticsLabel: this.label,
    ),
  );
}

/// `label`, and after 5 s how long it has waited since `since` (unix ms by
/// this device's clock), kept current each second: "Thinking · 12 s", or
/// with no label "12 s" and nothing before then.
class Waited extends StatelessWidget {
  const Waited({
    super.key,
    required this.label,
    required this.since,
    required this.builder,
  });

  final String? label;

  /// None for a label with no clock.
  final int? since;

  /// The widget that shows the label's text.
  final Widget Function(String text) builder;

  @override
  Widget build(BuildContext context) {
    final since = this.since;
    if (since == null) return this._show(this.label);
    return ListenableBuilder(
      listenable: seconds,
      builder: (context, _) => this._show(waitedLabel(this.label, since)),
    );
  }

  Widget _show(String? text) =>
      text == null ? const SizedBox.shrink() : this.builder(text);
}

/// `label`, and how long it has waited at `now` since `since`, once that
/// shows.
String? waitedLabel(String? label, int since, {DateTime? now}) {
  final waited = formatWaited(since, now: now);
  if (waited == null) return label;
  return label == null ? waited : "$label · $waited";
}

/// Ticks each second while anything listens: one timer, however many clocks
/// show, such as [Waited]'s.
final Listenable seconds = _Seconds();

class _Seconds extends ChangeNotifier {
  Timer? timer;

  @override
  void addListener(VoidCallback listener) {
    super.addListener(listener);
    this.timer ??= Timer.periodic(
      const Duration(seconds: 1),
      (_) => this.notifyListeners(),
    );
  }

  @override
  void removeListener(VoidCallback listener) {
    super.removeListener(listener);
    if (this.hasListeners) return;
    this.timer?.cancel();
    this.timer = null;
  }
}

/// A thin bar filled to `value` from 0 to 1, in the warning color while `warn`.
class UsageBar extends StatelessWidget {
  const UsageBar({
    super.key,
    required this.value,
    required this.label,
    this.warn = false,
  });

  final double value;

  /// What it measures, for a screen reader.
  final String label;
  final bool warn;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return LinearProgressIndicator(
      value: this.value,
      minHeight: 8,
      borderRadius: BorderRadius.circular(4),
      color: this.warn ? p.warning : p.foreground,
      backgroundColor: p.sunken,
      semanticsLabel: this.label,
    );
  }
}

/// A small outlined button's style, for an action beside a line of text.
ButtonStyle smallOutlined(
  BuildContext context, {
  bool touchTarget = false,
}) => OutlinedButton.styleFrom(
  minimumSize: touchTarget ? const Size(56, 44) : _smallSize,
  padding: touchTarget
      ? const EdgeInsets.symmetric(horizontal: Space.s300, vertical: Space.s400)
      : _smallPadding,
  visualDensity: touchTarget ? VisualDensity.standard : VisualDensity.compact,
  tapTargetSize: touchTarget ? MaterialTapTargetSize.shrinkWrap : null,
  textStyle: context.fonts.fontButton.copyWith(fontSize: Fonts.size100),
);

/// A small filled button's style, for the main action beside outlined ones.
ButtonStyle smallFilled(BuildContext context) => FilledButton.styleFrom(
  minimumSize: _smallSize,
  padding: _smallPadding,
  visualDensity: VisualDensity.compact,
  textStyle: context.fonts.fontButton.copyWith(fontSize: Fonts.size100),
);

/// A small text button's style, in `color` if not the text's, for an action
/// beside filled or outlined ones, or one that needs no edge.
ButtonStyle smallText(BuildContext context, {Color? color}) =>
    TextButton.styleFrom(
      foregroundColor: color,
      minimumSize: _smallSize,
      padding: _smallPadding,
      visualDensity: VisualDensity.compact,
      textStyle: context.fonts.fontButton.copyWith(fontSize: Fonts.size100),
    );

const _smallSize = Size(56, 32);

/// The compact density takes 8 off the room over and under a label, and off
/// [_smallSize].
const _smallPadding = EdgeInsets.symmetric(
  horizontal: Space.s300,
  vertical: 14,
);

/// A warning's box: `child` beside the warning's icon, bordered in its color.
class WarningCallout extends StatelessWidget {
  const WarningCallout({super.key, required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Container(
      padding: const EdgeInsets.all(Space.s300),
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(LxRadius.r300),
        border: Border.all(color: p.warning),
      ),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Padding(
            padding: const EdgeInsets.only(top: 2),
            child: Icon(LxIcons.warning, size: 18, color: p.warning, fill: 1),
          ),
          const SizedBox(width: Space.s200),
          Expanded(child: this.child),
        ],
      ),
    );
  }
}

/// A line of text in the error color, with an icon.
class ErrorLine extends StatelessWidget {
  const ErrorLine(this.message, {super.key});

  final String message;

  static const double _icon = 18;

  /// How far in the message starts, past the icon.
  static const double indent = _icon + Space.s200;
  static TextStyle text(BuildContext context) =>
      context.fonts.fontUI.copyWith(fontSize: Fonts.size200, height: 1.35);

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Icon(LxIcons.error, size: _icon, color: p.error, fill: 1),
        const SizedBox(width: Space.s200),
        Expanded(
          child: Text(
            this.message,
            style: text(context).copyWith(color: p.error),
          ),
        ),
      ],
    );
  }
}

/// An [ErrorLine] with a button beside it, or under it where the button would
/// leave the message too narrow to read: less than its longest word, or than
/// three of its average words.
class ErrorWithButton extends StatelessWidget {
  const ErrorWithButton({
    super.key,
    required this.message,
    this.line,
    required this.label,
    this.labelStyle,
    required this.button,
    this.gap = Space.s200,
  });

  final String message;

  /// Draws the message in place of an [ErrorLine] alone.
  final Widget? line;

  /// The button's name, in the style that the button draws it in: a full-size
  /// button's if null.
  final String label;
  final TextStyle? labelStyle;

  /// Makes the button around its label.
  final Widget Function(Widget label) button;

  /// Between the message and a button beside it.
  final double gap;

  @override
  Widget build(BuildContext context) {
    final message = this.line ?? ErrorLine(this.message);
    final button = this.button(Text(this.label));
    return LayoutBuilder(
      builder: (context, room) {
        final (:word, :line) = textWidths(
          context,
          this.message,
          style: ErrorLine.text(context),
        );
        final words = this.message.trim().split(RegExp(r"\s+")).length;
        final least = max(word, line * min(1, 3 / words));
        // The theme's padding on both sides of a button's label.
        final buttonWidth =
            textWidths(
              context,
              this.label,
              style: this.labelStyle ?? context.fonts.fontButton,
            ).line +
            2 * Space.s500;
        if (ErrorLine.indent + least + this.gap + buttonWidth <=
            room.maxWidth) {
          return Row(
            spacing: this.gap,
            children: [
              Expanded(child: message),
              button,
            ],
          );
        }
        return Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: Space.s200,
          children: [message, button],
        );
      },
    );
  }
}

/// That something went through, in the success color. Where the platform
/// takes no announcements, it is read out as it shows.
class DoneNote extends StatelessWidget {
  const DoneNote(this.text, {super.key});

  final String text;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Semantics(
      liveRegion: !MediaQuery.supportsAnnounceOf(context),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Icon(LxIcons.done, size: 18, color: p.success, fill: 1),
          const SizedBox(width: Space.s200),
          Flexible(
            child: Text(
              this.text,
              style: context.fonts.fontUI.copyWith(
                color: p.success,
                fontSize: Fonts.size200,
                height: 1.35,
              ),
            ),
          ),
        ],
      ),
    );
  }
}

/// An error's title and message, which [ErrorMessageSection] shows. From
/// the Lexe app.
final class ErrorMessage {
  const ErrorMessage({this.title, this.message})
    : assert(title != null || message != null);

  final String? title;
  final String? message;

  /// The title and the message, a line apart.
  @override
  String toString() => [?this.title, ?this.message].join("\n");

  @override
  int get hashCode => Object.hash(this.title, this.message);

  @override
  bool operator ==(Object other) =>
      other is ErrorMessage &&
      other.title == this.title &&
      other.message == this.message;
}

/// A card that fades in an error when there is one. A message too long for
/// it is cut short, and a tap shows it whole; a long press copies the error.
/// From the Lexe app.
class ErrorMessageSection extends StatefulWidget {
  const ErrorMessageSection(this.errorMessage, {super.key});

  /// None while there is no error.
  final ErrorMessage? errorMessage;

  @override
  State<ErrorMessageSection> createState() => _ErrorMessageSectionState();
}

class _ErrorMessageSectionState extends State<ErrorMessageSection> {
  bool isExpanded = false;

  static const int titleMaxLines = 2;
  static const int messageMaxLines = 1;
  static const double padding = Space.s300;

  @override
  void didUpdateWidget(ErrorMessageSection oldWidget) {
    super.didUpdateWidget(oldWidget);
    // Another error starts collapsed.
    if (this.widget.errorMessage != oldWidget.errorMessage) {
      this.isExpanded = false;
    }
  }

  /// Whether `text` takes more than `maxLines` at `maxWidth`.
  bool overflows(String text, TextStyle style, int maxLines, double maxWidth) {
    if ("\n".allMatches(text).length + 1 > maxLines) return true;
    final painter = TextPainter(
      text: TextSpan(
        text: text,
        style: DefaultTextStyle.of(this.context).style.merge(style),
      ),
      maxLines: maxLines,
      textDirection: TextDirection.ltr,
      textScaler: MediaQuery.textScalerOf(this.context),
    )..layout(maxWidth: maxWidth);
    final overflows = painter.didExceedMaxLines;
    painter.dispose();
    return overflows;
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final error = this.widget.errorMessage;
    final title = error?.title;
    final message = error?.message;
    final titleStyle = context.fonts.fontUI.copyWith(
      color: p.foreground,
      fontSize: Fonts.size200,
      fontVariations: [context.fonts.weightMedium],
      height: 1.2,
      letterSpacing: -0.2,
    );
    final messageStyle = context.fonts.fontUI.copyWith(
      color: p.foreground,
      fontSize: Fonts.size100,
      height: 1.3,
      letterSpacing: -0.1,
    );

    final card = AnimatedSwitcher(
      duration: const Duration(milliseconds: 200),
      child: error == null
          ? const SizedBox.shrink()
          : Card.filled(
              color: p.surface,
              margin: EdgeInsets.zero,
              clipBehavior: Clip.hardEdge,
              child: LayoutBuilder(
                builder: (context, size) {
                  final maxWidth = (size.maxWidth - 2 * padding).clamp(
                    0.0,
                    double.infinity,
                  );
                  final expandable =
                      maxWidth.isFinite &&
                      ((message != null &&
                              this.overflows(
                                message,
                                messageStyle,
                                messageMaxLines,
                                maxWidth,
                              )) ||
                          (title != null &&
                              this.overflows(
                                title,
                                titleStyle,
                                titleMaxLines,
                                maxWidth,
                              )));
                  final expanded = expandable && this.isExpanded;
                  return InkWell(
                    onTap: expandable
                        ? () => this.setState(
                            () => this.isExpanded = !this.isExpanded,
                          )
                        : null,
                    onLongPress: () =>
                        copyText(context, error.toString(), what: "Error"),
                    child: Padding(
                      padding: EdgeInsets.fromLTRB(
                        padding,
                        padding,
                        padding,
                        expandable ? Space.s100 : padding,
                      ),
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          if (title != null)
                            Padding(
                              padding: EdgeInsets.only(
                                bottom: message != null ? Space.s200 : 0,
                              ),
                              child: Text(
                                title,
                                maxLines: expanded ? 4 : titleMaxLines,
                                overflow: TextOverflow.ellipsis,
                                style: titleStyle,
                              ),
                            ),
                          if (message != null)
                            Text(
                              message,
                              maxLines: expanded ? 100 : messageMaxLines,
                              overflow: TextOverflow.ellipsis,
                              style: messageStyle,
                            ),
                          if (expandable)
                            Icon(
                              expanded
                                  ? LxIcons.chevronUp
                                  : LxIcons.chevronDown,
                              color: p.foreground,
                            ),
                        ],
                      ),
                    ),
                  );
                },
              ),
            ),
    );
    // Where the platform takes no announcements, a live region reads each
    // error out as it shows.
    return Semantics(
      container: true,
      liveRegion: !MediaQuery.supportsAnnounceOf(context),
      child: card,
    );
  }
}

/// Dismisses the focused field's handles and toolbar without changing its
/// focus or selection.
void hideTextSelectionOverlay(FocusNode? focus) {
  focus?.context?.findAncestorStateOfType<EditableTextState>()?.hideToolbar();
  ContextMenuController.removeAny();
}

/// A text field whose label and example show whole at any text size.
///
/// The label rests in the field or floats on its border, as Material draws
/// it, where it fits there on one line. Elsewhere it stands above the field
/// as text that wraps, and still names the field for a screen reader.
class WordedField extends StatelessWidget {
  const WordedField({
    super.key,
    this.decoration = const InputDecoration(),
    this.example,
    this.exampleLines = 1,
    required this.field,
    this.label,
    this.style,
    this.suffixWidth = 0,
    this.textAlign,
  });

  /// The rest of the field's decoration.
  final InputDecoration decoration;
  final String? example;

  /// The lines the field has for its example.
  final int exampleLines;

  /// Builds the field with its whole decoration.
  final Widget Function(InputDecoration decoration) field;
  final String? label;

  /// The field's own style and alignment, which its example shares.
  final TextStyle? style;
  final TextAlign? textAlign;

  /// The width of an icon at the field's end, which a resting label stops at.
  final double suffixWidth;

  /// The size of a floating label to that of a resting one, as Material has
  /// it.
  static const double _floating = 0.75;

  /// A decoration's inset at each side: its padding, and the gap that an
  /// outline leaves beside a label.
  static const double _inset = Space.s400 + 4;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      final theme = Theme.of(context);
      final inputs = theme.inputDecorationTheme;
      final base = (theme.textTheme.bodyLarge ?? const TextStyle()).merge(
        this.style,
      );
      final width = constraints.maxWidth - 2 * _inset;

      final label = this.label;
      final labelWidth = label == null
          ? 0.0
          : textWidths(
              context,
              label,
              style: base.merge(inputs.labelStyle),
            ).line.ceilToDouble();
      final above = labelWidth * _floating > width;

      final example = this.example;
      final exampleStyle = base.merge(inputs.hintStyle);
      final decoration = this.decoration.copyWith(
        floatingLabelBehavior: labelWidth > width - this.suffixWidth
            ? FloatingLabelBehavior.always
            : null,
        hint: example == null
            ? null
            : Text(
                example,
                style: exampleStyle,
                textAlign: this.textAlign,
                textScaler: this._exampleScaler(
                  context,
                  width,
                  example,
                  exampleStyle,
                ),
              ),
        // Above the field, the label leaves its name here, where a screen
        // reader looks for it and the example waits for the focus.
        label: above
            ? Semantics(label: label, child: const SizedBox.shrink())
            : null,
        labelText: above ? null : label,
      );

      return Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: Space.s100,
        children: [
          if (label != null && above)
            ExcludeSemantics(
              child: WholeWords(
                label,
                style: context.fonts.fontUI.copyWith(
                  color: LxPalette.of(context).fgSecondary,
                  fontSize: Fonts.size100,
                ),
              ),
            ),
          // Keyed, so that the field keeps its focus as its label moves.
          KeyedSubtree(
            key: const ValueKey("field"),
            child: this.field(decoration),
          ),
        ],
      );
    },
  );

  /// The scaler at which `example` fits the field's lines `width` points wide,
  /// no smaller than a floating label or standard text: past that it takes
  /// more lines. Only a word that is too long for a line shrinks further. Null
  /// where it fits as it is.
  TextScaler? _exampleScaler(
    BuildContext context,
    double width,
    String example,
    TextStyle style,
  ) {
    final size = style.fontSize ?? Fonts.size300;
    final scaler = MediaQuery.textScalerOf(context);
    final full = scaler.scale(size);
    final smallest = min(full, max(size, scaler.scale(Fonts.size100)));

    bool fits(double drawn) {
      final painter = _painter(
        context,
        example,
        style,
        TextScaler.linear(drawn / size),
      )..layout(maxWidth: width);
      final fits =
          painter.minIntrinsicWidth.ceil() <= width &&
          painter.computeLineMetrics().length <= this.exampleLines;
      painter.dispose();
      return fits;
    }

    var drawn = full;
    while (drawn > smallest && !fits(drawn)) {
      drawn = max(smallest, drawn * 0.95);
    }
    final drawnScaler = drawn == full ? null : TextScaler.linear(drawn / size);
    final word = textWidths(
      context,
      example,
      style: style,
      textScaler: drawnScaler,
    ).word;
    if (word.ceil() <= width) return drawnScaler;
    return wordScaler(context, width, example, style: style);
  }
}

/// A password field, whose text the user can reveal.
class PasswordField extends StatefulWidget {
  const PasswordField({
    super.key,
    required this.controller,
    required this.label,
    this.focusNode,
    this.autofocus = false,
    this.enabled = true,
    this.newPassword = false,
    this.errorText,
    this.onSubmitted,
    this.scrollPadding = const EdgeInsets.all(20),
  });

  final TextEditingController controller;
  final String label;
  final FocusNode? focusNode;
  final bool autofocus;
  final bool enabled;

  /// A password being set, for password managers to offer one.
  final bool newPassword;
  final String? errorText;
  final VoidCallback? onSubmitted;

  /// The room kept in view around the caret, as `TextField`'s.
  final EdgeInsets scrollPadding;

  @override
  State<PasswordField> createState() => _PasswordFieldState();
}

class _PasswordFieldState extends State<PasswordField> {
  bool obscured = true;

  @override
  Widget build(BuildContext context) => WordedField(
    label: this.widget.label,
    suffixWidth: kMinInteractiveDimension + Space.s100,
    decoration: InputDecoration(
      errorText: this.widget.errorText,
      errorMaxLines: 3,
      suffixIcon: Padding(
        padding: const EdgeInsets.only(right: Space.s100),
        child: IconButton(
          tooltip: this.obscured ? "Show password" : "Hide password",
          icon: Icon(
            this.obscured ? LxIcons.visibility : LxIcons.visibilityOff,
            size: 20,
          ),
          onPressed: () => this.setState(() => this.obscured = !this.obscured),
        ),
      ),
    ),
    field: (decoration) => TextField(
      controller: this.widget.controller,
      focusNode: this.widget.focusNode,
      autofocus: this.widget.autofocus,
      enabled: this.widget.enabled,
      obscureText: this.obscured,
      scrollPadding: this.widget.scrollPadding,
      autocorrect: false,
      enableSuggestions: false,
      autofillHints: [
        this.widget.newPassword
            ? AutofillHints.newPassword
            : AutofillHints.password,
      ],
      textInputAction: TextInputAction.done,
      onSubmitted: (_) => this.widget.onSubmitted?.call(),
      decoration: decoration,
    ),
  );
}

/// The core's verdict on a new password, as the user types: why it breaks
/// the rules, or that it is strong enough. Calls `onVerdict` with whether it
/// passes.
class PasswordVerdict extends StatefulWidget {
  const PasswordVerdict({
    super.key,
    required this.password,
    this.email,
    required this.onVerdict,
  });

  /// The scroll padding of the field above a verdict. Its bottom leaves room
  /// under the caret for the field's lower half, the gap and three lines of
  /// verdict, so that the verdict stays above a phone's keyboard as the
  /// password is typed.
  static const fieldScrollPadding = EdgeInsets.fromLTRB(20, 20, 20, 100);

  final TextEditingController password;

  /// Counts against the password's strength, as it does when signing up.
  final TextEditingController? email;
  final ValueChanged<bool> onVerdict;

  @override
  State<PasswordVerdict> createState() => _PasswordVerdictState();
}

class _PasswordVerdictState extends State<PasswordVerdict> {
  Timer? debounce;

  /// What the core said of the password as it was when asked.
  String? problem;
  bool checked = false;

  @override
  void initState() {
    super.initState();
    this.widget.password.addListener(this.onChanged);
    this.widget.email?.addListener(this.onChanged);
    // A form shown again, as after a sign-up the server refused, keeps its
    // password: say what the core makes of it at once.
    if (this.widget.password.text.isNotEmpty) unawaited(this.check());
  }

  @override
  void dispose() {
    this.debounce?.cancel();
    this.widget.password.removeListener(this.onChanged);
    this.widget.email?.removeListener(this.onChanged);
    super.dispose();
  }

  void onChanged() {
    this.debounce?.cancel();
    if (this.checked) {
      this.setState(() => this.checked = false);
      this.widget.onVerdict(false);
    }
    this.debounce = Timer(const Duration(milliseconds: 250), () {
      unawaited(this.check());
    });
  }

  Future<void> check() async {
    final password = this.widget.password.text;
    final email = this.widget.email?.text.trim();
    if (password.isEmpty) return;
    final verdict = await rs.checkPassword(
      password: password,
      email: (email?.isEmpty ?? true) ? null : email,
    );
    final problem = verdict?.message;
    // The text changed while the core checked it.
    if (!this.mounted || password != this.widget.password.text) return;
    this.setState(() {
      this.problem = problem;
      this.checked = true;
    });
    this.widget.onVerdict(problem == null);
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final (icon, color, text) = switch ((this.checked, this.problem)) {
      (false, _) => (
        LxIcons.shield,
        p.fgTertiary,
        "Use at least 10 characters that are hard to guess. Only your "
            "password protects your data.",
      ),
      (true, null) => (LxIcons.done, p.success, "Strong password"),
      (true, final String problem) => (LxIcons.warning, p.error, problem),
    };
    return AnimatedSwitcher(
      duration: const Duration(milliseconds: 150),
      child: Row(
        key: ValueKey(text),
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Icon(icon, size: 18, color: color, fill: 1),
          const SizedBox(width: Space.s200),
          Expanded(
            child: Text(
              text,
              style: context.fonts.fontUI.copyWith(
                fontSize: Fonts.size200,
                height: 1.35,
                color: this.checked ? color : p.fgSecondary,
              ),
            ),
          ),
        ],
      ),
    );
  }
}

/// A filled button: its label centered, and its icon, if any, at its right.
/// From the Lexe app.
class LxFilledButton extends StatelessWidget {
  const LxFilledButton({
    super.key,
    required this.onTap,
    this.label,
    this.icon,
    this.style,
  });

  final Widget? label;
  final Widget? icon;
  final VoidCallback? onTap;
  final ButtonStyle? style;

  @override
  Widget build(BuildContext context) => FilledButton(
    onPressed: this.onTap,
    style: this.style,
    child: ButtonChild(label: this.label, icon: this.icon),
  );
}

/// A button's label, centered, and its icon, if any, at its right. From the
/// Lexe app.
class ButtonChild extends StatelessWidget {
  const ButtonChild({super.key, this.label, this.icon})
    : assert(label != null || icon != null);

  final Widget? label;
  final Widget? icon;

  @override
  Widget build(BuildContext context) {
    final label = this.label;
    final icon = this.icon;
    if (label == null) return icon!;
    if (icon == null) return label;
    return Stack(
      alignment: Alignment.center,
      children: [
        label,
        Align(alignment: Alignment.centerRight, child: icon),
      ],
    );
  }
}

/// Content that scrolls sideways when it is wider than the space there is,
/// with its cut edges faded, over a faint shadow, to show that there is more.
class SidewaysScroll extends StatelessWidget {
  const SidewaysScroll({
    super.key,
    this.padding,
    this.onCut,
    required this.child,
  });

  final EdgeInsets? padding;

  /// As [FadedEdges.onCut].
  final ValueChanged<bool>? onCut;

  final Widget child;

  @override
  Widget build(BuildContext context) => FadedEdges(
    axis: Axis.horizontal,
    onCut: this.onCut,
    child: SingleChildScrollView(
      scrollDirection: Axis.horizontal,
      padding: this.padding,
      child: this.child,
    ),
  );
}

/// The scroll view `child`, which scrolls along `axis`, with each edge that
/// cuts its content off faded to show that there is more. Sideways, as on
/// the web, a fade comes in over its first [FadedEdgesState.fade] of scroll,
/// over a faint shadow.
class FadedEdges extends StatefulWidget {
  const FadedEdges({
    super.key,
    required this.axis,
    this.shaded = true,
    this.onCut,
    required this.child,
  });

  final Axis axis;

  /// Whether a sideways fade has its shadow, as over text or a table.
  final bool shaded;

  /// Told whether the content is cut, being longer than the space there is,
  /// each time either is laid out anew, and as the content scrolls.
  final ValueChanged<bool>? onCut;

  final Widget child;

  @override
  State<FadedEdges> createState() => FadedEdgesState();
}

class FadedEdgesState extends State<FadedEdges> {
  /// How far content is cut off at the start, its left or top, and at the
  /// end: 0 with nothing past the edge, 1 with something; sideways, rising
  /// to 1 as [fade] of it is.
  double cutStart = 0.0;
  double cutEnd = 0.0;

  /// The length of a cut edge's fade, and of the scroll over which it comes.
  static const double fade = 32.0;

  /// How far a shadow under a fade reaches in.
  static const double shadowLength = 16.0;

  /// Keeps the child's state, such as a drag of it, as the fade comes and goes.
  final GlobalKey childKey = GlobalKey();

  /// Whether it scrolls sideways, rather than up and down.
  bool get sideways => this.widget.axis == Axis.horizontal;

  /// Takes the metrics of `child`, at `depth` 0, and of no view inside it.
  bool onMetrics(ScrollMetrics metrics, int depth) {
    if (depth != 0) return false;
    final before = metrics.extentBefore;
    final after = metrics.extentAfter;
    final cut = before > 0.5 || after > 0.5;
    this.widget.onCut?.call(cut);
    // Sideways, a fade comes in over its first [fade] of scroll, or whole at
    // either end of a shorter scroll.
    final ramp = min(fade, before + after);
    double cutOf(double extent) {
      if (!cut) return 0.0;
      if (!this.sideways) return extent > 0.5 ? 1.0 : 0.0;
      return (extent / ramp).clamp(0.0, 1.0);
    }

    final cutStart = cutOf(before);
    final cutEnd = cutOf(after);
    if (cutStart != this.cutStart || cutEnd != this.cutEnd) {
      this.setState(() {
        this.cutStart = cutStart;
        this.cutEnd = cutEnd;
      });
    }
    return false;
  }

  @override
  Widget build(BuildContext context) {
    const opaque = Color(0xff000000);
    final upright = this.widget.axis == Axis.vertical;
    final child = KeyedSubtree(key: this.childKey, child: this.widget.child);
    final faded = this.cutStart == 0.0 && this.cutEnd == 0.0
        ? child
        : ShaderMask(
            blendMode: BlendMode.dstIn,
            shaderCallback: (bounds) {
              final length = upright ? bounds.height : bounds.width;
              final stop = (fade / length).clamp(0.0, 0.5);
              return LinearGradient(
                begin: upright ? Alignment.topCenter : Alignment.centerLeft,
                end: upright ? Alignment.bottomCenter : Alignment.centerRight,
                colors: [
                  opaque.withValues(alpha: 1.0 - this.cutStart),
                  opaque,
                  opaque,
                  opaque.withValues(alpha: 1.0 - this.cutEnd),
                ],
                stops: [0.0, stop, 1.0 - stop, 1.0],
              ).createShader(bounds);
            },
            child: child,
          );
    // As the web's: barely there.
    final dark = Theme.of(context).brightness == Brightness.dark;
    final shadow = dark ? const Color(0x4d000000) : const Color(0x0d0d1011);
    return NotificationListener<ScrollMetricsNotification>(
      onNotification: (n) => this.onMetrics(n.metrics, n.depth),
      child: NotificationListener<ScrollUpdateNotification>(
        onNotification: (n) => this.onMetrics(n.metrics, n.depth),
        child: !this.sideways || !this.widget.shaded
            ? faded
            : CustomPaint(
                painter: _EdgeShadows(
                  color: shadow,
                  start: this.cutStart,
                  end: this.cutEnd,
                ),
                child: faded,
              ),
      ),
    );
  }
}

/// A shadow at each cut side of a sideways [FadedEdges],
/// [FadedEdgesState.shadowLength] wide, of `color` as much as the side is
/// cut: `start` and `end`, from 0 to 1.
class _EdgeShadows extends CustomPainter {
  const _EdgeShadows({
    required this.color,
    required this.start,
    required this.end,
  });

  final Color color;
  final double start;
  final double end;

  @override
  void paint(Canvas canvas, Size size) {
    const reach = FadedEdgesState.shadowLength;
    // From the side at `x`, inward to `inward`.
    void side(double cut, double x, double inward) {
      if (cut <= 0.0) return;
      final shade = this.color.withValues(alpha: this.color.a * cut);
      canvas.drawRect(
        Rect.fromPoints(Offset(x, 0), Offset(inward, size.height)),
        Paint()
          ..shader = ui.Gradient.linear(Offset(x, 0), Offset(inward, 0), [
            shade,
            shade.withValues(alpha: 0.0),
          ]),
      );
    }

    side(this.start, 0.0, reach);
    side(this.end, size.width, size.width - reach);
  }

  @override
  bool shouldRepaint(_EdgeShadows old) =>
      old.color != this.color || old.start != this.start || old.end != this.end;
}

/// The switch that wraps lines: whether they wrap, and what switches it.
typedef LineWrap = ({bool wrapped, VoidCallback toggle});

/// The button of a [LineWrap], an icon named "Wrap long lines": quiet, in
/// `color`, until hovered or on. As tall as a compact bar's buttons.
class WrapButton extends StatelessWidget {
  const WrapButton({super.key, required this.wrap, required this.color});

  final LineWrap wrap;

  /// Its icon's color while off.
  final Color color;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final on = this.wrap.wrapped;
    return IconButton(
      tooltip: "Wrap long lines",
      isSelected: on,
      visualDensity: VisualDensity.compact,
      iconSize: 14,
      color: on ? p.foreground : this.color,
      style: IconButton.styleFrom(
        backgroundColor: on ? p.foreground.withValues(alpha: 0.07) : null,
      ),
      onPressed: this.wrap.toggle,
      icon: const Icon(LxIcons.wrap),
    );
  }
}

/// Lines that scroll sideways where one is too long, as in a
/// [SidewaysScroll], or wrap, as the user switches. [builder] lays them out
/// with the switch, which it gets only while a line is too long for the
/// space there is, or while they wrap. Wrapped, a word too long for a line,
/// as a path may be, breaks inside.
class WrappableLines extends StatefulWidget {
  const WrappableLines({
    super.key,
    this.storageId,
    this.padding,
    required this.builder,
    required this.child,
  });

  /// Its identifier in the [PageStorage] above, where it keeps whether its
  /// lines wrap, so that this outlives it, as when a list builds it anew;
  /// or null to keep it only while it shows.
  final Object? storageId;

  final EdgeInsets? padding;

  /// The lines, laid out with their switch, if it shows.
  final Widget Function(BuildContext context, LineWrap? wrap, Widget lines)
  builder;

  /// The lines.
  final Widget child;

  @override
  State<WrappableLines> createState() => _WrappableLinesState();
}

class _WrappableLinesState extends State<WrappableLines> {
  /// The storage that keeps whether the lines wrap, if any does.
  PageStorageBucket? get storage =>
      this.widget.storageId == null ? null : PageStorage.maybeOf(this.context);

  late bool wrapped =
      this.storage?.readState(this.context, identifier: this.widget.storageId)
          as bool? ??
      false;

  /// Whether a line was too long for the space there is, as last laid out
  /// unwrapped.
  bool cut = false;

  void onCut(bool cut) {
    if (cut != this.cut) this.setState(() => this.cut = cut);
  }

  void toggle() {
    this.setState(() => this.wrapped = !this.wrapped);
    this.storage?.writeState(
      this.context,
      this.wrapped,
      identifier: this.widget.storageId,
    );
  }

  @override
  Widget build(BuildContext context) {
    final lines = this.wrapped
        ? Padding(
            padding: this.widget.padding ?? EdgeInsets.zero,
            child: this.widget.child,
          )
        : SidewaysScroll(
            padding: this.widget.padding,
            onCut: this.onCut,
            child: this.widget.child,
          );
    final wrap = this.cut || this.wrapped
        ? (wrapped: this.wrapped, toggle: this.toggle)
        : null;
    return this.widget.builder(context, wrap, lines);
  }
}

/// Lays `child` out as narrow as it can be without growing taller or breaking
/// a word, so that the rows of a [Wrap], or the lines of a [Text], are of like
/// widths, with no lone item in the last.
class Balanced extends SingleChildRenderObjectWidget {
  const Balanced({super.key, required Widget super.child});

  @override
  RenderObject createRenderObject(BuildContext context) => _RenderBalanced();
}

class _RenderBalanced extends RenderProxyBox {
  /// `constraints` at the least width, to the pixel, at which the child is as
  /// tall as at the greatest, and no narrower than its longest word, which
  /// would break, maybe without making the child taller.
  BoxConstraints _balance(BoxConstraints constraints) {
    final child = this.child;
    if (child == null || !constraints.hasBoundedWidth) return constraints;
    BoxConstraints within(double width) =>
        constraints.copyWith(minWidth: 0.0, maxWidth: width);

    final full = child.getDryLayout(within(constraints.maxWidth));
    bool grows(double width) =>
        child.getDryLayout(within(width)).height > full.height;

    final word = child.getMinIntrinsicWidth(double.infinity).ceilToDouble();
    final least = min(word, full.width);
    if (!grows(least)) return within(least);
    var (tooNarrow, fits) = (least, full.width);
    while (fits - tooNarrow > 1.0) {
      final width = (tooNarrow + fits) / 2.0;
      if (grows(width)) {
        tooNarrow = width;
      } else {
        fits = width;
      }
    }
    return within(fits);
  }

  @override
  void performLayout() {
    final child = this.child;
    child?.layout(this._balance(this.constraints), parentUsesSize: true);
    this.size = this.constraints.constrain(child?.size ?? Size.zero);
  }

  @override
  Size computeDryLayout(BoxConstraints constraints) => constraints.constrain(
    this.child?.getDryLayout(this._balance(constraints)) ?? Size.zero,
  );
}

/// The options of a setting of which one is chosen, as radios without their
/// circles: a box of rows, where the chosen one has a fill of its own and a
/// check, and the others recede; with `lead` above it and `hints` under it.
/// With the space Settings has around it, under its [PartHeading].
class OptionList<T extends Object> extends StatelessWidget {
  const OptionList({
    super.key,
    required this.options,
    required this.value,
    required this.onPick,
    this.lead,
    this.hints = const [],
  });

  /// What the setting is for, if said above its options.
  final String? lead;

  /// Each option's value and its words.
  final List<(T, String)> options;

  /// The option chosen, which a pick alone doesn't change.
  final T value;

  final ValueChanged<T> onPick;

  /// What the options do.
  final List<String> hints;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final inCard = InCard.of(context);
    // The box's corners, inside its outline.
    const corner = Radius.circular(LxRadius.r300 - 1);
    final last = this.options.length - 1;

    return Padding(
      padding: InCard.margin(
        context,
        const EdgeInsets.fromLTRB(
          Space.s400,
          Space.s200,
          Space.s400,
          Space.s300,
        ),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: inCard ? Space.s300 : Space.s200,
        children: [
          if (this.lead case final lead?) Description(lead),
          RadioGroup<T>(
            groupValue: this.value,
            onChanged: (option) {
              if (option != null) this.onPick(option);
            },
            child: Container(
              decoration: inCard
                  ? null
                  : BoxDecoration(
                      border: Border.all(color: p.border),
                      borderRadius: BorderRadius.circular(LxRadius.r300),
                    ),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  for (final (i, (option, label)) in this.options.indexed) ...[
                    if (i > 0) Divider(height: 1, color: p.optionLine),
                    _Option(
                      value: option,
                      label: label,
                      corners: BorderRadius.vertical(
                        top: i == 0 ? corner : Radius.zero,
                        bottom: i == last ? corner : Radius.zero,
                      ),
                    ),
                  ],
                ],
              ),
            ),
          ),
          for (final hint in this.hints) Description(hint),
        ],
      ),
    );
  }
}

/// A row of an [OptionList]: a radio of its group.
class _Option<T> extends StatefulWidget {
  const _Option({
    required this.value,
    required this.label,
    required this.corners,
  });

  final T value;
  final String label;
  final BorderRadius corners;

  @override
  State<_Option<T>> createState() => _OptionState<T>();
}

class _OptionState<T> extends State<_Option<T>> {
  /// The keys that move a [RadioGroup]'s choice and focus.
  static final Set<LogicalKeyboardKey> arrows = {
    LogicalKeyboardKey.arrowUp,
    LogicalKeyboardKey.arrowDown,
    LogicalKeyboardKey.arrowLeft,
    LogicalKeyboardKey.arrowRight,
  };

  final FocusNode focusNode = FocusNode();

  @override
  void initState() {
    super.initState();
    this.focusNode.addListener(this.scrollIntoView);
  }

  @override
  void dispose() {
    this.focusNode.dispose();
    super.dispose();
  }

  /// Shows all of the row that an arrow key moves the focus to, which
  /// [RadioGroup], unlike Tab, doesn't scroll to. Focus that comes back with
  /// the app's window leaves the page where the user scrolled it.
  void scrollIntoView() {
    final pressed = HardwareKeyboard.instance.logicalKeysPressed;
    if (!this.focusNode.hasFocus || !pressed.any(arrows.contains)) return;
    // Each scrolls only if the row is past its edge.
    for (final edge in const [
      ScrollPositionAlignmentPolicy.keepVisibleAtEnd,
      ScrollPositionAlignmentPolicy.keepVisibleAtStart,
    ]) {
      unawaited(Scrollable.ensureVisible(this.context, alignmentPolicy: edge));
    }
  }

  @override
  Widget build(BuildContext context) => MergeSemantics(
    child: RawRadio<T>(
      value: this.widget.value,
      groupRegistry: RadioGroup.maybeOf<T>(context),
      focusNode: this.focusNode,
      autofocus: false,
      toggleable: false,
      enabled: true,
      mouseCursor: WidgetStateMouseCursor.clickable,
      builder: (context, radio) =>
          this.row(context, radio.states, pressed: radio.downPosition != null),
    ),
  );

  Widget row(
    BuildContext context,
    Set<WidgetState> states, {
    required bool pressed,
  }) {
    final p = LxPalette.of(context);
    final chosen = states.contains(WidgetState.selected);
    final hovered = states.contains(WidgetState.hovered);
    // A finger needs more room than a pointer, on a wide tablet too.
    final compact =
        isDesktop && MediaQuery.sizeOf(context).width >= LxBreakpoints.wide;
    final foreground = chosen ? p.foreground : p.fgOption;

    return Container(
      constraints: BoxConstraints(minHeight: compact ? 40 : 44),
      padding: const EdgeInsets.symmetric(
        horizontal: Space.s400,
        vertical: Space.s100,
      ),
      decoration: BoxDecoration(
        color: chosen
            ? p.optionChosen
            : hovered || pressed
            ? p.optionHover
            : p.option,
        borderRadius: this.widget.corners,
      ),
      // The keyboard's focus, as a text field shows it, inside the row.
      foregroundDecoration: states.contains(WidgetState.focused)
          ? BoxDecoration(
              border: Border.all(color: p.fgSecondary, width: 1.5),
              borderRadius: this.widget.corners,
            )
          : null,
      child: Row(
        spacing: Space.s300,
        children: [
          Expanded(
            child: Text(
              this.widget.label,
              style: context.fonts.fontUI.copyWith(
                color: foreground,
                fontSize: Fonts.size200,
                letterSpacing: 0,
              ),
            ),
          ),
          // An option that isn't chosen keeps the check's room.
          Visibility.maintain(
            visible: chosen,
            child: Icon(LxIcons.check, size: 16, color: foreground),
          ),
        ],
      ),
    );
  }
}
