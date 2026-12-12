// The account's homes: where each is, pairing with a machine, restarting
// one into its update, and removing one.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AskedDeletionState,
        AsleepHomeState,
        CheckingPairingState,
        ComputerView,
        ConnectingHomeState,
        CreditsView,
        DiskView,
        ErrorKind,
        ErrorView,
        FailedDeletionState,
        FailedHomeState,
        HaltView,
        HaltedHomeState,
        HomeKind,
        HomeState,
        HomeUpdate,
        HomeView,
        NeedsCodePairingState,
        NextComputer,
        NoComputerHomeState,
        OfflineHomeState,
        OnlineHomeState,
        UnpairedHomeState,
        UnreachableHomeState,
        WakeStep,
        WakingHomeState,
        WorkingDeletionState;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:lexe_bot/connections.dart' show sentence;
import 'package:lexe_bot/credits.dart' show planWanted, whyOutWords;
import 'package:lexe_bot/date_format.dart' as date_format;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart'
    show Fonts, LxColors, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/components.dart'
    show
        ErrorLine,
        Spinner,
        UsageBar,
        WarningCallout,
        confirmForGood,
        smallOutlined;
import 'package:lexe_bot/widget/verified.dart' show VerifiedLine;

/// What a home is doing, for the user, by the account's `credits` once
/// read.
String homeStatus(HomeView home, CreditsView? credits) {
  final out = outOfCreditLine(home, credits);
  return switch (home.state) {
    _ when removing(home) => "Removing",
    AsleepHomeState() || FailedHomeState() when out != null => out,
    AsleepHomeState() => "Asleep",
    NoComputerHomeState() => "No computer",
    WakingHomeState(:final step) => switch (step) {
      WakeStep.placing => "Waking: finding a host",
      WakeStep.booting =>
        "Waking: starting a new host. This can take about a minute.",
      WakeStep.verifying => "Waking: verifying the host",
      WakeStep.provisioning => "Waking: handing over its keys",
      WakeStep.starting => "Waking: starting the agent",
    },
    OfflineHomeState() => "Offline",
    ConnectingHomeState() => "Connecting",
    UnreachableHomeState() => "Can't reach",
    UnpairedHomeState(pairing: CheckingPairingState()) => "Pairing",
    UnpairedHomeState() => "Not paired with this device",
    OnlineHomeState(:final computer) => switch (computer) {
      ComputerView.absent || ComputerView.ready => "Online",
      ComputerView.starting => "Online, computer starting",
      ComputerView.failed => "Online, computer failed",
    },
    HaltedHomeState(:final halt) => halt.title,
    FailedHomeState(:final error) => error.message,
  };
}

/// For the cloud home of an account out of credit, which no wake mends:
/// why, in the credit line's words, or `Out of credit` for a reason this
/// version doesn't know. For want of a plan it says so in any state;
/// otherwise only while asleep.
String? outOfCreditLine(HomeView home, CreditsView? credits) =>
    switch (credits) {
      CreditsView(outOfCredit: true, :final whyOut)
          when home.kind == HomeKind.cloud &&
              (home.state is AsleepHomeState || planWanted(credits) != null) =>
        whyOutWords(whyOut) ?? "Out of credit",
      _ => null,
    };

/// What lexe.bot does on `home`, as a new chat's lead says it: on a cloud
/// home, or with no home, on a computer of its own.
String newChatLead(HomeView? home) => switch (home) {
  HomeView(kind: HomeKind.machine, :final name) =>
    "lexe.bot works on $name here, in the folders that computer shares "
        "with it. It can run programs there, keep files, and work on a "
        "schedule.",
  _ =>
    "lexe.bot has a computer of its own, and only you can see what's on "
        "it. It can search the web, keep files, and work on a schedule.",
};

/// For a cloud home whose computer was deleted: when, and what comes next,
/// in Settings and in place of the new chat's lead.
String? computerDeleted(HomeView home) {
  if (home.state case NoComputerHomeState(:final deletedAt, :final next)) {
    final on = date_format.formatDay(deletedAt * 1000);
    final comes = switch (next) {
      NextComputer.withPlan => "A new one comes with the plan.",
      NextComputer.whenUsed => "A new one starts when you next use it.",
    };
    return "This home's computer was deleted on $on. $comes Your chats are "
        "kept; its files are not.";
  }
  return null;
}

/// For a home on a new computer: what went with the one before, in Settings.
String? newComputer(HomeView home) {
  final before = home.filesGoneBefore;
  if (before == null) return null;
  final on = date_format.formatDay(before * 1000);
  return "This is a new computer. Files from before $on are gone.";
}

/// While the client can't reach `home`: why, in the core's words, and that
/// it tries again.
String? unreachableWords(HomeView? home) => switch (home?.state) {
  UnreachableHomeState(:final error) =>
    "${sentence(error.message)} Trying again.",
  _ => null,
};

/// Who a chat waits for, while its home doesn't take it yet.
String waitedFor(HomeView home) => home.state is NoComputerHomeState
    ? "${home.name}'s new computer"
    : home.name;

/// Whether `home` is being removed: retiring it, or the server forgets it.
bool removing(HomeView home) => switch (home.deletion?.state) {
  AskedDeletionState() || WorkingDeletionState() => true,
  _ => false,
};

/// The label of the wake `home`'s tile offers, or null if it offers none.
String? offeredWake(HomeView home, CreditsView? credits) {
  // Credit may refuse a wake, so none is offered until it is read, nor
  // while the account is out of it.
  if (removing(home) || credits == null || credits.outOfCredit) return null;
  return switch (home.state) {
    AsleepHomeState() => "Wake now",
    // Its computer was deleted, and a new one starts when it is next used.
    NoComputerHomeState(next: NextComputer.whenUsed) => "Start now",
    // Only the cloud home wakes: a machine home's failure is its own.
    FailedHomeState(:final error)
        when error.kind != ErrorKind.noCredit && home.kind == HomeKind.cloud =>
      "Try again",
    _ => null,
  };
}

/// Whether a wake of `home` would be refused for want of credit.
bool wakeRefused(HomeView home, CreditsView? credits) =>
    home.kind == HomeKind.cloud && (credits?.outOfCredit ?? false);

/// Why `home` halted, while it is halted.
HaltView? haltOf(HomeView? home) => switch (home?.state) {
  HaltedHomeState(:final halt) => halt,
  _ => null,
};

/// Whether `typed` confirms removing `home`: its name, as the core checks.
bool confirmsName(String typed, HomeView home) => typed.trim() == home.name;

/// How far a cloud home's wake at `step` is, from 0 to 1, by the four steps
/// a person counts, or null while it waits for a new host, whose boot time
/// isn't known.
double? _wakeProgress(WakeStep step) => switch (step) {
  WakeStep.placing => 1 / 5,
  WakeStep.booting => null,
  WakeStep.verifying => 2 / 5,
  WakeStep.provisioning => 3 / 5,
  WakeStep.starting => 4 / 5,
};

/// A dot for a home's state: green when online, red when failed, unreachable
/// or halted.
class HomeDot extends StatelessWidget {
  const HomeDot({super.key, required this.state});

  final HomeState state;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final color = switch (this.state) {
      OnlineHomeState(computer: ComputerView.failed) => p.warning,
      OnlineHomeState() => p.success,
      WakingHomeState() || ConnectingHomeState() => p.warning,
      FailedHomeState() ||
      UnreachableHomeState() ||
      HaltedHomeState() => p.error,
      UnpairedHomeState(pairing: CheckingPairingState()) => p.warning,
      _ => p.fgTertiary,
    };
    return Container(
      width: 8,
      height: 8,
      decoration: BoxDecoration(color: color, shape: BoxShape.circle),
    );
  }
}

/// A home in a list: its name and state, the cloud home's verified line, a
/// disk almost full, the action it needs (wake, pair, credit, or a halted
/// home's start over), an update ready to restart into, and whether new chats
/// go to it. Tapping it selects it.
class HomeTile extends StatelessWidget {
  const HomeTile({
    super.key,
    required this.home,
    required this.credits,
    this.note,
    required this.dispatch,
    required this.onPair,
    required this.onCredits,
    required this.onUpdate,
    this.onDisk,
    this.verified,
    this.dense = false,
  });

  final HomeView home;

  /// The account's credit, once read.
  final CreditsView? credits;

  /// A line under its state, such as what its sandbox does.
  final String? note;

  /// Sends the client what the tile asks of it: a wake, or a selection.
  final ValueChanged<rs.Intent> dispatch;

  /// Asks for the code of a machine home that isn't paired yet.
  final VoidCallback onPair;

  /// Opens the credit page, for a wake refused for want of credit.
  final VoidCallback onCredits;

  /// Restarts a machine home into its update.
  final VoidCallback onUpdate;

  /// Opens the disk's row in Settings, from the warning of a disk almost
  /// full. Without it, as beside the row itself, the tile has no warning.
  final VoidCallback? onDisk;

  /// The cloud home's verified line, under its state while it isn't waking,
  /// when the state says the wake's step instead.
  final VerifiedLine? verified;

  /// Compact, as in the home list, where an update's notice says only that
  /// it is ready.
  final bool dense;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final home = this.home;
    final wakeStep = switch (home.state) {
      WakingHomeState(:final step) => step,
      _ => null,
    };

    final wake = offeredWake(home, this.credits);
    final seeCredit = _TileButton(
      label: "See your credit",
      onPressed: this.onCredits,
    );
    final action = switch (home.state) {
      // A home being removed has nothing to do but wait.
      _ when removing(home) => null,
      _ when wake != null => _TileButton(
        label: wake,
        onPressed: () => this.dispatch(rs.WakeIntent(home: home.id)),
      ),
      // Out of credit for any reason.
      AsleepHomeState() ||
      NoComputerHomeState() ||
      FailedHomeState() when wakeRefused(home, this.credits) => seeCredit,
      // Its computer was deleted, and a new one comes with the plan.
      NoComputerHomeState(next: NextComputer.withPlan) => seeCredit,
      // Only adding credit mends a wake refused for want of it.
      FailedHomeState(error: ErrorView(kind: ErrorKind.noCredit)) => seeCredit,
      UnpairedHomeState(pairing: NeedsCodePairingState()) => _TileButton(
        label: "Pair",
        onPressed: this.onPair,
      ),
      UnpairedHomeState(pairing: CheckingPairingState()) ||
      WakingHomeState() ||
      ConnectingHomeState() => const Padding(
        padding: EdgeInsets.symmetric(horizontal: Space.s200),
        child: Spinner(),
      ),
      _ => null,
    };

    // Its highlight is ink, which the nearest Material paints. The page's
    // doesn't repaint when the tile moves, as when the lines above it
    // change, and the sidebar's color hides it, so the tile has its own.
    return Material(
      type: MaterialType.transparency,
      child: ListTile(
        dense: this.dense,
        selected: home.selected,
        selectedTileColor: p.foreground.withValues(alpha: 0.05),
        selectedColor: p.foreground,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(LxRadius.r200),
        ),
        contentPadding: const EdgeInsets.symmetric(horizontal: Space.s300),
        visualDensity: this.dense ? VisualDensity.compact : null,
        onTap: home.selected
            ? null
            : () => this.dispatch(rs.SelectHomeIntent(home: home.id)),
        leading: Icon(
          home.kind == HomeKind.cloud ? LxIcons.cloud : LxIcons.laptop,
          size: 20,
          color: p.fgSecondary,
        ),
        title: Row(
          children: [
            Flexible(child: Text(home.name, overflow: TextOverflow.ellipsis)),
            const SizedBox(width: Space.s200),
            HomeDot(state: home.state),
          ],
        ),
        subtitle: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            // A halted home's notice stands in place of the rest.
            if (haltOf(home) case final halt?)
              HaltNotice(home: home.id, halt: halt, dispatch: this.dispatch)
            else ...[
              Text(
                homeStatus(home, this.credits),
                // As the credit line says it.
                style: outOfCreditLine(home, this.credits) == null
                    ? null
                    : TextStyle(color: p.error),
              ),
              if (unreachableWords(home) case final words?)
                Padding(
                  padding: const EdgeInsets.only(top: Space.s100),
                  child: Text(words),
                ),
              if ((home.disk?.warning, this.onDisk) case (
                final warning?,
                final onDisk?,
              ))
                _DiskWarning(title: warning.title, onPressed: onDisk),
            ],
            if (this.verified case final verified?
                when home.state is! WakingHomeState)
              Padding(
                padding: const EdgeInsets.only(top: Space.s100),
                child: verified,
              ),
            if (this.note case final note?)
              Padding(
                padding: const EdgeInsets.only(top: Space.s100),
                child: Text(note),
              ),
            if (home.update case final update? when !removing(home))
              Padding(
                padding: const EdgeInsets.only(top: Space.s200),
                child: UpdateNotice(
                  update: update,
                  full: !this.dense,
                  onRestart: this.onUpdate,
                ),
              ),
            if (wakeStep != null)
              Padding(
                padding: const EdgeInsets.only(top: Space.s100),
                child: switch (_wakeProgress(wakeStep)) {
                  final progress? => TweenAnimationBuilder(
                    tween: Tween(end: progress),
                    duration: const Duration(milliseconds: 400),
                    builder: (context, value, _) => LinearProgressIndicator(
                      value: value,
                      minHeight: 3,
                      borderRadius: BorderRadius.circular(2),
                    ),
                  ),
                  null => LinearProgressIndicator(
                    minHeight: 3,
                    borderRadius: BorderRadius.circular(2),
                  ),
                },
              ),
          ],
        ),
        trailing:
            action ??
            (home.selected
                ? Tooltip(
                    message: "New chats go here",
                    child: Icon(LxIcons.approve, size: 18, color: p.foreground),
                  )
                : null),
      ),
    );
  }
}

/// A halted home: why, and what starting over does, in the core's words,
/// and the act that starts it over once confirmed.
class HaltNotice extends StatelessWidget {
  const HaltNotice({
    super.key,
    required this.home,
    required this.halt,
    required this.dispatch,
  });

  /// The halted home's id.
  final String home;
  final HaltView halt;

  /// Sends the client the start over.
  final ValueChanged<rs.Intent> dispatch;

  Future<void> startOver(BuildContext context) async {
    final confirmed = await confirmForGood(
      context,
      body: this.halt.confirm,
      action: this.halt.action,
    );
    if (confirmed) this.dispatch(rs.StartOverIntent(home: this.home));
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final text = Fonts.fontUI.copyWith(fontSize: Fonts.size200, height: 1.4);
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          this.halt.title,
          style: text.copyWith(
            color: p.foreground,
            fontVariations: [Fonts.weightSemiBold],
          ),
        ),
        const SizedBox(height: Space.s100),
        Text(this.halt.body, style: text.copyWith(color: p.fgSecondary)),
        const SizedBox(height: Space.s200),
        _TileButton(
          label: this.halt.action,
          onPressed: () => this.startOver(context),
        ),
      ],
    );
  }
}

/// A home the client can't reach, for a chat that waits on it: that, with
/// why in the core's words, and that the client tries again.
class UnreachableNotice extends StatelessWidget {
  const UnreachableNotice({super.key, required this.name, required this.words});

  /// The home's name.
  final String name;

  /// As [unreachableWords] says them.
  final String words;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final text = Fonts.fontUI.copyWith(fontSize: Fonts.size200, height: 1.4);
    return Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Icon(LxIcons.error, size: 18, color: p.error, fill: 1),
        const SizedBox(width: Space.s200),
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                "Can't reach ${this.name}",
                style: text.copyWith(
                  color: p.foreground,
                  fontVariations: [Fonts.weightSemiBold],
                ),
              ),
              const SizedBox(height: Space.s100),
              Text(this.words, style: text.copyWith(color: p.fgSecondary)),
            ],
          ),
        ),
      ],
    );
  }
}

/// A machine home's update, ready to restart into: that it is ready, and the
/// button that restarts it, which gives way to "Restarting" once pressed.
class UpdateNotice extends StatelessWidget {
  const UpdateNotice({
    super.key,
    required this.update,
    required this.onRestart,
    this.full = false,
  });

  final HomeUpdate update;
  final VoidCallback onRestart;

  /// Also says what the update is and what restarting does, as in Settings.
  final bool full;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final text = Fonts.fontUI.copyWith(fontSize: Fonts.size200, height: 1.4);
    final restarting = this.update.restarting;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          "Update ready",
          style: text.copyWith(
            color: p.foreground,
            fontSize: this.full ? Fonts.size200 : Fonts.size100,
            fontVariations: [Fonts.weightSemiBold],
          ),
        ),
        if (this.full) ...[
          const SizedBox(height: Space.s100),
          Text(
            "lexebot ${this.update.release} is downloaded. Restarting takes a "
            "few seconds.",
            style: text.copyWith(color: p.fgSecondary),
          ),
        ],
        const SizedBox(height: Space.s200),
        _TileButton(
          label: restarting ? "Restarting" : "Restart to update",
          busy: restarting,
          onPressed: this.onRestart,
        ),
      ],
    );
  }
}

/// Restarts machine home `home` into its update. Restarting stops a chat
/// that runs there, so with one running it asks first.
Future<void> restartToUpdate(
  BuildContext context,
  ClientStore store,
  String home,
) async {
  final running = store.chats.value.any(
    (chat) => chat.home == home && _stoppedByRestart.contains(chat.run),
  );
  if (running) {
    final confirmed = await confirmForGood(
      context,
      title: "Restart to update?",
      body: "A chat is running on this computer. Restarting stops it.",
      action: "Restart",
    );
    if (!confirmed) return;
  }
  store.dispatch(rs.UpdateLexebotIntent(home: home));
}

/// The runs that restarting their home stops: a turn under way, and one that
/// waits for an approval.
const Set<rs.RunView> _stoppedByRestart = {
  rs.RunView.thinking,
  rs.RunView.tool,
  rs.RunView.waitingApproval,
};

/// A cloud home's disk, under its tile in Settings: its label and use over a
/// bar filled to the share used, and the core's warning once it is almost
/// full.
class DiskRow extends StatefulWidget {
  const DiskRow({super.key, required this.disk, this.reveal = false});

  final DiskView disk;

  /// Scrolls into view once built, as Settings opened at it.
  final bool reveal;

  @override
  State<DiskRow> createState() => _DiskRowState();
}

class _DiskRowState extends State<DiskRow> {
  @override
  void initState() {
    super.initState();
    if (!this.widget.reveal) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (this.mounted) Scrollable.ensureVisible(this.context, alignment: 0.5);
    });
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final disk = this.widget.disk;
    final warning = disk.warning;
    final small = Fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size100,
    );
    final text = Fonts.fontUI.copyWith(fontSize: Fonts.size200, height: 1.4);
    return Padding(
      padding: const EdgeInsets.fromLTRB(48, 0, Space.s200, Space.s300),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          // Its label in the style of the connections' heading below.
          Row(
            children: [
              Text(
                disk.label,
                style: small.copyWith(fontVariations: [Fonts.weightSemiBold]),
              ),
              const SizedBox(width: Space.s300),
              Expanded(
                child: Text(disk.usage, style: small, textAlign: TextAlign.end),
              ),
            ],
          ),
          const SizedBox(height: Space.s200),
          UsageBar(
            value: disk.fraction,
            label: disk.label,
            warn: warning != null,
          ),
          if (warning != null) ...[
            const SizedBox(height: Space.s300),
            WarningCallout(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    warning.title,
                    style: text.copyWith(
                      color: p.foreground,
                      fontVariations: [Fonts.weightSemiBold],
                    ),
                  ),
                  const SizedBox(height: Space.s100),
                  Text(
                    warning.body,
                    style: text.copyWith(color: p.fgSecondary),
                  ),
                ],
              ),
            ),
          ],
        ],
      ),
    );
  }
}

/// A disk almost full, in a home's tile: the warning's title, in its tone,
/// which opens the disk's row.
class _DiskWarning extends StatelessWidget {
  const _DiskWarning({required this.title, required this.onPressed});

  final String title;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return TextButton(
      onPressed: this.onPressed,
      style: TextButton.styleFrom(
        foregroundColor: p.warning,
        padding: const EdgeInsets.symmetric(vertical: Space.s100),
        minimumSize: const Size(0, 32),
        tapTargetSize: MaterialTapTargetSize.shrinkWrap,
        alignment: Alignment.centerLeft,
        textStyle: Fonts.fontUI.copyWith(fontSize: Fonts.size200, height: 1.4),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          const Padding(
            padding: EdgeInsets.only(top: 2),
            child: Icon(LxIcons.warning, size: 16, fill: 1),
          ),
          const SizedBox(width: Space.s100),
          Flexible(child: Text(this.title)),
        ],
      ),
    );
  }
}

class _TileButton extends StatelessWidget {
  const _TileButton({
    required this.label,
    required this.onPressed,
    this.busy = false,
  });

  final String label;
  final VoidCallback onPressed;

  /// Off, with a spinner by its label, while what it started runs.
  final bool busy;

  @override
  Widget build(BuildContext context) => OutlinedButton(
    onPressed: this.busy ? null : this.onPressed,
    style: smallOutlined(),
    child: this.busy
        ? Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              const Spinner(size: 12),
              const SizedBox(width: Space.s200),
              Text(this.label),
            ],
          )
        : Text(this.label),
  );
}

/// Asks for the code that machine home `home` shows, and pairs with it.
Future<void> showPairDialog(
  BuildContext context,
  ClientStore store,
  String home,
) => showDialog<void>(
  context: context,
  builder: (context) => _PairDialog(store: store, home: home),
);

class _PairDialog extends StatefulWidget {
  const _PairDialog({required this.store, required this.home});

  final ClientStore store;
  final String home;

  @override
  State<_PairDialog> createState() => _PairDialogState();
}

class _PairDialogState extends State<_PairDialog> {
  final TextEditingController code = TextEditingController();

  /// A code was sent, so the home's pairing state decides what shows.
  bool sent = false;

  @override
  void dispose() {
    this.code.dispose();
    super.dispose();
  }

  void pair(ClientStore store) {
    final code = this.code.text.trim();
    if (code.isEmpty) return;
    this.setState(() => this.sent = true);
    store.dispatch(rs.PairIntent(home: this.widget.home, code: code));
  }

  @override
  Widget build(BuildContext context) {
    final store = this.widget.store;
    final p = LxPalette.of(context);
    return ValueListenableBuilder(
      valueListenable: store.homes,
      builder: (context, homes, _) {
        final home = store.home(this.widget.home);
        final state = home?.state;
        // Paired, so the dialog closes.
        if (this.sent && state is! UnpairedHomeState) {
          WidgetsBinding.instance.addPostFrameCallback((_) {
            if (context.mounted) Navigator.of(context).maybePop();
          });
        }
        final checking =
            state is UnpairedHomeState && state.pairing is CheckingPairingState;
        final error = switch (state) {
          UnpairedHomeState(pairing: NeedsCodePairingState(:final error?)) =>
            error.message,
          _ => null,
        };
        return AlertDialog(
          title: Text("Pair with ${home?.name ?? "this machine"}"),
          content: SizedBox(
            width: 380,
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Text(
                  "On the machine, run lexebot pair and enter the 8-digit "
                  "code it shows. The code works for 5 minutes.",
                  style: Fonts.fontUI.copyWith(
                    color: p.fgSecondary,
                    fontSize: Fonts.size200,
                    height: 1.4,
                  ),
                ),
                const SizedBox(height: Space.s400),
                TextField(
                  controller: this.code,
                  autofocus: true,
                  enabled: !checking,
                  keyboardType: TextInputType.number,
                  inputFormatters: [_PairingCodeFormatter()],
                  textAlign: TextAlign.center,
                  style: Fonts.fontUI.copyWith(
                    fontSize: Fonts.size600,
                    letterSpacing: 2,
                    fontFeatures: [Fonts.featTabularNumbers],
                  ),
                  decoration: InputDecoration(
                    hintText: "0000 0000",
                    errorText: error,
                  ),
                  onSubmitted: (_) => this.pair(store),
                ),
              ],
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.of(context).pop(),
              child: const Text("Cancel"),
            ),
            FilledButton(
              onPressed: checking ? null : () => this.pair(store),
              style: FilledButton.styleFrom(minimumSize: const Size(96, 44)),
              child: checking ? const Spinner(size: 16) : const Text("Pair"),
            ),
          ],
        );
      },
    );
  }
}

/// Removes machine home `home` for good, once its name is typed: what that
/// does, in the core's words, and the field. While the core works, it says
/// so and stays; a failure says why and leaves it open to try again. Once
/// the home is gone, it closes.
Future<void> showRemoveHomeDialog(
  BuildContext context,
  ClientStore store,
  String home,
) => showDialog<void>(
  context: context,
  builder: (context) => _RemoveHomeDialog(store: store, home: home),
);

class _RemoveHomeDialog extends StatefulWidget {
  const _RemoveHomeDialog({required this.store, required this.home});

  final ClientStore store;
  final String home;

  @override
  State<_RemoveHomeDialog> createState() => _RemoveHomeDialogState();
}

class _RemoveHomeDialogState extends State<_RemoveHomeDialog> {
  /// The name as typed.
  final TextEditingController typed = TextEditingController();

  /// The home is gone and the dialog is closing, which it does once.
  bool closing = false;

  @override
  void dispose() {
    this.typed.dispose();
    super.dispose();
  }

  void remove(HomeView home) {
    if (removing(home) || !confirmsName(this.typed.text, home)) return;
    this.widget.store.dispatch(
      rs.DeleteHomeIntent(home: home.id, name: this.typed.text),
    );
  }

  @override
  Widget build(BuildContext context) {
    final store = this.widget.store;
    final p = LxPalette.of(context);
    return ListenableBuilder(
      listenable: Listenable.merge([store.homes, this.typed]),
      builder: (context, _) {
        final home = store.home(this.widget.home);
        final deletion = home?.deletion;
        if (home == null || deletion == null) {
          if (!this.closing) {
            this.closing = true;
            WidgetsBinding.instance.addPostFrameCallback((_) {
              if (context.mounted) Navigator.of(context).pop();
            });
          }
          return const SizedBox.shrink();
        }

        final working = removing(home);
        final failed = switch (deletion.state) {
          FailedDeletionState(:final error) when !working => error.message,
          _ => null,
        };
        return PopScope(
          canPop: !working,
          child: AlertDialog(
            title: Text("Remove ${home.name}?"),
            content: SizedBox(
              width: 380,
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Text(
                    deletion.warning,
                    style: Fonts.fontUI.copyWith(
                      color: p.fgSecondary,
                      height: 1.4,
                    ),
                  ),
                  const SizedBox(height: Space.s400),
                  TextField(
                    controller: this.typed,
                    autofocus: true,
                    enabled: !working,
                    autocorrect: false,
                    enableSuggestions: false,
                    decoration: const InputDecoration(
                      labelText: "Type the home's name to confirm",
                    ),
                    onSubmitted: (_) => this.remove(home),
                  ),
                  if (failed != null) ...[
                    const SizedBox(height: Space.s300),
                    ErrorLine(failed),
                  ],
                ],
              ),
            ),
            actions: [
              TextButton(
                onPressed: working ? null : () => Navigator.of(context).pop(),
                child: const Text("Cancel"),
              ),
              FilledButton(
                onPressed: !working && confirmsName(this.typed.text, home)
                    ? () => this.remove(home)
                    : null,
                style: FilledButton.styleFrom(
                  backgroundColor: p.error,
                  foregroundColor: LxColors.grey1000,
                  minimumSize: const Size(96, 44),
                ),
                child: working
                    ? const Row(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          Spinner(size: 16),
                          SizedBox(width: Space.s200),
                          Text("Removing…"),
                        ],
                      )
                    : const Text("Remove"),
              ),
            ],
          ),
        );
      },
    );
  }
}

/// Digits only, as `1234 5678`.
class _PairingCodeFormatter extends TextInputFormatter {
  @override
  TextEditingValue formatEditUpdate(
    TextEditingValue oldValue,
    TextEditingValue newValue,
  ) {
    final digits = newValue.text.replaceAll(RegExp(r"\D"), "");
    final capped = digits.length > 8 ? digits.substring(0, 8) : digits;
    final text = capped.length > 4
        ? "${capped.substring(0, 4)} ${capped.substring(4)}"
        : capped;
    return TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: text.length),
    );
  }
}
