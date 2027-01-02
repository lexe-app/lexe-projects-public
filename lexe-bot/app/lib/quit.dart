// Quitting the app on a desktop. The system asks the app before it quits,
// and the app holds the quit while it would lose an incognito chat, or text
// in an edit of a file.

import 'dart:async' show unawaited;
import 'dart:ui' show AppExitResponse, AppExitType;

import 'package:flutter/foundation.dart'
    show TargetPlatform, ValueNotifier, defaultTargetPlatform;
import 'package:flutter/services.dart' show MethodChannel, ServicesBinding;
import 'package:lexe_bot/file_edit.dart' show editsOf;
import 'package:lexe_bot/store.dart' show ClientStore;

/// The Mac app's window, as `macos/Runner/MainFlutterWindow.swift` has it.
const MethodChannel _window = MethodChannel("lexe.bot/window");

/// Whether a store's app asks about a quit, for the page of an update, which
/// would hide the question.
ValueNotifier<bool> quitQuestionOf(ClientStore store) =>
    _questions[store] ??= ValueNotifier(false);

final Expando<ValueNotifier<bool>> _questions = Expando();

/// Answers the system's request to quit `store`'s app, which comes of Quit in
/// the menu or the Dock, and of the window's close button. With no incognito
/// chat and no edit of a file at stake, the app quits as asked. Else the quit
/// is called off, the window comes forward, and over whatever is in front,
/// `mayLoseIncognito` asks about the chats, then the edit asks its own
/// question: the answers that let them go quit the app, by `quit`.
///
/// The quit is called off at once, and not held until the answer: the Mac
/// takes a second request, while a first waits, as leave to quit unasked.
Future<AppExitResponse> onQuitAsked(
  ClientStore store, {
  required Future<bool> Function() mayLoseIncognito,
  void Function() quit = _quit,
}) async {
  if (!store.hasIncognito && !editsOf(store).atStake) {
    return AppExitResponse.exit;
  }
  unawaited(_askToQuit(store, mayLoseIncognito, quit));
  return AppExitResponse.cancel;
}

/// Asks the questions where their user sees them, and quits the app unless an
/// answer keeps a chat or an edit. While they wait for an answer, another
/// request only brings them forward.
Future<void> _askToQuit(
  ClientStore store,
  Future<bool> Function() mayLoseIncognito,
  void Function() quit,
) async {
  unawaited(_showWindow());
  final asking = quitQuestionOf(store);
  if (asking.value) return;
  asking.value = true;
  try {
    if (store.hasIncognito && !await mayLoseIncognito()) return;
    if (await editsOf(store).mayLeave()) quit();
  } finally {
    asking.value = false;
  }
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
