import 'dart:async' show unawaited;

import 'package:app_rs_dart/ffi/app_rs.dart' as app_rs;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as lexe_bot_client;
import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/material.dart';
import 'package:intl/intl_standalone.dart' as intl_standalone;
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/appearance.dart' show Appearance;
import 'package:lexe_bot/cfg.dart' as cfg;
import 'package:lexe_bot/code_link.dart' show CodeLinks;
import 'package:lexe_bot/date_format.dart' as date_format;
import 'package:lexe_bot/logger.dart' as logger;
import 'package:lexe_bot/send_key.dart' show SendKey;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/transfers.dart' show PlatformSaver;
import 'package:lexe_bot/updater.dart'
    show CarriedDrafts, SparkleUpdater, Updater;
import 'package:path_provider/path_provider.dart'
    show getApplicationCacheDirectory, getApplicationSupportDirectory;

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  // Fails at once if the bindings and the library they load disagree.
  app_rs.ensureInitialized();
  lexe_bot_client.ensureInitialized();
  logger.init();
  // The PDFs that earlier runs opened in the system's viewer.
  unawaited(PlatformSaver.clearPreviews());
  // Dates and times in the device's locale.
  await intl_standalone.findSystemLocale();
  await date_format.initializeDateLocaleData();
  final cacheDir = await getApplicationCacheDirectory();
  // Each flavor installs apart, with a directory of its own. On Windows, a
  // domain's roaming profiles carry the support directory, in %APPDATA%, to
  // the user's other PCs, with the device's own secret. So there the app
  // keeps its data in the local profile instead, which path_provider gives
  // as the cache directory: `%LOCALAPPDATA%\<company>\<product>`.
  final dir = defaultTargetPlatform == TargetPlatform.windows
      ? cacheDir
      : await getApplicationSupportDirectory();
  final dataDir = dir.path;
  runApp(
    _Main(
      dataDir: dataDir,
      cacheDir: cacheDir.path,
      appearance: Appearance.open(dataDir),
      sendKey: SendKey.open(dataDir),
      updater: await cfg.openUpdater(dataDir),
      carried: SparkleUpdater.takeDrafts(dataDir),
    ),
  );
}

/// The app over its client, which it opens again on a restart, as after the
/// client failed.
class _Main extends StatefulWidget {
  const _Main({
    required this.dataDir,
    required this.cacheDir,
    required this.appearance,
    required this.sendKey,
    required this.updater,
    required this.carried,
  });

  final String dataDir;
  final String cacheDir;
  final Appearance appearance;
  final SendKey sendKey;
  final Updater? updater;

  /// The drafts that a restart into an update carried.
  final CarriedDrafts? carried;

  @override
  State<_Main> createState() => _MainState();
}

class _MainState extends State<_Main> {
  late ClientStore store = cfg.openStore(
    this.widget.dataDir,
    this.widget.cacheDir,
    carried: this.widget.carried,
  );

  late final CodeLinks codeLinks = CodeLinks(() => this.store.server.web);

  @override
  void initState() {
    super.initState();
    unawaited(this.codeLinks.open());
  }

  void restart() {
    this.store.close();
    this.setState(
      () =>
          this.store = cfg.openStore(this.widget.dataDir, this.widget.cacheDir),
    );
  }

  @override
  Widget build(BuildContext context) => LexeBotApp(
    key: ObjectKey(this.store),
    store: this.store,
    appearance: this.widget.appearance,
    sendKey: this.widget.sendKey,
    codeLinks: this.codeLinks,
    onRestart: this.restart,
    updater: this.widget.updater,
  );
}
