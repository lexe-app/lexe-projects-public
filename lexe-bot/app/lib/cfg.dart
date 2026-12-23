// The app's build config: its flavor, which picks the client it runs, and
// what that client needs.

import 'package:app_rs_dart/ffi/app_rs.dart'
    show AppClient, FailedOpenException;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart' show Pays;
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart' show appFlavor;
import 'package:lexe_bot/app_store.dart'
    show AppStore, FakeAppStore, FakeBuy, StoreKitAppStore;
import 'package:lexe_bot/apple.dart' show ApplePurchases;
import 'package:lexe_bot/logger.dart' as logger;
import 'package:lexe_bot/store.dart' show ClientStore, RemoteServer;
import 'package:lexe_bot/updater.dart'
    show CarriedDrafts, FakeUpdater, SparkleUpdater, UpdateReady, Updater;
import 'package:lexe_bot/widget/components.dart' show pays;

/// The app's flavor, as `--flavor <flavor>` builds it, which picks the client
/// it runs. Each flavor installs apart, under an id and a name of its own.
/// - `design`, the default: the core's fake, with no server.
/// - `dev`: a dev stack of lexe.bot's servers on this machine, at the offset
///   that `--dart-define=LEXE_BOT_DEV_OFFSET=<offset>` names, on
///   `127.0.0.1`. The client writes its address into the cloud home's
///   config, so the device must reach it where the home does, as an Android
///   device does through `adb reverse`.
/// - `staging`: staging's servers.
/// - `prod`: prod's servers, as the store's app, `bot.lexe.app`.
///
/// Flutter has no flavors on Linux and Windows, where
/// `--dart-define=LEXE_BOT_FLAVOR=<flavor>` names one.
const String flavor =
    appFlavor ??
    String.fromEnvironment("LEXE_BOT_FLAVOR", defaultValue: "design");

/// What a test deployment's client carries after the name, so that it isn't
/// taken for production's: null for `prod` and for `design`, whose pictures
/// are the store's.
String? flavorTag(String flavor) => switch (flavor) {
  "staging" => "Staging",
  "dev" => "Dev",
  _ => null,
};

/// The app's name, with the build's tag: `lexe.bot Staging`.
final String appName = switch (flavorTag(flavor)) {
  null => "lexe.bot",
  final tag => "lexe.bot $tag",
};

/// The Store ID of the flavor's product in the Microsoft Store, which only
/// prod has.
const String? microsoftStoreId = flavor == "prod" ? "9PD5WCV5SQ9G" : null;

/// The offset of the dev stack that `dev` runs on.
const int devOffset = int.fromEnvironment("LEXE_BOT_DEV_OFFSET");

/// The backend of the dev stack that `dev` runs.
const String devBackend = "http://127.0.0.1:${3300 + devOffset}";

/// The scenario the fake starts in, by its name in the client's
/// `fake::Scenario`, as `--dart-define=LEXE_BOT_FAKE=<scenario>` says:
/// `signed_out` unless told.
const String fakeScenario = String.fromEnvironment(
  "LEXE_BOT_FAKE",
  defaultValue: "signed_out",
);

/// Whether the staging Mac app keeps the account's secrets in the login
/// keychain, as `--dart-define=LEXE_BOT_MAC_KEYCHAIN=true` says, else in the
/// database. The keychain takes each build signed ad hoc for a new program,
/// which it would ask the user's password to let in, so only CI's staging
/// build, signed for release, sets it. Prod's always keeps them there.
const bool macKeychain = bool.fromEnvironment("LEXE_BOT_MAC_KEYCHAIN");

/// Whether this is the Android app's bundle for Google Play, which takes no
/// payment, as `--dart-define=LEXE_BOT_GOOGLE_PLAY=true` says. Only CI's
/// bundle sets it; the APK beside it takes payment.
const bool googlePlay = bool.fromEnvironment("LEXE_BOT_GOOGLE_PLAY");

/// Whether this is the Mac app's build for the Mac App Store, which takes no
/// payment and has no updater, as `--dart-define=LEXE_BOT_MAC_APP_STORE=true`
/// says. Only `just build-macos-store` sets it, with the Xcode setting of the
/// same name, which leaves Sparkle out.
const bool macAppStore = bool.fromEnvironment("LEXE_BOT_MAC_APP_STORE");

/// Whether the `design` flavor has a fake updater with an update ready, as
/// `--dart-define=LEXE_BOT_FAKE_UPDATE=true` says. Otherwise it has no
/// updater, as no build but CI's has.
const bool fakeUpdate = bool.fromEnvironment("LEXE_BOT_FAKE_UPDATE");

/// The App Store storefront that the `design` flavor's iOS app reads in place
/// of StoreKit's, by its country's three letters, as
/// `--dart-define=LEXE_BOT_FAKE_STOREFRONT=USA` says. Empty unless told, when
/// it reads StoreKit's as every other flavor does.
const String fakeStorefront = String.fromEnvironment(
  "LEXE_BOT_FAKE_STOREFRONT",
);

/// How the `design` flavor's App Store ends each purchase on iOS, as
/// `--dart-define=LEXE_BOT_FAKE_APPLE=<how>` says: `purchased` unless told,
/// `pending`, `cancelled`, `failed` or `unfinished`; `sandbox`, purchased in
/// Apple's sandbox; `offer`, where the plan's introductory offer gives two
/// months for the price of one; `off`, where the Apple account may not buy;
/// or `silent`, where StoreKit gives no prices.
const String fakeApple = String.fromEnvironment(
  "LEXE_BOT_FAKE_APPLE",
  defaultValue: "purchased",
);

/// The App Store the iOS app sells through: in `design`, a fake as
/// [fakeApple] says, which keeps its transactions across restarts of the
/// client, as StoreKit does; else StoreKit, whose plugin starts once.
final AppStore appStore = flavor == "design"
    ? switch (fakeApple) {
        "sandbox" => FakeAppStore(sandbox: true),
        "offer" => FakeAppStore(intro: FakeAppStore.upFront(2, 29.99)),
        "off" => FakeAppStore(canBuy: false),
        "silent" => FakeAppStore(answers: false),
        final how => FakeAppStore(ends: FakeBuy.values.byName(how)),
      }
    : StoreKitAppStore();

/// The app's updater: in `design`, the fake that [fakeUpdate] asks for, if
/// any; else Sparkle's, in a Mac build that has one, which keeps the drafts
/// of a restart in `dataDir`. The Mac App Store's build has none, as the
/// store updates it.
Future<Updater?> openUpdater(String dataDir) async {
  if (flavor == "design") {
    return fakeUpdate
        ? FakeUpdater(const UpdateReady(FakeUpdater.version))
        : null;
  }
  if (macAppStore) return null;
  return SparkleUpdater.open(dataDir);
}

/// Opens the client of the app's [flavor], which keeps what the device holds
/// in `dataDir`, and copies of files in `cacheDir`, with the drafts that a
/// restart into an update `carried`. Where the app sells through Apple, it
/// sells through [appStore].
ClientStore openStore(
  String dataDir,
  String cacheDir, {
  CarriedDrafts? carried,
}) {
  final store = _openStore(dataDir, cacheDir, carried: carried);
  if (pays == Pays.throughApple) ApplePurchases(store, appStore);
  return store;
}

ClientStore _openStore(
  String dataDir,
  String cacheDir, {
  CarriedDrafts? carried,
}) {
  try {
    return switch (flavor) {
      "design" => ClientStore.client(
        AppClient.fake(scenario: fakeScenario, pays: pays),
        carried: carried,
      ),
      "dev" => ClientStore.client(
        AppClient.dev(
          backendUrl: devBackend,
          cloudUrl: "http://127.0.0.1:${3100 + devOffset}",
          deviceName: deviceName,
          dataDir: dataDir,
          cacheDir: cacheDir,
          pays: pays,
        ),
        server: const RemoteServer(devBackend),
        carried: carried,
      ),
      "staging" => _deployed(
        AppClient.staging(
          deviceName: deviceName,
          dataDir: dataDir,
          cacheDir: cacheDir,
          macKeychain: macKeychain,
          pays: pays,
        ),
        staging: true,
        carried: carried,
      ),
      "prod" => _deployed(
        AppClient.prod(
          deviceName: deviceName,
          dataDir: dataDir,
          cacheDir: cacheDir,
          pays: pays,
        ),
        carried: carried,
      ),
      _ => throw ArgumentError.value(flavor, "flavor"),
    };
  } on FailedOpenException catch (e) {
    logger.error("Couldn't open the $flavor client: ${e.error.message}");
    return ClientStore.failed(e.error, carried: carried);
  }
}

/// The store of a deployment's `client`, whose backend its config names.
ClientStore _deployed(
  AppClient client, {
  bool staging = false,
  CarriedDrafts? carried,
}) => ClientStore.client(
  client,
  server: RemoteServer(client.backendUrl()!, staging: staging),
  carried: carried,
);

/// This device's name, for the user to tell their devices apart.
String get deviceName => switch (defaultTargetPlatform) {
  TargetPlatform.android => "Android",
  TargetPlatform.iOS => "iPhone",
  TargetPlatform.macOS => "Mac",
  TargetPlatform.windows => "Windows PC",
  _ => "Computer",
};
