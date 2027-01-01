// The live view of a chat's tab in its home's browser, over the whole
// screen.

import 'dart:async' show unawaited;
import 'dart:typed_data' show Uint8List;
import 'dart:ui' as ui;

import 'package:app_rs_dart/ffi/app_rs.dart'
    show AppLiveView, AppLiveViewInterface, FailedCallException;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ClosedLiveViewEvent,
        FrameLiveViewEvent,
        LiveControl,
        LiveViewEvent,
        LiveViewState,
        PausedLiveViewEvent,
        StateLiveViewEvent;
import 'package:flutter/material.dart';
import 'package:lexe_bot/live_view.dart'
    show OpenLiveView, leaveKeys, liveWaitWords;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxIcons, LxPalette, Space;
import 'package:lexe_bot/widget/components.dart'
    show ErrorLine, Spinner, isDesktop, smallButton;
import 'package:lexe_bot/widget/live_stage.dart'
    show LiveStage, StageFrame, StageKeys;

/// Opens the live view of chat `chat`'s tab on home `home` over the whole
/// screen, taking the tab's control once it shows if `control`.
Future<void> openLiveView(
  BuildContext context,
  ClientStore store, {
  required String chat,
  required String home,
  required bool control,
}) => Navigator.of(context).push(
  MaterialPageRoute(
    fullscreenDialog: true,
    builder: (_) => LiveViewPage(
      open: store.liveView,
      store: store,
      chat: chat,
      home: home,
      control: control,
    ),
  ),
);

/// The live view of chat `chat`'s tab on home `home`, as `open` opens it.
/// It takes the tab's control once the tab shows if `control`. Close and
/// Back close it, which gives back the control, and it is hidden while the
/// app is. Its frame is a [LiveStage]. It goes at once with its chat, and
/// once the view closed it holds nothing of the tab.
class LiveViewPage extends StatefulWidget {
  const LiveViewPage({
    super.key,
    required this.open,
    required this.store,
    required this.chat,
    required this.home,
    this.control = false,
    this.decode = decodeFrame,
  });

  final OpenLiveView open;

  /// The homes and the credit, for the wait before the first frame.
  final ClientStore store;
  final String chat;
  final String home;
  final bool control;

  /// Decodes a frame's picture.
  final Future<ui.Image> Function(Uint8List data) decode;

  @override
  State<LiveViewPage> createState() => _LiveViewPageState();
}

/// Decodes a frame's picture, keeping no copy, as an image cache would.
Future<ui.Image> decodeFrame(Uint8List data) async {
  final codec = await ui.instantiateImageCodec(data);
  final frame = await codec.getNextFrame();
  codec.dispose();
  return frame.image;
}

class _LiveViewPageState extends State<LiveViewPage> {
  AppLiveViewInterface? view;
  bool ended = false;

  /// The tab as last told, and its last frame.
  LiveViewState? tab;
  StageFrame? frame;

  /// The home's words once the view closed.
  String? closed;
  bool paused = false;

  /// A take or give back waits for the home.
  bool busy = false;
  String? refused;

  /// The tab showed, so the control asked for on opening was taken.
  bool shown = false;
  int stageWidth = 0;

  final controlButton = FocusNode();
  final keys = StageKeys();

  late final VoidCallback stopForgetting;

  bool get mine => this.tab?.control == LiveControl.mine;

  @override
  void initState() {
    super.initState();
    this.stopForgetting = this.widget.store.onForget(this.forget);
    unawaited(this.run());
  }

  @override
  void dispose() {
    this.ended = true;
    this.stopForgetting();
    final view = this.view;
    view?.close();
    if (view is AppLiveView) view.dispose();
    this.frame?.image.dispose();
    this.controlButton.dispose();
    this.keys.dispose();
    super.dispose();
  }

  /// Takes the page away as the store forgets its chat, or every chat. A
  /// pop's transition would still draw the tab.
  void forget(Set<String>? chats) {
    if (chats != null && !chats.contains(this.widget.chat)) return;
    final route = ModalRoute.of(this.context)!;
    if (route.isActive) Navigator.of(this.context).removeRoute(route);
  }

  /// Opens the view, then shows what it tells until it closes.
  Future<void> run() async {
    final AppLiveViewInterface view;
    try {
      final window = ui.PlatformDispatcher.instance.views.first;
      view = this.widget.open(
        this.widget.chat,
        window.physicalSize.width.round(),
      );
    } on FailedCallException catch (e) {
      this.setState(() => this.closed = e.error.message);
      return;
    }
    this.view = view;
    while (!this.ended) {
      final event = (await view.next()).event;
      if (this.ended || !await this.show(event)) return;
    }
  }

  /// Shows `event`; false once the view closed.
  Future<bool> show(LiveViewEvent event) async {
    switch (event) {
      case FrameLiveViewEvent(
        :final data,
        :final width,
        :final height,
        :final view,
      ):
        final image = await this.widget.decode(data);
        if (this.ended) {
          image.dispose();
          return false;
        }
        // The image drawn holds its own handle, so the last one goes at once.
        final last = this.frame?.image;
        final page = Size(width.toDouble(), height.toDouble());
        this.setState(() => this.frame = (image: image, page: page));
        last?.dispose();
        this.told(view);
      case StateLiveViewEvent(:final view):
        this.told(view);
      case PausedLiveViewEvent():
        this.setState(() => this.paused = true);
      case ClosedLiveViewEvent(:final why):
        final last = this.frame?.image;
        this.setState(() {
          this.closed = why;
          this.tab = null;
          this.frame = null;
          this.paused = false;
        });
        last?.dispose();
        return false;
    }
    return true;
  }

  void told(LiveViewState state) {
    this.setState(() => this.tab = state);
    if (this.widget.control && !this.shown && !this.mine) {
      unawaited(this.take(true));
    }
    this.shown = true;
  }

  /// Takes the tab's control, or gives it back; says a refusal.
  Future<void> take(bool take) async {
    final view = this.view;
    if (view == null || this.busy) return;
    this.setState(() {
      this.busy = true;
      this.refused = null;
    });
    String? refused;
    try {
      await (take ? view.takeControl() : view.giveBack());
    } on FailedCallException catch (e) {
      refused = e.error.message;
    }
    if (!this.mounted) return;
    this.setState(() {
      this.busy = false;
      this.refused = refused;
    });
  }

  void goOn() {
    this.setState(() => this.paused = false);
    this.view?.goOn();
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final tab = this.tab;
    final doing = this.paused
        ? "Paused"
        : this.closed != null
        ? "Closed"
        : switch (tab?.control) {
            LiveControl.mine => "You have control",
            LiveControl.other => "Another device has control",
            _ => "Watching",
          };
    final small = context.fonts.fontUI.copyWith(
      fontSize: Fonts.size200,
      color: p.fgSecondary,
    );
    Widget line(Widget child) => Padding(
      padding: const EdgeInsets.fromLTRB(Space.s400, 0, Space.s400, Space.s200),
      child: child,
    );

    final head = Padding(
      padding: const EdgeInsets.all(Space.s200),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              IconButton(
                tooltip: "Close",
                onPressed: () => Navigator.of(context).pop(),
                icon: const Icon(LxIcons.close),
              ),
              const SizedBox(width: Space.s200),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      (tab?.title ?? "").isEmpty
                          ? "Your agent's browser"
                          : tab!.title,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: context.fonts.fontUI.copyWith(
                        fontSize: Fonts.size250,
                        fontVariations: [context.fonts.weightMedium],
                      ),
                    ),
                    if (tab?.host case final host?)
                      Text(
                        host,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: small,
                      ),
                  ],
                ),
              ),
            ],
          ),
          Padding(
            padding: const EdgeInsets.fromLTRB(
              Space.s200,
              Space.s200,
              Space.s200,
              0,
            ),
            child: Row(
              children: [
                Icon(
                  this.mine ? LxIcons.pointer : LxIcons.visibility,
                  size: 16,
                  color: p.fgSecondary,
                ),
                const SizedBox(width: Space.s100),
                Expanded(
                  child: Semantics(
                    liveRegion: true,
                    child: Text(doing, style: small),
                  ),
                ),
                if (this.mine) ...[
                  OutlinedButton.icon(
                    onPressed: this.keys.raise,
                    style: smallButton(context),
                    icon: const Icon(LxIcons.keyboard, size: 16),
                    label: const Text("Keyboard"),
                  ),
                  const SizedBox(width: Space.s200),
                ],
                FilledButton(
                  focusNode: this.controlButton,
                  onPressed:
                      this.busy ||
                          tab == null ||
                          this.paused ||
                          this.closed != null
                      ? null
                      : () => this.take(!this.mine),
                  style: smallButton(context),
                  child: Text(this.mine ? "Give back control" : "Take control"),
                ),
              ],
            ),
          ),
        ],
      ),
    );

    return Scaffold(
      backgroundColor: p.background,
      body: SafeArea(
        child: Semantics(
          container: true,
          label: "Your agent's browser",
          explicitChildNodes: true,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              head,
              if (this.refused case final refused?) line(ErrorLine(refused)),
              if (tab?.waiting == true && this.closed == null)
                line(
                  Text(
                    "Your agent is waiting for you to give back the browser.",
                    style: context.fonts.fontUI.copyWith(
                      fontSize: Fonts.size200,
                    ),
                  ),
                ),
              if (this.mine && isDesktop)
                line(
                  Text(
                    "What you type goes to the page. Press $leaveKeys to "
                    "come back here.",
                    style: small,
                  ),
                ),
              Expanded(
                child: ColoredBox(
                  color: p.sunken,
                  child: LayoutBuilder(
                    builder: (context, constraints) {
                      this.resize(context, constraints);
                      return LiveStage(
                        frame: this.frame,
                        cover: this.cover(context),
                        control: this.mine,
                        keys: this.keys,
                        onInput: (events) => this.view?.input(events: events),
                        onLeave: this.controlButton.requestFocus,
                        onHidden: (hidden) =>
                            this.view?.setHidden(hidden: hidden),
                        label: "The page in your agent's browser",
                        typeLabel: "Type to the page",
                      );
                    },
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  /// Tells the view the stage's width in pixels as it changes.
  void resize(BuildContext context, BoxConstraints constraints) {
    final width =
        (constraints.maxWidth * MediaQuery.devicePixelRatioOf(context)).round();
    if (width == this.stageWidth) return;
    this.stageWidth = width;
    this.view?.resize(maxWidth: width);
  }

  /// What shows in the frame's place, if anything.
  Widget? cover(BuildContext context) {
    final p = LxPalette.of(context);
    final notice = context.fonts.fontUI.copyWith(
      fontSize: Fonts.size200,
      color: p.fgSecondary,
    );

    if (this.closed case final closed?) {
      return Center(
        child: Padding(
          padding: const EdgeInsets.all(Space.s500),
          child: ErrorLine(closed),
        ),
      );
    }
    if (this.paused) {
      return Center(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(
              "Paused",
              style: context.fonts.fontUI.copyWith(
                fontSize: Fonts.size250,
                fontVariations: [context.fonts.weightMedium],
              ),
            ),
            const SizedBox(height: Space.s300),
            OutlinedButton.icon(
              // A pause takes the frame and the control away, and the
              // focus with them.
              autofocus: true,
              onPressed: this.goOn,
              style: smallButton(context),
              icon: const Icon(LxIcons.run, size: 16),
              label: const Text("Resume"),
            ),
          ],
        ),
      );
    }
    if (this.frame != null) return null;
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(Space.s500),
        child: ListenableBuilder(
          listenable: Listenable.merge([
            this.widget.store.homes,
            this.widget.store.credits,
          ]),
          builder: (context, _) => Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              const Spinner(size: 16),
              const SizedBox(width: Space.s300),
              Flexible(
                child: Text(
                  liveWaitWords(
                    this.widget.store.home(this.widget.home),
                    this.widget.store.readCredit,
                  ),
                  style: notice,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
