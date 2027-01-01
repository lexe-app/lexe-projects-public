import 'dart:math' show max, min;

import 'package:flutter/material.dart';
import 'package:lexe_bot/style.dart' show Fonts;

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
    messenger.showSnackBar(notice);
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
      messenger.showSnackBar(notice);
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
  Widget build(BuildContext context) {
    // Where little height is left, as over a phone's keyboard at the largest
    // text, a notice of four lines stays whole and covers part of the floor.
    final text = MediaQuery.textScalerOf(context).scale(Fonts.size200);
    final notice = 4.0 * text * Fonts.fontUI.height! + 48.0;
    final height =
        MediaQuery.heightOf(context) - MediaQuery.viewInsetsOf(context).bottom;
    return Scaffold(
      body: this.widget.body,
      // A Scaffold shows its notices above its floating button. This one is
      // empty: a margin on the notice would take the floor's place for a
      // screen reader.
      floatingActionButtonLocation: const _FloorLocation(),
      floatingActionButton: SizedBox(
        height: min(this.floor, max(0.0, height - notice)),
      ),
    );
  }
}

class _FloorLocation extends FloatingActionButtonLocation {
  const _FloorLocation();

  @override
  Offset getOffset(ScaffoldPrelayoutGeometry geometry) => Offset(
    0,
    geometry.contentBottom - geometry.floatingActionButtonSize.height,
  );
}
