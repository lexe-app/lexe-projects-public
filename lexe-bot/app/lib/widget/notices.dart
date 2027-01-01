import 'dart:math' show max, min;

import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:flutter/material.dart';
import 'package:lexe_bot/style.dart' show LxPalette;

/// Captures a sender that can be used after awaiting or closing a dialog.
typedef NoticeSender = void Function(SnackBar notice, {bool replace});

NoticeSender noticeSender(BuildContext context) {
  final navigator = Navigator.maybeOf(context, rootNavigator: true);
  final app = navigator?.widget.observers.whereType<AppNotices>().firstOrNull;
  if (app != null) return app.show;

  final messenger = ScaffoldMessenger.maybeOf(context);
  return (notice, {replace = false}) {
    if (messenger == null || !messenger.mounted) return;
    if (replace) messenger.hideCurrentSnackBar();
    messenger.showSnackBar(_Notice(notice));
  };
}

/// A page dialog has its own messenger so its Scaffold is the only recipient.
class NoticeDialog extends RouteSettings {
  final messenger = GlobalKey<ScaffoldMessengerState>();
}

/// Selects the messenger of the foremost page.
class AppNotices extends NavigatorObserver {
  final window = GlobalKey<ScaffoldMessengerState>();
  final List<Route<dynamic>> _routes = [];

  late GlobalKey<ScaffoldMessengerState> _active = this.window;

  @override
  void didPush(Route<dynamic> route, Route<dynamic>? previousRoute) {
    this._routes.add(route);
    this._selectForeground();
  }

  @override
  void didPop(Route<dynamic> route, Route<dynamic>? previousRoute) {
    this._routes.remove(route);
    this._selectForeground();
  }

  @override
  void didRemove(Route<dynamic> route, Route<dynamic>? previousRoute) {
    this.didPop(route, previousRoute);
  }

  @override
  void didReplace({Route<dynamic>? newRoute, Route<dynamic>? oldRoute}) {
    final index = this._routes.indexWhere((route) => route == oldRoute);
    if (index < 0) return;
    if (newRoute == null) {
      this._routes.removeAt(index);
    } else {
      this._routes[index] = newRoute;
    }
    this._selectForeground();
  }

  void _selectForeground() {
    final previous = this._active;
    this._active = this._foreground();
    if (previous == this._active) return;

    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (previous != this._active) {
        previous.currentState
          ?..clearSnackBars()
          ..removeCurrentSnackBar();
      }
    });
  }

  GlobalKey<ScaffoldMessengerState> _foreground() {
    // A confirmation can sit over a page without providing a Scaffold.
    for (final route in this._routes.reversed) {
      if (route.settings case final NoticeDialog dialog) {
        return dialog.messenger;
      }
      if (route is PageRoute) break;
    }
    return this.window;
  }

  void show(SnackBar notice, {bool replace = false}) {
    bool deliver() {
      final messenger = this._active.currentState;
      if (messenger == null) return false;
      if (replace) messenger.hideCurrentSnackBar();
      messenger.showSnackBar(_Notice(notice));
      return true;
    }

    // A route can be current before its Scaffold has built.
    if (deliver()) return;
    WidgetsBinding.instance
      ..addPostFrameCallback((_) => deliver())
      ..ensureVisualUpdate();
  }
}

/// A page's Scaffold, which shows notices above its floor: what the foot of
/// its `body` keeps them off, as a chat does its message box.
class NoticeFloorScaffold extends StatefulWidget {
  const NoticeFloorScaffold({super.key, required this.body});

  final Widget body;

  /// Takes the floor's height, from the bottom of the body, as it is laid
  /// out; null outside a [NoticeFloorScaffold].
  static ValueChanged<double>? floorOf(BuildContext context) =>
      context.findAncestorStateOfType<_NoticeFloorScaffoldState>()?.setFloor;

  @override
  State<NoticeFloorScaffold> createState() => _NoticeFloorScaffoldState();
}

class _NoticeFloorScaffoldState extends State<NoticeFloorScaffold> {
  double floor = 0.0;

  void setFloor(double floor) {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (this.mounted && floor != this.floor) {
        this.setState(() => this.floor = floor);
      }
    });
  }

  @override
  Widget build(BuildContext context) => _Floor(
    height: this.floor,
    child: Scaffold(body: this.widget.body),
  );
}

/// The floor of the page's [NoticeFloorScaffold].
class _Floor extends InheritedWidget {
  const _Floor({required this.height, required super.child});

  final double height;

  static double of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<_Floor>()?.height ?? 0;

  @override
  bool updateShouldNotify(_Floor old) => old.height != this.height;
}

/// Keeps `notice` whole on the screen, below the top safe area and above the
/// keyboard or the page's bottom bar. It sits above the page's floor while it
/// fits there, then covers as much of the floor as it needs, then scrolls its
/// words.
class _Notice extends SnackBar {
  // What the messenger and the Scaffold read of a notice.
  _Notice(this.notice, {Key? key, super.animation})
    : super(
        key: key ?? notice.key,
        content: notice.content,
        width: notice.width,
        behavior: notice.behavior,
        duration: _timeToRead(notice),
        persist: notice.persist,
      );

  final SnackBar notice;

  /// The notice's own time, or a second for every three words if longer.
  static Duration _timeToRead(SnackBar notice) {
    final words = switch (notice.content) {
      Text(:final data?) => RegExp(r"\S+").allMatches(data).length,
      _ => 0,
    };
    final reading = const Duration(seconds: 1) * (words / 3);
    return reading > notice.duration ? reading : notice.duration;
  }

  @override
  SnackBar withAnimation(Animation<double> newAnimation, {Key? fallbackKey}) =>
      _Notice(
        this.notice,
        key: this.key ?? fallbackKey,
        animation: newAnimation,
      );

  @override
  State<SnackBar> createState() => _NoticeState();
}

class _NoticeState extends State<_Notice> {
  /// Material's margin around a floating notice, and its padding over and
  /// under the words.
  static const _margin = EdgeInsets.fromLTRB(15, 5, 15, 10);
  static const double _padding = 14;

  /// The top of the page's bottom bar, known from the first paint, which alone
  /// may read it.
  double? barTop;

  void setBarTop(double barTop) {
    if (barTop == this.barTop) return;
    WidgetsBinding.instance
      ..addPostFrameCallback((_) {
        if (this.mounted) this.setState(() => this.barTop = barTop);
      })
      ..ensureVisualUpdate();
  }

  @override
  Widget build(BuildContext context) {
    final notice = this.widget.notice;
    final scaffold = Scaffold.of(context);
    // The Scaffold hides the top safe area from its notices.
    final top = MediaQuery.paddingOf(scaffold.context).top;
    final keyboard = MediaQuery.viewInsetsOf(context).bottom;
    final bottom = keyboard > 0
        ? 0.0
        : MediaQuery.viewPaddingOf(context).bottom;
    final floor = max(0.0, _Floor.of(context) - bottom);
    final margin = (notice.margin ?? _margin).resolve(TextDirection.ltr);
    final barTop = scaffold.widget.bottomNavigationBar == null
        ? double.infinity
        : this.barTop;

    return CustomPaint(
      painter: _BarReader(Scaffold.geometryOf(context), this.setBarTop),
      child: barTop == null
          ? null
          : LayoutBuilder(
              builder: (context, page) {
                final foot = min(barTop, page.maxHeight - keyboard - bottom);
                final room = max(0.0, foot - top);
                final words = room - margin.vertical - _padding * 2;
                return ConstrainedBox(
                  constraints: BoxConstraints(maxHeight: room),
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      SnackBar(
                        content: _Words(
                          maxHeight: max(0.0, words),
                          child: notice.content,
                        ),
                        width: notice.width,
                        margin: notice.margin,
                        behavior: notice.behavior,
                        // Leaves taps on the margin to the page.
                        hitTestBehavior: HitTestBehavior.deferToChild,
                        action: notice.action,
                        // Under the words, the action would take more room.
                        actionOverflowThreshold: 1,
                        animation: this.widget.animation,
                      ),
                      // The floor's place, which gives way to a tall notice.
                      Flexible(child: SizedBox(height: floor)),
                    ],
                  ),
                );
              },
            ),
    );
  }
}

/// Reads where the page's bottom bar starts each time the page is laid out.
class _BarReader extends CustomPainter {
  _BarReader(this.page, this.onBarTop) : super(repaint: page);

  final ValueListenable<ScaffoldGeometry> page;
  final ValueChanged<double> onBarTop;

  @override
  void paint(Canvas canvas, Size size) {
    if (this.page.value.bottomNavigationBarTop case final top?) {
      this.onBarTop(top);
    }
  }

  /// Leaves taps beside the notice and on its floor to the page.
  @override
  bool hitTest(Offset position) => false;

  @override
  bool shouldRepaint(_BarReader old) => old.page != this.page;
}

/// A notice's words, which scroll past `maxHeight`. A screen reader has them
/// whole either way.
class _Words extends StatefulWidget {
  const _Words({required this.maxHeight, required this.child});

  final double maxHeight;
  final Widget child;

  @override
  State<_Words> createState() => _WordsState();
}

class _WordsState extends State<_Words> {
  final scroll = ScrollController();

  @override
  void dispose() {
    this.scroll.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final words = ConstrainedBox(
      constraints: BoxConstraints(maxHeight: this.widget.maxHeight),
      child: RawScrollbar(
        controller: this.scroll,
        thumbVisibility: true,
        thumbColor: LxPalette.of(context).background.withValues(alpha: 0.5),
        thickness: 3,
        radius: const Radius.circular(1.5),
        // In the notice's padding, clear of the words.
        crossAxisMargin: -10,
        child: ScrollConfiguration(
          // A desktop would add a scrollbar of its own.
          behavior: ScrollConfiguration.of(context).copyWith(scrollbars: false),
          child: SingleChildScrollView(
            controller: this.scroll,
            child: this.widget.child,
          ),
        ),
      ),
    );
    // A scroll view would keep the words out of the notice's live region.
    return switch (this.widget.child) {
      Text(:final data?) => Semantics(
        label: data,
        child: ExcludeSemantics(child: words),
      ),
      _ => words,
    };
  }
}
