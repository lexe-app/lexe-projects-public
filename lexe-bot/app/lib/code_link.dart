// A code from its mail's link, `https://<host>/code/app#<code>`, which the
// Android app claims, as `MainActivity.kt` hands the link on: to the code
// step on screen, or with none, to a dialog that shows the code.

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart' show MethodChannel;
import 'package:flutter/widgets.dart';

const MethodChannel _channel = MethodChannel("lexe.bot/code_link");

/// The code of `link`, if it is a code mail's link to the server at `origin`:
/// `https://<origin's host>/code/app#<code>`. Null for any other link, as
/// for `/open`'s.
String? codeOfLink(String link, String origin) {
  final uri = Uri.tryParse(link);
  if (uri == null) return null;
  final server = Uri.parse(origin);
  final ours =
      uri.scheme == "https" &&
      uri.userInfo.isEmpty &&
      uri.host == server.host &&
      uri.port == (server.hasPort ? server.port : 443) &&
      uri.path == "/code/app" &&
      !uri.hasQuery;
  return ours ? _parseCode(uri.fragment) : null;
}

/// `text` as a code, in lowercase as mails print it: six letters and digits,
/// or eight with a dash after the fourth, which `text` may lack. Null for
/// anything else. The same as `parseCode` in
/// `web/src/session/mailedCode.ts`.
String? _parseCode(String text) {
  final code = text.trim().toLowerCase();
  if (RegExp(r"^[a-z0-9]{6}$").hasMatch(code)) return code;
  final halves = RegExp(r"^([a-z0-9]{4})-?([a-z0-9]{4})$").firstMatch(code);
  return halves == null ? null : "${halves[1]}-${halves[2]}";
}

/// The last code that a link brought, until something takes it: the code
/// step on screen, or with none, whoever listens here, with [take]. Anyone
/// can make such a link, so a code is only ever shown, never sent, and a
/// link is never logged.
class CodeLinks extends ChangeNotifier {
  /// Takes links to the server at `origin`, asked at each link, as a restart
  /// of the client may find another.
  CodeLinks(this._origin);

  final String Function() _origin;

  /// The code that nothing has taken.
  String? _code;

  /// The code steps on screen, the newest last.
  final List<ValueSetter<String>> _steps = [];

  static CodeLinks? maybeOf(BuildContext context) =>
      context.getInheritedWidgetOfExactType<CodeLinksScope>()?.links;

  /// Whether a code waits for whoever listens, as no code step is there to
  /// take it.
  bool get waiting => this._code != null && this._steps.isEmpty;

  /// Takes the link that started the app, and each that comes while it runs.
  /// Only Android's app claims any, so elsewhere this does nothing.
  Future<void> open() async {
    if (defaultTargetPlatform != TargetPlatform.android) return;
    _channel.setMethodCallHandler((call) async {
      if (call.method == "link") this._receive(call.arguments as String);
    });
    final first = await _channel.invokeMethod<String>("take");
    // A link that came meanwhile is newer.
    if (first != null && this._code == null) this._receive(first);
  }

  void _receive(String link) {
    final code = codeOfLink(link, this._origin());
    if (code == null) return;
    this._code = code;
    this._offer();
    if (this.waiting) this.notifyListeners();
  }

  /// The code, which no one else then gets.
  String? take() {
    final code = this._code;
    this._code = null;
    return code;
  }

  /// Gives the code to the newest code step, if there are both.
  void _offer() {
    if (this._steps.isEmpty) return;
    if (this.take() case final code?) this._steps.last(code);
  }

  /// Adds a code step, whose field `fill` fills, until [removeStep]. It gets
  /// a code that already waits after this frame, as a field can't change
  /// while it is built.
  void addStep(ValueSetter<String> fill) {
    this._steps.add(fill);
    if (this._code != null) {
      WidgetsBinding.instance.addPostFrameCallback((_) => this._offer());
    }
  }

  void removeStep(ValueSetter<String> fill) => this._steps.remove(fill);
}

/// Gives [CodeLinks.maybeOf] its links, in an app that has them.
class CodeLinksScope extends InheritedWidget {
  const CodeLinksScope({super.key, required this.links, required super.child});

  final CodeLinks? links;

  @override
  bool updateShouldNotify(CodeLinksScope oldWidget) =>
      this.links != oldWidget.links;
}
