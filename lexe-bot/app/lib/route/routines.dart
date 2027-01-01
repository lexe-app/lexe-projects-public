// Routines: prompts that a home runs on a schedule.

import 'dart:async' show unawaited;

import 'package:app_rs_dart/ffi/app_rs.dart' as rs;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ApprovalMode,
        AsleepHomeState,
        AtScheduleView,
        ChatRoutineChatView,
        ChatSummary,
        CronScheduleView,
        DeleteRoutineIntent,
        FailedHomeState,
        FreshRoutineChatView,
        HomeKind,
        HomeView,
        Intent,
        NoComputerHomeState,
        OfflineHomeState,
        OwnRoutineChatView,
        RoutineChatView,
        RoutineView,
        RunRoutineIntent,
        SaveRoutineIntent,
        ScheduleView,
        SettingsView,
        UnknownScheduleView,
        WontRunMissedView;
import 'package:flutter/material.dart' hide Intent;
import 'package:lexe_bot/about.dart' show zoneName;
import 'package:lexe_bot/date_format.dart' as date_format;
import 'package:lexe_bot/file_edit.dart' show editsOf;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxBreakpoints, LxIcons, LxPalette, Space;
import 'package:lexe_bot/widget/components.dart'
    show
        AppAlertDialog,
        FieldDialog,
        Spinner,
        WholeWords,
        WordedField,
        confirmForGood,
        fitsWords,
        openPage;
import 'package:lexe_bot/widget/menu.dart' show MoreMenu, MoreMenuItem;
import 'package:lexe_bot/widget/posting_to.dart' show PostingTo;

/// Opens the routines: a page on a phone, a dialog on a wide screen. Their
/// link to a chat closes every page over the chats, then calls `onChat`.
Future<void> openRoutines(
  BuildContext context,
  ClientStore store, {
  required ValueChanged<String> onChat,
}) => openPage(
  context,
  (inDialog) => RoutinesPage(store: store, onChat: onChat, inDialog: inDialog),
);

class RoutinesPage extends StatelessWidget {
  const RoutinesPage({
    super.key,
    required this.store,
    required this.onChat,
    this.inDialog = false,
  });

  final ClientStore store;

  /// Opens a chat, after the link to it closes every page over the chats.
  final ValueChanged<String> onChat;

  /// Shown in a dialog, which closes, rather than a page, which goes back.
  final bool inDialog;

  @override
  Widget build(BuildContext context) {
    final store = this.store;
    final p = LxPalette.of(context);
    final background = this.inDialog ? p.surface : p.background;
    return Scaffold(
      backgroundColor: background,
      appBar: AppBar(
        backgroundColor: background,
        title: const Text("Routines"),
        automaticallyImplyLeading: false,
        leading: IconButton(
          tooltip: "Close",
          onPressed: () => Navigator.of(context).pop(),
          icon: Icon(this.inDialog ? LxIcons.close : LxIcons.back),
        ),
        actions: [
          IconButton(
            tooltip: "New routine",
            onPressed: () => editRoutine(context, store, null),
            icon: const Icon(LxIcons.add),
          ),
          const SizedBox(width: Space.s100),
        ],
      ),
      body: RoutinesContent(store: store, onChat: this.onChat, scrolls: true),
    );
  }
}

/// Routine controls used by Chats and the Settings details.
class RoutinesContent extends StatelessWidget {
  /// Shows the whole list, or the one routine that needs its Cloud key.
  const RoutinesContent({
    super.key,
    required this.store,
    required this.onChat,
    this.routine,
    this.scrolls = false,
  });

  /// Supplies routines, their homes and the account's approval choices.
  final ClientStore store;

  /// Opens a routine's chat after the pages over Chats have closed.
  final ValueChanged<String> onChat;

  /// The affected routine when opened from a Settings warning.
  final String? routine;

  /// Scrolls in the standalone page. Settings supplies its own scroll view.
  final bool scrolls;

  @override
  Widget build(BuildContext context) {
    final store = this.store;
    return ListenableBuilder(
      listenable: Listenable.merge([
        store.routines,
        store.settings,
        store.homes,
        store.chats,
      ]),
      builder: (context, _) {
        final routines = this.routine == null
            ? store.routines.value
            : store.routines.value.where((entry) => entry.id == this.routine);
        final settings = store.settings.value;
        final children = <Widget>[
          if (asksFirst(settings, routines)) const _AsksFirst(),
          if (routines.isEmpty && this.routine == null)
            _NoRoutines(onNew: () => editRoutine(context, store, null)),
          for (final routine in routines)
            _RoutineTile(
              key: ValueKey(routine.id),
              routine: routine,
              home: store.home(routine.home),
              chatTitle: _chatTitle(store, routine.posts),
              onEdit: () => editRoutine(context, store, routine),
              onChat: (chat) async {
                // Every page goes, Files too, which an edit may be in.
                final edits = editsOf(store);
                if (edits.editing &&
                    (!await edits.mayLeave() || !context.mounted)) {
                  return;
                }
                Navigator.of(context).popUntil((route) => route.isFirst);
                this.onChat(chat);
              },
              onEnable: (enabled) =>
                  store.dispatch(_save(routine, enabled: enabled)),
              onRun: () => store.dispatch(RunRoutineIntent(id: routine.id)),
              onDelete: () => _confirmDelete(context, store, routine),
            ),
        ];
        return this.scrolls
            ? ListView(
                padding: const EdgeInsets.only(bottom: Space.s600),
                children: children,
              )
            : Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: children,
              );
      },
    );
  }
}

/// The word beside a routine's switch.
String switchLabel(RoutineView routine) => routine.enabled ? "On" : "Off";

/// Whether the page says that approvals stop a routine: they are "Ask me
/// first", and an enabled routine still to run doesn't go ahead without
/// asking. One that ran once says on its own line if its run waits.
bool asksFirst(SettingsView? settings, Iterable<RoutineView> routines) =>
    settings?.mode == ApprovalMode.ask &&
    routines.any(
      (routine) => routine.enabled && !routine.done && !routine.auto,
    );

/// Where a routine posts, for the user, after "in".
String _chatTitle(ClientStore store, RoutineChatView posts) {
  switch (posts) {
    case FreshRoutineChatView():
      return "a new chat each time";
    case OwnRoutineChatView(:final name):
      const own = "a new chat just for this routine";
      return name == null ? own : '$own, "$name"';
    case ChatRoutineChatView(:final id):
      final chats = store.chats.value.where((c) => c.id == id);
      return chats.firstOrNull?.title ?? "a chat still loading";
  }
}

/// A home's `chats` as a routine's form offers them, each labelled by its
/// title. Where a title repeats, the label adds the day of the chat's last
/// activity, as "Notes · Nov 14", and where that repeats too, its day and
/// time, as "Notes · Dec 3, 9:14 AM".
List<({String id, String label})> chatChoices(
  List<ChatSummary> chats, {
  DateTime? now,
  String? locale,
}) {
  String dated(ChatSummary chat) {
    final day = date_format.formatDay(chat.updatedAt, now: now, locale: locale);
    return "${chat.title} · $day";
  }

  final titles = _counts(chats.map((chat) => chat.title));
  final days = _counts(chats.map(dated));
  String label(ChatSummary chat) {
    if (titles[chat.title] == 1) return chat.title;
    final day = dated(chat);
    if (days[day] == 1) return day;
    final at = date_format.formatDayAndTime(
      chat.updatedAt,
      now: now,
      locale: locale,
    );
    return "${chat.title} · $at";
  }

  return [for (final chat in chats) (id: chat.id, label: label(chat))];
}

/// How often each of `labels` occurs.
Map<String, int> _counts(Iterable<String> labels) {
  final counts = <String, int>{};
  for (final label in labels) {
    counts.update(label, (count) => count + 1, ifAbsent: () => 1);
  }
  return counts;
}

/// Approvals are "Ask me first", which stops a routine at its first action
/// unless it goes ahead without asking.
class _AsksFirst extends StatelessWidget {
  const _AsksFirst();

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(
      Space.s400,
      Space.s300,
      Space.s400,
      Space.s100,
    ),
    child: Text(
      "Approvals are on \"Ask me first\", so a routine stops at its first "
      "action and waits for you, unless you let it go ahead without asking.",
      style: context.fonts.fontUI.copyWith(
        color: LxPalette.of(context).fgSecondary,
        fontSize: Fonts.size200,
        height: 1.4,
      ),
    ),
  );
}

class _NoRoutines extends StatelessWidget {
  const _NoRoutines({required this.onNew});

  final VoidCallback onNew;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Padding(
      padding: const EdgeInsets.all(Space.s600),
      child: Column(
        children: [
          Icon(LxIcons.routines, size: 40, color: p.fgTertiary),
          const SizedBox(height: Space.s400),
          Text(
            "No routines yet",
            style: context.fonts.fontUI.copyWith(
              fontSize: Fonts.size400,
              fontVariations: [context.fonts.weightSemiBold],
            ),
          ),
          const SizedBox(height: Space.s200),
          Text(
            "A routine runs a prompt on a schedule while you're away, such "
            "as a morning summary of your notes or a weekly report.",
            textAlign: TextAlign.center,
            style: context.fonts.fontUI.copyWith(
              color: p.fgSecondary,
              height: 1.4,
            ),
          ),
          const SizedBox(height: Space.s500),
          FilledButton.icon(
            onPressed: this.onNew,
            style: FilledButton.styleFrom(minimumSize: const Size(0, 44)),
            icon: const Icon(LxIcons.add, size: 20),
            label: const Text("New routine"),
          ),
        ],
      ),
    );
  }
}

/// A routine: its name and prompt, when it runs, where and in which chat,
/// whether it is on, and its state.
class _RoutineTile extends StatelessWidget {
  const _RoutineTile({
    super.key,
    required this.routine,
    required this.home,
    required this.chatTitle,
    required this.onEdit,
    required this.onChat,
    required this.onEnable,
    required this.onRun,
    required this.onDelete,
  });

  final RoutineView routine;

  /// The home it runs on, if the client knows it.
  final HomeView? home;
  final String chatTitle;
  final VoidCallback onEdit;

  /// Opens the chat its run waits in.
  final ValueChanged<String> onChat;
  final ValueChanged<bool> onEnable;
  final VoidCallback onRun;
  final VoidCallback onDelete;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final routine = this.routine;
    final (:words, :code, :zone) = describeSchedule(routine.schedule);
    final mono = Fonts.fontMono;
    final homeName = this.home?.name ?? "its home";
    final state = RoutineState.of(routine, home: this.home);
    final line = state.line(routine, homeName);
    final name = routine.name ?? "";
    final title = Text(
      name.isEmpty ? routine.prompt : name,
      maxLines: 2,
      overflow: TextOverflow.ellipsis,
    );
    // One that ran once won't run again.
    final toggle = routine.done
        ? null
        : Switch.adaptive(
            value: routine.enabled,
            onChanged: routine.schedule is UnknownScheduleView
                ? null
                : this.onEnable,
          );
    // On a phone the switch and a menu of the rest sit on the title's line,
    // so that the title and the lines under it keep the row's width.
    final narrow = MediaQuery.sizeOf(context).width < LxBreakpoints.wide;
    final icon = switch (state) {
      RoutineState.running || RoutineState.pending => const Spinner(size: 18),
      _ => Icon(LxIcons.routines, color: p.fgSecondary),
    };
    return ListTile(
      onTap: this.onEdit,
      titleAlignment: narrow ? ListTileTitleAlignment.top : null,
      // On a phone the icon's box is as high as [_OnFirstLine]'s and starts
      // at the title's top, so the icon is centred on the title's first line,
      // as the switch and the menu are.
      leading: narrow
          ? SizedBox(
              height: kMinInteractiveDimension,
              child: Center(widthFactor: 1, child: icon),
            )
          : icon,
      title: narrow
          ? Row(
              crossAxisAlignment: CrossAxisAlignment.baseline,
              textBaseline: TextBaseline.alphabetic,
              children: [
                Expanded(child: title),
                _OnFirstLine(
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      ?toggle,
                      MoreMenu(
                        tooltip: "Routine actions",
                        color: p.fgSecondary,
                        items: [
                          // Left out while a run waits, so that a run isn't
                          // asked for twice.
                          if (!routine.running)
                            MoreMenuItem(LxIcons.run, "Run now", this.onRun),
                          MoreMenuItem(
                            LxIcons.delete,
                            "Delete",
                            this.onDelete,
                            destructive: true,
                          ),
                        ],
                      ),
                    ],
                  ),
                ),
              ],
            )
          : title,
      subtitle: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (name.isNotEmpty)
            Text(routine.prompt, maxLines: 2, overflow: TextOverflow.ellipsis),
          Text.rich(
            TextSpan(
              children: [
                TextSpan(text: words),
                if (code != null) ...[
                  const TextSpan(text: " "),
                  TextSpan(
                    text: code,
                    style: TextStyle(
                      fontFamily: mono.fontFamily,
                      fontFamilyFallback: mono.fontFamilyFallback,
                    ),
                  ),
                ],
                TextSpan(text: "$zone · on $homeName, in ${this.chatTitle}"),
              ],
            ),
          ),
          if (routine.auto) const Text("Goes ahead without asking"),
          switch (routine.waiting) {
            final waiting? when state == RoutineState.waiting => InkWell(
              onTap: () => this.onChat(waiting.chat),
              child: Text(
                line,
                style: TextStyle(
                  color: p.link,
                  decoration: TextDecoration.underline,
                  decorationColor: p.link.withValues(alpha: 0.5),
                ),
              ),
            ),
            _ => Text(line),
          },
        ],
      ),
      trailing: narrow
          ? null
          : Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                if (toggle != null) ...[
                  Text(
                    switchLabel(routine),
                    style: context.fonts.fontUI.copyWith(
                      color: p.fgSecondary,
                      fontSize: Fonts.size100,
                    ),
                  ),
                  const SizedBox(width: Space.s200),
                  toggle,
                ],
                // Disabled while a run waits, so it isn't asked for twice.
                IconButton(
                  tooltip: "Run now",
                  onPressed: routine.running ? null : this.onRun,
                  color: p.fgSecondary,
                  icon: const Icon(LxIcons.run, size: 20),
                ),
                IconButton(
                  tooltip: "Delete",
                  onPressed: this.onDelete,
                  icon: Icon(LxIcons.delete, size: 20, color: p.fgSecondary),
                ),
              ],
            ),
    );
  }
}

/// `child`, [kMinInteractiveDimension] high, with the baseline of a hidden
/// line of the ambient text in its middle. So in a row aligned by baseline, a
/// text's first line is centred on `child`.
class _OnFirstLine extends StatelessWidget {
  const _OnFirstLine({required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) => SizedBox(
    height: kMinInteractiveDimension,
    child: Stack(
      alignment: Alignment.center,
      children: [
        const Opacity(opacity: 0, child: Text(" ")),
        IgnoreBaseline(child: this.child),
      ],
    ),
  );
}

/// What a routine's state line says.
enum RoutineState {
  /// It was asked to run now, and its home hasn't run it yet.
  running,

  /// It waits for a device to start the cloud home.
  waits,

  /// It waits for its home's new computer, the one before deleted.
  newComputer,

  /// A change to it hasn't reached its home yet.
  pending,

  /// A change to it waits for its cloud home to wake.
  untilWake,

  /// A change to it waits for its machine home to come online.
  untilOnline,

  /// Its run waits for the user to answer an approval, in the chat that
  /// [RoutineView.waiting] names.
  waiting,

  /// It was to run once, and its time passed without it.
  missed,

  /// It was to run once, and ran.
  done,
  ran,
  never;

  /// `routine`'s state on `home`: a home whose computer was deleted waits
  /// for its new one. A change waits for a stopped home to wake or come
  /// online.
  static RoutineState of(RoutineView routine, {HomeView? home}) {
    if (routine.running) return RoutineState.running;
    if (routine.waitsForDevice) {
      return home?.state is NoComputerHomeState
          ? RoutineState.newComputer
          : RoutineState.waits;
    }
    if (routine.pending) {
      return switch (home) {
        HomeView(
          state: AsleepHomeState() ||
              NoComputerHomeState() ||
              OfflineHomeState() ||
              FailedHomeState(),
          :final kind,
        ) =>
          kind == HomeKind.cloud
              ? RoutineState.untilWake
              : RoutineState.untilOnline,
        _ => RoutineState.pending,
      };
    }
    if (routine.waiting != null) return RoutineState.waiting;
    if (routine.missed != null) return RoutineState.missed;
    if (routine.lastRun != null) {
      return routine.done ? RoutineState.done : RoutineState.ran;
    }
    return RoutineState.never;
  }

  /// The line for `routine` on `home` in this state.
  String line(RoutineView routine, String home, {DateTime? now}) =>
      switch (this) {
        RoutineState.running => "Running…",
        RoutineState.waits =>
          "Cloud can't start on its own yet, so the routine waits for one of "
              "your devices.",
        RoutineState.newComputer => "Waiting for $home's new computer",
        RoutineState.pending => "Waiting for $home",
        RoutineState.untilWake =>
          "Saved. $home picks up the change when it next wakes.",
        RoutineState.untilOnline =>
          "Saved. $home picks up the change when it is next online.",
        RoutineState.waiting =>
          "Waiting for you since "
              "${date_format.formatWhen(routine.waiting!.since, now: now)}",
        RoutineState.missed => switch (routine.missed!) {
          WontRunMissedView(:final at) =>
            "Missed ${date_format.formatWhen(at, now: now)}. The routine won't "
                "run.",
        },
        RoutineState.done =>
          "Ran ${date_format.formatDayAndTime(routine.lastRun!, now: now)}",
        RoutineState.ran =>
          "Last ran ${date_format.formatWhen(routine.lastRun!, now: now)}",
        RoutineState.never => "Hasn't run yet",
      };
}

/// Saves `routine` as it is, but on or off.
Intent _save(RoutineView routine, {required bool enabled}) => SaveRoutineIntent(
  id: routine.id,
  home: routine.home,
  schedule: routine.schedule,
  prompt: routine.prompt,
  name: routine.name,
  enabled: enabled,
  auto: routine.auto,
);

Future<void> _confirmDelete(
  BuildContext context,
  ClientStore store,
  RoutineView routine,
) async {
  final confirmed = await confirmForGood(
    context,
    title: "Delete this routine?",
    body: "The routine stops running, but the chats it posted to stay.",
    action: "Delete",
  );
  if (confirmed) store.dispatch(DeleteRoutineIntent(id: routine.id));
}

/// How a schedule reads: its `words`, then for a cron they don't cover, its
/// expression as `code`, then a `zone` other than the device's, as
/// " (Europe/Berlin)".
typedef ScheduleText = ({String words, String? code, String zone});

/// When a routine runs, for the user, on a device in `localZone`, by default
/// this one's.
ScheduleText describeSchedule(ScheduleView schedule, {String? localZone}) {
  switch (schedule) {
    case AtScheduleView(:final at):
      final when = date_format.formatDayAndTime(at);
      return (words: "Once, $when", code: null, zone: "");
    case CronScheduleView(:final expr, :final tz):
      final local = localZone ?? rs.localTimeZone();
      final zone = tz == local ? "" : " ($tz)";
      return switch (cronWords(expr)) {
        final words? => (words: words, code: null, zone: zone),
        null => (words: "Custom schedule", code: expr, zone: zone),
      };
    case UnknownScheduleView():
      return (words: "On a schedule this app can't show", code: null, zone: "");
  }
}

/// The words for cron expression `expr`, as the home reads it, or null for
/// one they don't cover. Each reads as one of: "Every day at 9:00 AM",
/// "Weekdays at 9:00 AM", "Weekends at 9:00 AM", "Every Monday and Thursday
/// at 9:00 AM", "Monthly on the 1st at 9:00 AM", "Every hour at :15",
/// "Every 2 hours", "Every 15 minutes", with times in `locale`, by default
/// the device's.
String? cronWords(String expr, {String? locale}) {
  final fields = expr.trim().split(RegExp(r"\s+"));
  if (fields.length != 5) return null;
  final values = [
    _cronValues(fields[0], 0, 59),
    _cronValues(fields[1], 0, 23),
    _cronValues(fields[2], 1, 31),
    _cronValues(fields[3], 1, 12),
    _cronValues(fields[4], 0, 7),
  ];
  if (values case [
    final minutes?,
    final hours?,
    final days?,
    final months?,
    final weekdays?,
  ]) {
    // With both day fields restricted, a day that matches either runs, which
    // none of the words say; nor do they name months.
    final bothDays = fields[2] != "*" && fields[4] != "*";
    if (bothDays || months.length < 12) return null;

    // Sunday is 0 and 7.
    final week = {for (final day in weekdays) day % 7};
    final daily = days.length == 31 && week.length == 7;
    String pad(int n) => n.toString().padLeft(2, "0");
    int? one(List<int> values) => values.length == 1 ? values.first : null;

    switch ((one(minutes), one(hours))) {
      case (final minute?, final hour?):
        final time = date_format.formatTimeOfDay(hour, minute, locale: locale);
        final at = "at $time";
        if (daily) return "Every day $at";
        if (week.length < 7) return "${_weekdayWords(week)} $at";
        if (days case [final day]) return "Monthly on the ${_ordinal(day)} $at";
        return null;
      case _ when !daily:
        return null;
      case (final minute?, null):
        final past = minute == 0 ? "" : " at :${pad(minute)}";
        if (hours.length == 24) return "Every hour$past";
        final every = _cycle(hours, 24);
        return every == null ? null : "Every $every hours$past";
      case (null, null) when hours.length == 24:
        final every = _cycle(minutes, 60);
        return every == null ? null : "Every $every minutes";
      case _:
        return null;
    }
  }
  return null;
}

/// The values of cron field `field` from `min` to `max`, in order, as the
/// home reads it: `*`, or a list of values and ranges, each optionally
/// stepped. Null if it doesn't parse.
List<int>? _cronValues(String field, int min, int max) {
  final values = <int>{};
  for (final part in field.split(",")) {
    final parsed = RegExp(
      r"^(?:\*|(\d+)(?:-(\d+))?)(?:/(\d+))?$",
    ).firstMatch(part);
    if (parsed == null) return null;
    final from = parsed[1];
    final start = from == null ? min : int.parse(from);
    final end = from == null ? max : int.parse(parsed[2] ?? from);
    final step = int.parse(parsed[3] ?? "1");
    if (start < min || end > max || start > end || step == 0) return null;
    for (var value = start; value <= end; value += step) {
      values.add(value);
    }
  }
  return values.toList()..sort();
}

/// N, if `values` are every Nth of a cycle of `period` from 0, for N over 1.
int? _cycle(List<int> values, int period) {
  final n = values.length > 1 ? values[1] : 0;
  final even = values.indexed.every((entry) => entry.$2 == entry.$1 * n);
  return n > 1 && even && n * values.length == period ? n : null;
}

/// The days of the week, as cron numbers them, from Sunday.
const _weekdays = [
  "Sunday",
  "Monday",
  "Tuesday",
  "Wednesday",
  "Thursday",
  "Friday",
  "Saturday",
];

/// The days of the week, by cron number, from the first in the device's
/// locale.
List<int> _weekOrder(BuildContext context) {
  final first = MaterialLocalizations.of(context).firstDayOfWeekIndex;
  return [for (var i = 0; i < 7; i++) (first + i) % 7];
}

/// How some days of the week, by cron number, read: Monday first.
String _weekdayWords(Set<int> week) {
  final days = week.toList()..sort((a, b) => (a + 6) % 7 - (b + 6) % 7);
  if (days.join(",") == "1,2,3,4,5") return "Weekdays";
  if (days.join(",") == "6,0") return "Weekends";
  final names = [for (final day in days) _weekdays[day]];
  final last = names.removeLast();
  return "Every ${names.isEmpty ? last : "${names.join(", ")} and $last"}";
}

/// `day` of a month as an ordinal: 1st, 2nd, 3rd, 4th, 11th, 21st.
String _ordinal(int day) {
  final teen = day ~/ 10 == 1;
  final suffix = teen || day % 10 > 3
      ? "th"
      : ["th", "st", "nd", "rd"][day % 10];
  return "$day$suffix";
}

/// The repeats a routine's editor offers, as cron expressions.
enum Repeat {
  daily("Every day"),
  weekdays("Weekdays"),
  weekly("Weekly"),
  hourly("Every hour"),
  custom("Custom");

  const Repeat(this.label);

  final String label;

  /// The cron expression that runs at `time`, on `days` of the week for
  /// weekly, as cron numbers them; empty for weekly with no day.
  String cron(TimeOfDay time, Set<int> days, String custom) {
    final at = "${time.minute} ${time.hour} * *";
    return switch (this) {
      Repeat.daily => "$at *",
      Repeat.weekdays => "$at 1-5",
      Repeat.weekly when days.isEmpty => "",
      Repeat.weekly => "$at ${(days.toList()..sort()).join(",")}",
      Repeat.hourly => "0 * * * *",
      Repeat.custom => custom.trim(),
    };
  }

  /// The repeat that writes `expr`, with its time if it has one, and its
  /// days of the week, from Sunday as 0, if it is weekly.
  static ({Repeat repeat, TimeOfDay? time, List<int> days}) parse(String expr) {
    final fields = expr.trim().split(RegExp(r"\s+"));
    if (fields case [final m, final h, "*", "*", final w]) {
      final values = (
        _cronValues(m, 0, 59),
        _cronValues(h, 0, 23),
        _cronValues(w, 0, 7),
      );
      if (values case ([final minute], [final hour], final weekdays?)) {
        final time = TimeOfDay(hour: hour, minute: minute);
        // Sunday is 0 and 7.
        final days = {for (final day in weekdays) day % 7}.toList()..sort();
        return switch (days.join(",")) {
          "0,1,2,3,4,5,6" => (repeat: Repeat.daily, time: time, days: []),
          "1,2,3,4,5" => (repeat: Repeat.weekdays, time: time, days: []),
          _ => (repeat: Repeat.weekly, time: time, days: days),
        };
      }
    }
    final repeat = expr == "0 * * * *" ? Repeat.hourly : Repeat.custom;
    return (repeat: repeat, time: null, days: []);
  }
}

/// The most characters of a routine's name, or of its own chat's, as the
/// core's `Routine::MAX_NAME_CHARS`.
const _maxName = 60;

/// Creates a routine, or changes `routine`.
Future<void> editRoutine(
  BuildContext context,
  ClientStore store,
  RoutineView? routine,
) => showDialog<void>(
  context: context,
  builder: (_) => _RoutineEditor(store: store, routine: routine),
);

class _RoutineEditor extends StatefulWidget {
  const _RoutineEditor({required this.store, required this.routine});

  final ClientStore store;

  /// None for a new routine.
  final RoutineView? routine;

  @override
  State<_RoutineEditor> createState() => _RoutineEditorState();
}

class _RoutineEditorState extends State<_RoutineEditor> {
  late final TextEditingController prompt = TextEditingController(
    text: this.widget.routine?.prompt ?? "",
  );
  late final TextEditingController name = TextEditingController(
    text: this.widget.routine?.name ?? "",
  );
  late final TextEditingController cron = TextEditingController();
  late final TextEditingController tz = TextEditingController(
    text: rs.localTimeZone() ?? "UTC",
  );
  String? home;

  /// Where the person had the routine post, in this form, a chat to make with
  /// its name as typed; null while that is as the routine has it.
  RoutineChatView? picked;
  late bool auto = this.widget.routine?.auto ?? false;
  bool once = false;
  Repeat repeat = Repeat.daily;
  TimeOfDay time = const TimeOfDay(hour: 9, minute: 0);

  /// The days of the week a weekly routine runs, as cron numbers them.
  Set<int> days = {};
  DateTime day = DateTime.now().add(const Duration(days: 1));

  /// The schedule the form's fields made as the edited routine loaded; null
  /// for a new routine, or one whose schedule the form can't show.
  ScheduleView? loaded;

  /// A save was tried, so the form says what it lacks.
  bool checked = false;

  /// What the form lacks, which scrolls into view as a save finds it.
  final GlobalKey lackingLine = GlobalKey();

  /// The chats and the routines, which say where the routine posts.
  late final Listenable listing = Listenable.merge([
    this.widget.store.chats,
    this.widget.store.routines,
  ]);

  @override
  void initState() {
    super.initState();
    this.listing.addListener(this.redraw);
    final routine = this.widget.routine;
    this.home = routine?.home ?? this.widget.store.selectedHome?.id;
    switch (routine?.schedule) {
      case AtScheduleView(:final at):
        this.once = true;
        final when = DateTime.fromMillisecondsSinceEpoch(at);
        this.day = when;
        this.time = TimeOfDay.fromDateTime(when);
      case CronScheduleView(:final expr, :final tz):
        this.tz.text = tz;
        this.cron.text = expr;
        final (:repeat, :time, :days) = Repeat.parse(expr);
        this.repeat = repeat;
        this.time = time ?? this.time;
        this.days = days.toSet();
      case UnknownScheduleView() || null:
        return;
    }
    this.loaded = this.made;
  }

  @override
  void dispose() {
    this.listing.removeListener(this.redraw);
    this.prompt.dispose();
    this.name.dispose();
    this.cron.dispose();
    this.tz.dispose();
    super.dispose();
  }

  /// The schedule to save. While an edit leaves the form's schedule fields as
  /// they were loaded, it keeps the routine's own schedule, so that a cron
  /// the form would write another way, such as `0 10 * * 4,1`, or a
  /// one-off's exact time, survives.
  ScheduleView? get schedule {
    final made = this.made;
    final untouched = made != null && made == this.loaded;
    return untouched ? this.widget.routine?.schedule : made;
  }

  /// The schedule the form's fields make.
  ScheduleView? get made {
    if (this.once) {
      final at = DateTime(
        this.day.year,
        this.day.month,
        this.day.day,
        this.time.hour,
        this.time.minute,
      );
      return AtScheduleView(at: at.millisecondsSinceEpoch);
    }
    final expr = this.repeat.cron(this.time, this.days, this.cron.text);
    final tz = this.tz.text.trim();
    if (expr.isEmpty || tz.isEmpty) return null;
    return CronScheduleView(expr: expr, tz: tz);
  }

  /// The zone the form's times are in: the device's for once, else the
  /// one typed.
  String get zone => this.once
      ? rs.localTimeZone() ?? "this device's time zone"
      : this.tz.text.trim();

  /// What the form lacks before it can save, in words; null if nothing.
  String? get lacking {
    if (this.prompt.text.trim().isEmpty) return "Say what the agent should do.";
    if (!this.once && this.repeat == Repeat.weekly && this.days.isEmpty) {
      return "Pick at least one day.";
    }
    return this.schedule == null ? "Say when." : null;
  }

  /// Says afresh what the form lacks, and the name its chat gets.
  void edited(String _) => this.redraw();

  void redraw() => this.setState(() {});

  /// The home's chats, as the form offers them.
  List<({String id, String label})> get chats => chatChoices([
    for (final chat in this.widget.store.chats.value)
      if (chat.home == this.home && !chat.incognito) chat,
  ]);

  /// The routine the form edits, as it is now, which a run may change.
  RoutineView? get current {
    final routine = this.widget.routine;
    final routines = this.widget.store.routines.value;
    return routines.where((r) => r.id == routine?.id).firstOrNull ?? routine;
  }

  /// Whether "Posting to" offers chat `id`.
  bool offers(String id) => this.chats.any((choice) => choice.id == id);

  /// What the person picked, unless it is a chat deleted since.
  RoutineChatView? get chosen => switch (this.picked) {
    ChatRoutineChatView(:final id) when !this.offers(id) => null,
    final picked => picked,
  };

  /// Where the form has the routine post.
  RoutineChatView get posts =>
      this.chosen ?? this.current?.posts ?? const FreshRoutineChatView();

  /// The routine's chat, if it isn't offered, as a first sync hasn't listed
  /// it.
  ChatRoutineChatView? get loading => switch (this.current?.posts) {
    final ChatRoutineChatView posts when !this.offers(posts.id) => posts,
    _ => null,
  };

  /// The routine is to have a chat of its own, with no name given, which its
  /// home then titles by the message alone.
  bool get ownUnnamed => this.current?.posts == const OwnRoutineChatView();

  /// The name a chat made for the routine gets if none is typed.
  String get defaultChatName {
    final name = this.name.text.trim();
    if (name.isNotEmpty && !this.ownUnnamed) return name;
    return this.prompt.text.trim().split("\n").first.trim();
  }

  /// Where a save says the routine posts; null if that is as it was.
  RoutineChatView? get changedPosts {
    var posts = this.chosen;
    if (posts case OwnRoutineChatView(:final name)) {
      final typed = name?.trim() ?? "";
      posts = OwnRoutineChatView(
        name: typed.isNotEmpty
            ? typed
            : this.ownUnnamed
            ? null
            : this.defaultChatName,
      );
    }
    return posts == this.current?.posts ? null : posts;
  }

  /// Takes a pick in "Posting to". One back at the routine's own is none.
  void pick(RoutineChatView posts) => this.setState(
    () => this.picked = posts == this.current?.posts ? null : posts,
  );

  void save() {
    final prompt = this.prompt.text.trim();
    final name = this.name.text.trim();
    final home = this.home;
    final schedule = this.schedule;
    if (this.lacking != null || home == null || schedule == null) {
      this.setState(() => this.checked = true);
      WidgetsBinding.instance.addPostFrameCallback((_) {
        final line = this.lackingLine.currentContext;
        if (line != null && line.mounted) {
          unawaited(Scrollable.ensureVisible(line));
        }
      });
      return;
    }
    final routine = this.widget.routine;
    this.widget.store.dispatch(
      SaveRoutineIntent(
        id: routine?.id,
        home: home,
        schedule: schedule,
        prompt: prompt,
        name: name.isEmpty ? null : name,
        posts:
            this.changedPosts ??
            (routine == null ? const FreshRoutineChatView() : null),
        enabled: routine?.enabled ?? true,
        auto: this.auto,
      ),
    );
    Navigator.of(this.context).pop();
  }

  Future<void> pickTime() async {
    final time = await showTimePicker(
      context: this.context,
      initialTime: this.time,
    );
    if (time != null) this.setState(() => this.time = time);
  }

  Future<void> pickDay() async {
    final now = DateTime.now();
    final day = await showDatePicker(
      context: this.context,
      initialDate: this.day,
      firstDate: now,
      lastDate: now.add(const Duration(days: 366)),
    );
    if (day != null) this.setState(() => this.day = day);
  }

  @override
  Widget build(BuildContext context) {
    final store = this.widget.store;
    final editing = this.widget.routine != null;
    final lacking = this.checked ? this.lacking : null;
    final p = LxPalette.of(context);
    final label = context.fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size100,
    );
    final timeButton = OutlinedButton(
      onPressed: () => unawaited(this.pickTime()),
      style: OutlinedButton.styleFrom(minimumSize: const Size(96, 44)),
      child: Text(this.time.format(context)),
    );
    final largeText = AppAlertDialog.usesLargeText(context);
    final compact = AppAlertDialog.shortAboveKeyboard(context);
    final lines = compact ? 1 : 2;
    // A label on its field's outline reaches higher as it grows.
    final overField = SizedBox(
      height: MediaQuery.textScalerOf(context).scale(Space.s300),
    );
    final repeating = [
      DropdownButton<Repeat>(
        value: this.repeat,
        isExpanded: largeText,
        // As tall as its words, and at least a finger's height.
        itemHeight: null,
        onChanged: (repeat) =>
            this.setState(() => this.repeat = repeat ?? this.repeat),
        items: [
          for (final repeat in Repeat.values)
            DropdownMenuItem(value: repeat, child: Text(repeat.label)),
        ],
      ),
      if (this.repeat case Repeat.daily || Repeat.weekdays || Repeat.weekly)
        timeButton,
    ];
    final approvals = Text(
      "A run always starts at its time. With this on, its actions "
      "don't wait for your approval, but payments over your "
      "wallet budget still do.",
      style: TextStyle(color: p.fgSecondary),
    );

    return FieldDialog(
      title: editing ? "Edit routine" : "New routine",
      submitLabel: editing ? "Save" : "Add routine",
      onSubmit: this.save,
      content: SizedBox(
        width: 440,
        // The first field's floating label extends above its border.
        child: Padding(
          padding: EdgeInsets.only(
            top: MediaQuery.textScalerOf(context).scale(Space.s200),
          ),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              WordedField(
                label: "Message to the agent",
                example: "Summarize what changed in my notes",
                exampleLines: lines,
                // Above a keyboard the example leaves its room to the text.
                decoration: InputDecoration(maintainHintSize: !compact),
                field: (decoration) => TextField(
                  controller: this.prompt,
                  autofocus: !editing,
                  onChanged: this.edited,
                  minLines: lines,
                  maxLines: compact ? 2 : 6,
                  decoration: decoration,
                ),
              ),
              overField,
              WordedField(
                label: "Name (optional)",
                example: "Notes summary",
                field: (decoration) => TextField(
                  controller: this.name,
                  onChanged: this.edited,
                  maxLength: _maxName,
                  decoration: decoration,
                ),
              ),
              const SizedBox(height: Space.s400),
              Text("RUNS", style: label),
              const SizedBox(height: Space.s200),
              SegmentedButton<bool>(
                segments: const [
                  ButtonSegment(value: false, label: _SegmentWord(0)),
                  ButtonSegment(value: true, label: _SegmentWord(1)),
                ],
                selected: {this.once},
                showSelectedIcon: false,
                onSelectionChanged: (once) =>
                    this.setState(() => this.once = once.single),
              ),
              const SizedBox(height: Space.s300),
              if (this.once)
                Wrap(
                  crossAxisAlignment: WrapCrossAlignment.center,
                  spacing: Space.s200,
                  runSpacing: Space.s200,
                  children: [
                    OutlinedButton(
                      onPressed: () => unawaited(this.pickDay()),
                      style: OutlinedButton.styleFrom(
                        minimumSize: const Size(96, 44),
                      ),
                      child: Text(
                        MaterialLocalizations.of(
                          context,
                        ).formatMediumDate(this.day),
                      ),
                    ),
                    timeButton,
                  ],
                )
              else ...[
                if (largeText)
                  Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    spacing: Space.s200,
                    children: repeating,
                  )
                else
                  Wrap(
                    crossAxisAlignment: WrapCrossAlignment.center,
                    spacing: Space.s300,
                    runSpacing: Space.s200,
                    children: repeating,
                  ),
                if (this.repeat == Repeat.weekly) ...[
                  const SizedBox(height: Space.s200),
                  Wrap(
                    spacing: Space.s100,
                    runSpacing: Space.s100,
                    children: [
                      for (final day in _weekOrder(context))
                        FilterChip(
                          label: Text(_weekdays[day].substring(0, 3)),
                          tooltip: _weekdays[day],
                          showCheckmark: false,
                          selected: this.days.contains(day),
                          onSelected: (on) => this.setState(
                            () =>
                                on ? this.days.add(day) : this.days.remove(day),
                          ),
                        ),
                    ],
                  ),
                  if (this.days.isEmpty) ...[
                    const SizedBox(height: Space.s200),
                    Text("Pick at least one day.", style: label),
                  ],
                ],
                if (this.repeat == Repeat.custom) ...[
                  overField,
                  WordedField(
                    label: "Cron expression",
                    example: "30 7 * * 1",
                    style: Fonts.fontMono,
                    field: (decoration) => TextField(
                      controller: this.cron,
                      onChanged: this.edited,
                      style: Fonts.fontMono,
                      decoration: decoration,
                    ),
                  ),
                ],
                overField,
                WordedField(
                  label: "Time zone",
                  field: (decoration) => TextField(
                    controller: this.tz,
                    onChanged: (_) => this.setState(() {}),
                    decoration: decoration,
                  ),
                ),
              ],
              const SizedBox(height: Space.s200),
              Text("Times are in ${zoneName(this.zone)}.", style: label),
              const SizedBox(height: Space.s400),
              Text("ON", style: label),
              // A routine stays on its home, and posts only to its chats.
              DropdownButton<String>(
                value: this.home,
                isExpanded: true,
                itemHeight: null,
                onChanged: editing
                    ? null
                    : (home) => this.setState(() {
                        // A chat is its home's alone.
                        if (home != this.home &&
                            this.picked is ChatRoutineChatView) {
                          this.picked = null;
                        }
                        this.home = home;
                      }),
                items: [
                  for (final home in store.homes.value)
                    DropdownMenuItem(value: home.id, child: Text(home.name)),
                ],
              ),
              const SizedBox(height: Space.s300),
              Text("POSTING TO", style: label),
              const SizedBox(height: Space.s200),
              PostingTo(
                chatDeleted: this.current?.chatDeleted ?? false,
                chats: this.chats,
                defaultName: this.defaultChatName,
                loading: this.loading,
                maxName: _maxName,
                onPick: this.pick,
                posts: this.posts,
              ),
              const SizedBox(height: Space.s300),
              _SwitchRow(
                title: "Skip approvals for this routine",
                subtitle: largeText ? null : approvals,
                value: this.auto,
                onChanged: (auto) => this.setState(() => this.auto = auto),
              ),
              if (largeText) approvals,
              if (lacking != null)
                Text(
                  lacking,
                  key: this.lackingLine,
                  style: context.fonts.fontUI.copyWith(color: p.error),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

/// The word of segment `index`, which shrinks to fit the segment. Each is laid
/// out as wide as the longest, so that they all shrink alike.
class _SegmentWord extends StatelessWidget {
  const _SegmentWord(this.index);

  final int index;

  @override
  Widget build(BuildContext context) => FittedBox(
    fit: BoxFit.scaleDown,
    child: IndexedStack(
      index: this.index,
      alignment: Alignment.center,
      children: const [
        Text("Repeatedly", softWrap: false),
        Text("Once", softWrap: false),
      ],
    ),
  );
}

/// A setting's words and its switch, which goes under the title where a column
/// beside it would split one of the title's words.
class _SwitchRow extends StatelessWidget {
  const _SwitchRow({
    required this.onChanged,
    required this.subtitle,
    required this.title,
    required this.value,
  });

  final ValueChanged<bool> onChanged;
  final Widget? subtitle;
  final String title;
  final bool value;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, room) {
      final style =
          ListTileTheme.of(context).titleTextStyle ?? const TextStyle();
      // The wider platform's switch, and a list tile's gap before it.
      const beside = 60 + Space.s400;
      if (fitsWords(context, room.maxWidth - beside, [(this.title, style)])) {
        return SwitchListTile.adaptive(
          contentPadding: EdgeInsets.zero,
          title: Text(this.title),
          subtitle: this.subtitle,
          value: this.value,
          onChanged: this.onChanged,
        );
      }
      return MergeSemantics(
        child: InkWell(
          onTap: () => this.onChanged(!this.value),
          canRequestFocus: false,
          child: Padding(
            padding: const EdgeInsets.symmetric(vertical: Space.s200),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: Space.s200,
              children: [
                WholeWords(this.title, style: style),
                ?this.subtitle,
                Switch.adaptive(
                  padding: EdgeInsets.zero,
                  value: this.value,
                  onChanged: this.onChanged,
                ),
              ],
            ),
          ),
        ),
      );
    },
  );
}
