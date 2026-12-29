// Quitting the app on a desktop. The system asks the app before it quits,
// and the app holds the quit while an edit of a file has something to lose.

import 'dart:async' show unawaited;
import 'dart:ui' show AppExitResponse, AppExitType;

import 'package:flutter/foundation.dart'
    show TargetPlatform, defaultTargetPlatform;
import 'package:flutter/services.dart' show MethodChannel, ServicesBinding;
import 'package:lexe_bot/file_edit.dart' show FileEdits, editsOf;
import 'package:lexe_bot/store.dart' show ClientStore;

/// The Mac app's window, as `macos/Runner/MainFlutterWindow.swift` has it.
const MethodChannel _window = MethodChannel("lexe.bot/window");

/// Answers the system's request to quit `store`'s app, which comes of Quit in
/// the menu or the Dock, and of the window's close button. With no edit of a
/// file at stake, the app quits as asked. Else the quit is called off, the
/// window comes forward, and the edit asks its own question over whatever is
/// in front: the answer that lets the edit go quits the app, by `quit`.
///
/// The quit is called off at once, and not held until the answer: the Mac
/// takes a second request, while a first waits, as leave to quit unasked.
Future<AppExitResponse> onQuitAsked(
  ClientStore store, {
  void Function() quit = _quit,
}) async {
  final edits = editsOf(store);
  if (!edits.atStake) return AppExitResponse.exit;
  unawaited(_askToQuit(edits, quit));
  return AppExitResponse.cancel;
}

/// Asks `edits`' question where its user sees it, and quits the app unless
/// the answer keeps an edit.
Future<void> _askToQuit(FileEdits edits, void Function() quit) async {
  unawaited(_showWindow());
  if (await edits.mayLeave()) quit();
}

/// Quits the app with no more asked, as the question is answered.
void _quit() =>
    unawaited(ServicesBinding.instance.exitApplication(AppExitType.required));

/// Brings the app's window forward on a Mac, where a quit may come while the
/// app is hidden or behind another. The app has no such call on Windows and
/// Linux: a close from the taskbar leaves a minimized window as it is, with
/// the question in it.
Future<void> _showWindow() async {
  if (defaultTargetPlatform != TargetPlatform.macOS) return;
  await _window.invokeMethod<void>("show");
}
