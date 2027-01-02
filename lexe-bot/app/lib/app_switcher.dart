// The app in the phone's app switcher, which keeps a picture of an app's last
// screen on disk.

import 'dart:async' show unawaited;

import 'package:flutter/services.dart' show OptionalMethodChannel;
import 'package:lexe_bot/store.dart' show ClientStore;

/// The runner's, as `ios/Runner/AppDelegate.swift` and Android's
/// `MainActivity.kt` have it. The desktops save no such picture, so their
/// runners don't answer.
const _channel = OptionalMethodChannel("lexe.bot/app_switcher");

/// Has the runner hide the app's screen in the app switcher for as long as
/// `store` holds an incognito chat, until [dispose].
class SwitcherPrivacy {
  SwitcherPrivacy(this._store) {
    this._store.chats.addListener(this._update);
    this._update();
  }

  final ClientStore _store;

  /// What the runner was last told.
  bool _hidden = false;

  void dispose() {
    this._store.chats.removeListener(this._update);
    this._hide(false);
  }

  void _update() => this._hide(this._store.hasIncognito);

  void _hide(bool hide) {
    if (hide == this._hidden) return;
    this._hidden = hide;
    unawaited(_channel.invokeMethod<void>("hide", hide));
  }
}
