// The key that sends a message, as chosen on this device.

import 'dart:io' show File;

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:lexe_bot/device_choice.dart' show DeviceChoice;
import 'package:lexe_bot/widget/components.dart' show isApple, isDesktop;

/// What sends a message on a desktop: Enter, or only Cmd+Enter or Ctrl+Enter.
enum SendWith {
  enter,
  modEnter;

  /// The key by the names of this device's keyboard, with `enter` as the name
  /// of its Enter.
  String label({String enter = "Enter"}) => switch (this) {
    SendWith.enter => enter,
    SendWith.modEnter => "${isApple ? "Cmd" : "Ctrl"}+$enter",
  };
}

/// The key that sends a message. The app's routes reach it with [SendKey.of].
class SendKey extends DeviceChoice<SendWith> {
  /// A choice kept nowhere, as in tests.
  SendKey(super.value);

  /// The choice kept in `dataDir`, or Enter.
  SendKey.open(String dataDir)
    : super.open(File("$dataDir/send_with"), SendWith.values, SendWith.enter);

  static SendKey of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<SendKeyScope>()!.notifier!;

  /// What sends a message written at `context`: Enter outside a
  /// [SendKeyScope], as where a test shows a box alone.
  static SendWith at(BuildContext context) =>
      context
          .dependOnInheritedWidgetOfExactType<SendKeyScope>()
          ?.notifier!
          .value ??
      SendWith.enter;
}

/// Gives [SendKey.of] its key, and rebuilds those that read it as it changes.
class SendKeyScope extends InheritedNotifier<SendKey> {
  const SendKeyScope({
    super.key,
    required SendKey sendKey,
    required super.child,
  }) : super(notifier: sendKey);
}

/// Whether `event` sends the message in a box that holds `text`. On a desktop,
/// the key chosen does, of Enter and the number pad's Enter; Cmd+Enter and
/// Ctrl+Enter do under either choice. Any other Enter is the field's, which
/// breaks the line: with Shift, or on a phone, whatever is chosen. The Enter
/// that ends an input method's composing picks its text.
bool sendsMessage(KeyEvent event, TextEditingValue text, SendWith sendWith) {
  if (!isDesktop || event is KeyUpEvent) return false;
  final key = event.logicalKey;
  final enter =
      key == LogicalKeyboardKey.enter || key == LogicalKeyboardKey.numpadEnter;
  final keyboard = HardwareKeyboard.instance;
  if (!enter || keyboard.isShiftPressed || text.composing.isValid) return false;
  return sendWith == SendWith.enter ||
      keyboard.isMetaPressed ||
      keyboard.isControlPressed;
}
