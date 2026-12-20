// The view of a cloud home's desktop: its words, as the web's view says
// them.

import 'package:app_rs_dart/ffi/app_rs.dart' show AppDesktopViewInterface;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart' show DesktopStep;

/// Opens the client's view of home `home`'s desktop, which wakes it.
typedef OpenDesktopView = AppDesktopViewInterface Function(String home);

/// What the view says on the way to the screen at `step`; none once it is
/// open.
String? desktopWaitWords(DesktopStep step) => switch (step) {
  DesktopStep.waking => "Waking Cloud…",
  DesktopStep.checking => "Checking Cloud's server…",
  DesktopStep.connecting => "Connecting to the desktop…",
  DesktopStep.reconnecting => "Reconnecting to the desktop…",
  DesktopStep.open => null,
};
