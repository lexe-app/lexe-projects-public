// The signed-in app's menus and keyboard shortcuts.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:lexe_bot/cfg.dart' as cfg;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/widget/components.dart' show isDesktop;

/// What the app's menus and shortcuts do, whichever the layout.
class HomeCommands {
  const HomeCommands({
    required this.newChat,
    required this.newIncognito,
    required this.settings,
    required this.routines,
    required this.files,
    required this.credits,
  });

  final VoidCallback newChat;

  /// Starts an incognito chat, where the home that new chats go to offers
  /// them.
  final VoidCallback newIncognito;
  final VoidCallback settings;
  final VoidCallback routines;
  final VoidCallback files;
  final VoidCallback credits;
}

/// The signed-in app's menu bar on macOS, and its shortcuts on the other
/// desktops: a new chat, settings and lock, and on macOS an incognito chat,
/// routines, files and the credit page.
class AppMenus extends StatelessWidget {
  const AppMenus({
    super.key,
    required this.store,
    required this.commands,
    required this.child,
  });

  final ClientStore store;

  final HomeCommands commands;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    void lock() => this.store.dispatch(const rs.LockIntent());

    if (!isDesktop) return this.child;
    if (defaultTargetPlatform != TargetPlatform.macOS) {
      return CallbackShortcuts(
        bindings: {
          const SingleActivator(LogicalKeyboardKey.keyN, control: true):
              this.commands.newChat,
          const SingleActivator(LogicalKeyboardKey.comma, control: true):
              this.commands.settings,
          const SingleActivator(LogicalKeyboardKey.keyL, control: true): lock,
        },
        child: Focus(autofocus: true, child: this.child),
      );
    }

    PlatformMenuItem item(
      String label,
      LogicalKeyboardKey key, {
      bool shift = false,
      VoidCallback? onSelected,
      Intent? intent,
    }) => PlatformMenuItem(
      label: label,
      shortcut: SingleActivator(key, meta: true, shift: shift),
      onSelected: onSelected,
      onSelectedIntent: intent,
    );

    return ListenableBuilder(
      listenable: this.store.homes,
      builder: (context, child) => PlatformMenuBar(
        menus: [
          PlatformMenu(
            label: cfg.appName,
            menus: [
              const PlatformProvidedMenuItem(
                type: PlatformProvidedMenuItemType.about,
              ),
              PlatformMenuItemGroup(
                members: [
                  item(
                    "Settings…",
                    LogicalKeyboardKey.comma,
                    onSelected: this.commands.settings,
                  ),
                  PlatformMenuItem(
                    label: "Credits…",
                    onSelected: this.commands.credits,
                  ),
                  item("Lock", LogicalKeyboardKey.keyL, onSelected: lock),
                ],
              ),
              const PlatformMenuItemGroup(
                members: [
                  PlatformProvidedMenuItem(
                    type: PlatformProvidedMenuItemType.servicesSubmenu,
                  ),
                ],
              ),
              const PlatformMenuItemGroup(
                members: [
                  PlatformProvidedMenuItem(
                    type: PlatformProvidedMenuItemType.hide,
                  ),
                  PlatformProvidedMenuItem(
                    type: PlatformProvidedMenuItemType.hideOtherApplications,
                  ),
                  PlatformProvidedMenuItem(
                    type: PlatformProvidedMenuItemType.showAllApplications,
                  ),
                ],
              ),
              const PlatformProvidedMenuItem(
                type: PlatformProvidedMenuItemType.quit,
              ),
            ],
          ),
          PlatformMenu(
            label: "File",
            menus: [
              item(
                "New Chat",
                LogicalKeyboardKey.keyN,
                onSelected: this.commands.newChat,
              ),
              if (this.store.offersIncognito)
                PlatformMenuItem(
                  label: "New Incognito Chat",
                  onSelected: this.commands.newIncognito,
                ),
              PlatformMenuItem(
                label: "Routines…",
                onSelected: this.commands.routines,
              ),
              PlatformMenuItem(
                label: "Files…",
                onSelected: this.commands.files,
              ),
            ],
          ),
          PlatformMenu(
            label: "Edit",
            menus: [
              PlatformMenuItemGroup(
                members: [
                  item(
                    "Undo",
                    LogicalKeyboardKey.keyZ,
                    intent: const UndoTextIntent(
                      SelectionChangedCause.keyboard,
                    ),
                  ),
                  item(
                    "Redo",
                    LogicalKeyboardKey.keyZ,
                    shift: true,
                    intent: const RedoTextIntent(
                      SelectionChangedCause.keyboard,
                    ),
                  ),
                ],
              ),
              PlatformMenuItemGroup(
                members: [
                  item(
                    "Cut",
                    LogicalKeyboardKey.keyX,
                    intent: const CopySelectionTextIntent.cut(
                      SelectionChangedCause.keyboard,
                    ),
                  ),
                  item(
                    "Copy",
                    LogicalKeyboardKey.keyC,
                    intent: CopySelectionTextIntent.copy,
                  ),
                  item(
                    "Paste",
                    LogicalKeyboardKey.keyV,
                    intent: const PasteTextIntent(
                      SelectionChangedCause.keyboard,
                    ),
                  ),
                  item(
                    "Select All",
                    LogicalKeyboardKey.keyA,
                    intent: const SelectAllTextIntent(
                      SelectionChangedCause.keyboard,
                    ),
                  ),
                ],
              ),
            ],
          ),
          const PlatformMenu(
            label: "Window",
            menus: [
              PlatformProvidedMenuItem(
                type: PlatformProvidedMenuItemType.minimizeWindow,
              ),
              PlatformProvidedMenuItem(
                type: PlatformProvidedMenuItemType.zoomWindow,
              ),
              PlatformProvidedMenuItem(
                type: PlatformProvidedMenuItemType.toggleFullScreen,
              ),
              PlatformProvidedMenuItem(
                type: PlatformProvidedMenuItemType.arrangeWindowsInFront,
              ),
            ],
          ),
        ],
        child: child,
      ),
      child: this.child,
    );
  }
}
