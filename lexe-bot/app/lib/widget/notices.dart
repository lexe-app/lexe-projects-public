import 'package:flutter/material.dart';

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
