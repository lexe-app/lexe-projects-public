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
        PrivacyLevelView,
        UnpairedHomeState,
        UnreachableHomeState,
        WakeStep,
        WakingHomeState,
        WorkingDeletionState;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:lexe_bot/connections.dart' show sentence;
import 'package:lexe_bot/credits.dart'
    show Standing, needsPlan, outLabel, standing;
import 'package:lexe_bot/date_format.dart' as date_format;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/components.dart'
    show
        AppAlertDialog,
        ErrorLine,
        InCard,
        Spinner,
        UsageBar,
        WarningCallout,
        WholeWords,
        WordedField,
        cardTitleStyle,
        confirmForGood,
        forGoodFilled,
        hintStyle,
        smallOutlined;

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
    UnpairedHomeState() => "Not paired",
    OnlineHomeState(:final computer) => switch (computer) {
      ComputerView.absent || ComputerView.ready => "Online",
      ComputerView.starting => "Starting",
      ComputerView.failed => "Computer failed",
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
      CreditsView(
        summary: rs.CreditsSummary(standing: rs.OutCreditsStanding()),
      )
          when home.kind == HomeKind.cloud &&
              (home.state is AsleepHomeState || needsPlan(standing(credits))) =>
        outLabel(credits),
      _ => null,
    };

/// A new chat's lead: that what is said and kept is private, unless the
/// home's level says otherwise, or on a home that is the user's own machine,
/// where lexe.bot works.
String newChatLead(HomeView? home) => switch (home) {
  HomeView(kind: HomeKind.machine, :final name) =>
    "lexe.bot works here in the folders that $name shares with it.",
  HomeView(level: final level?) when level != PrivacyLevelView.tee =>
    "Ask about anything.",
  _ => "Ask about anything. Only you can read your chats and files.",
};

/// For a cloud home whose computer was deleted: when, and what comes next,
/// in Settings and in place of the new chat's lead.
String? computerDeleted(HomeView home) {
  if (home.state case NoComputerHomeState(:final deletedAt, :final next)) {
    final on = date_format.formatDay(deletedAt * 1000);
    final comes = switch (next) {
      NextComputer.withPlan => "A new computer comes with the plan.",
      NextComputer.whenUsed =>
        "A new computer starts when you next use ${home.name}.",
    };
    return "${home.name}'s computer was deleted on $on. $comes Your chats "
        "are kept, but the deleted computer's files are not.";
  }
  return null;
}

/// For a home on a new computer: what went with the one before, in Settings.
String? newComputer(HomeView home) {
  final before = home.filesGoneBefore;
  if (before == null) return null;
  final on = date_format.formatDay(before * 1000);
  return "${home.name} has a new computer, so files from before $on are "
      "gone.";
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

/// While `home` wakes: about how long the wake takes, and that lexe.bot must
/// stay open, as this client checks the host and hands the home its key.
String? wakeNote(HomeView home) {
  final name = home.name;
  final stay = "Keep lexe.bot open until $name starts.";
  return switch (home.state) {
    WakingHomeState(step: WakeStep.booting) =>
      "Starting a new server for $name can take about a minute. $stay",
    WakingHomeState() => "Waking $name usually takes under a minute. $stay",
    _ => null,
  };
}

/// Whether `home` is being removed: retiring it, or the server forgets it.
bool removing(HomeView home) => switch (home.deletion?.state) {
  AskedDeletionState() || WorkingDeletionState() => true,
  _ => false,
};

/// The label of the wake `home`'s tile offers, or null if it offers none.
String? offeredWake(HomeView home, CreditsView? credits) {
  // Credit may refuse a wake, so none is offered until it is read, nor
  // while the account is out of it.
  if (removing(home) || standing(credits) != Standing.ready) return null;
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
    home.kind == HomeKind.cloud &&
    credits?.summary?.standing is rs.OutCreditsStanding;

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

/// A home's icon: a cloud for the cloud home, a laptop for a machine home.
IconData homeIcon(HomeView home) =>
    home.kind == HomeKind.cloud ? LxIcons.cloud : LxIcons.laptop;

/// A dot for a home's state, after a gap: red when it, or its computer,
/// failed, or it is unreachable or halted; else grey, as on its way. A home
/// that works, or sleeps until it is used, is the common case, so it has
/// none.
class HomeDot extends StatelessWidget {
  const HomeDot({super.key, required this.state});

  final HomeState state;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final color = switch (this.state) {
      OnlineHomeState(computer: ComputerView.failed) ||
      FailedHomeState() ||
      UnreachableHomeState() ||
      HaltedHomeState() => p.error,
      OnlineHomeState(computer: ComputerView.ready) ||
      AsleepHomeState() => null,
      _ => p.fgSecondary,
    };
    if (color == null) return const SizedBox.shrink();
    return Padding(
      padding: const EdgeInsets.only(left: Space.s200),
      child: Container(
        width: 8,
        height: 8,
        decoration: BoxDecoration(color: color, shape: BoxShape.circle),
      ),
    );
  }
}

/// What `home` asks of the person, in a few words and the color its tile
/// gives them, or null while it asks nothing.
(String, Color)? homeAsks(HomeView home, CreditsView? credits, LxPalette p) {
  if (removing(home)) return null;
  if (outOfCreditLine(home, credits) case final out?) return (out, p.error);
  final status = homeStatus(home, credits);
  final asks = switch (home.state) {
    HaltedHomeState() || FailedHomeState() => (status, p.error),
    OnlineHomeState(computer: ComputerView.failed) => (status, p.error),
    NoComputerHomeState() when wakeRefused(home, credits) => (
      status,
      p.fgSecondary,
    ),
    UnpairedHomeState(pairing: NeedsCodePairingState()) => (
      "Not paired",
      p.fgSecondary,
    ),
    NoComputerHomeState(next: NextComputer.withPlan) => (status, p.fgSecondary),
    _ => null,
  };
  if (asks != null) return asks;
  if (home.disk?.warning case final warning?) return (warning.title, p.warning);
  if (home.update != null) return ("Update ready", p.fgSecondary);
  return null;
}

/// A home in the chats list, on one line: its name, and what it asks of the
/// person while it asks something. A tap opens it in Settings, where the
/// rest of it is.
class HomeLine extends StatelessWidget {
  const HomeLine({
    super.key,
    required this.home,
    required this.credits,
    required this.onTap,
  });

  final HomeView home;

  /// The account's credit, once read.
  final CreditsView? credits;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final asks = homeAsks(this.home, this.credits, p);
    return Material(
      type: MaterialType.transparency,
      child: ListTile(
        dense: true,
        visualDensity: VisualDensity.compact,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(LxRadius.r200),
        ),
        contentPadding: const EdgeInsets.symmetric(horizontal: Space.s300),
        onTap: this.onTap,
        leading: Icon(homeIcon(this.home), size: 20, color: p.fgSecondary),
        title: Row(
          children: [
            Flexible(
              child: Text(this.home.name, overflow: TextOverflow.ellipsis),
            ),
            if (asks case (final words, final color)) ...[
              const SizedBox(width: Space.s300),
              Flexible(
                child: Text(
                  words,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(color: color, fontSize: Fonts.size100),
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }
}

/// A home’s status and primary action in its Settings detail.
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
  });

  final HomeView home;

  /// The account's credit, once read.
  final CreditsView? credits;

  /// A line under its state, such as what its sandbox does.
  final String? note;

  /// Sends the client the wake or restart the tile asks of it.
  final ValueChanged<rs.Intent> dispatch;

  /// Asks for the code of a machine home that isn't paired yet.
  final VoidCallback onPair;

  /// Opens the credit page, for a wake refused for want of credit.
  final VoidCallback onCredits;

  /// Restarts a machine home into its update.
  final VoidCallback onUpdate;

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
      // A wake shows its progress under the home's state instead.
      UnpairedHomeState(pairing: CheckingPairingState()) ||
      ConnectingHomeState() => const Padding(
        padding: EdgeInsets.symmetric(horizontal: Space.s200),
        child: Spinner(),
      ),
      _ => null,
    };

    final inCard = InCard.of(context);
    final titleStyle = cardTitleStyle(context);
    final halt = haltOf(home);
    final status = homeStatus(home, this.credits);
    final statusStyle = (inCard ? hintStyle(context) : const TextStyle())
        .copyWith(
          color: outOfCreditLine(home, this.credits) == null ? null : p.error,
          letterSpacing: inCard ? 0 : null,
        );
    final icon = Icon(homeIcon(home), size: 20, color: p.fgSecondary);
    final dot = HomeDot(state: home.state);
    // What the tile says under the home's name, each with the gap above it.
    final lines = [
      // A halted home's notice stands in place of the rest.
      if (halt != null)
        (0.0, HaltNotice(home: home.id, halt: halt, dispatch: this.dispatch))
      else ...[
        if (!inCard) (0.0, Text(status, style: statusStyle)),
        if (unreachableWords(home) case final words?) (Space.s100, Text(words)),
      ],
      if (this.note case final note?) (Space.s100, Text(note)),
      if (home.update case final update? when !removing(home))
        (Space.s200, UpdateNotice(update: update, onRestart: this.onUpdate)),
      if (wakeStep != null)
        (
          Space.s100,
          switch (_wakeProgress(wakeStep)) {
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
      if (action != null) (Space.s200, action),
    ];

    if (inCard) {
      final lineHeight =
          MediaQuery.textScalerOf(context).scale(titleStyle.fontSize!) *
          titleStyle.height!;
      Widget onFirstLine(Widget child) => SizedBox(
        height: lineHeight,
        child: Center(widthFactor: 1, child: child),
      );

      final name = Row(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Flexible(child: WholeWords(home.name, style: titleStyle)),
          onFirstLine(dot),
        ],
      );
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            spacing: Space.s200,
            children: [
              onFirstLine(icon),
              Expanded(
                child: OverflowBar(
                  alignment: MainAxisAlignment.spaceBetween,
                  spacing: Space.s300,
                  overflowSpacing: Space.s100,
                  children: [
                    name,
                    if (halt == null) WholeWords(status, style: statusStyle),
                  ],
                ),
              ),
            ],
          ),
          DefaultTextStyle.merge(
            style: hintStyle(context),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                for (final (gap, line) in lines)
                  Padding(
                    padding: EdgeInsets.only(top: gap),
                    child: line,
                  ),
              ],
            ),
          ),
        ],
      );
    }

    return Material(
      type: MaterialType.transparency,
      child: ListTile(
        selected: home.selected,
        selectedTileColor: p.foreground.withValues(alpha: 0.05),
        selectedColor: p.foreground,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(LxRadius.r200),
        ),
        contentPadding: const EdgeInsets.symmetric(horizontal: Space.s300),
        leading: icon,
        title: Row(
          children: [
            Flexible(child: Text(home.name, overflow: TextOverflow.ellipsis)),
            dot,
          ],
        ),
        subtitle: lines.isEmpty
            ? null
            : Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  for (final (gap, line) in lines)
                    Padding(
                      padding: EdgeInsets.only(top: gap),
                      child: line,
                    ),
                ],
              ),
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
    final text = context.fonts.fontUI.copyWith(
      fontSize: Fonts.size200,
      height: 1.4,
    );
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          this.halt.title,
          style: text.copyWith(
            color: p.foreground,
            fontVariations: [InCard.labelWeight(context)],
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
  Widget build(BuildContext context) =>
      _WaitNotice(title: "Can't reach ${this.name}", body: this.words);
}

/// For a chat that waits on its cloud home: that the home couldn't wake, why
/// in the core's words, and the wake again.
class FailedWakeNotice extends StatelessWidget {
  const FailedWakeNotice({
    super.key,
    required this.name,
    required this.why,
    required this.onWake,
  });

  /// The home's name.
  final String name;
  final String why;

  /// Wakes the home again, or null while credit would refuse the wake.
  final VoidCallback? onWake;

  @override
  Widget build(BuildContext context) {
    final onWake = this.onWake;
    return _WaitNotice(
      title: "Couldn't wake ${this.name}",
      body: this.why,
      action: onWake == null
          ? null
          : _TileButton(label: "Try again", onPressed: onWake),
    );
  }
}

/// Why a chat's request waits on its home: a title, the reason under it,
/// and what the person can do, if anything.
class _WaitNotice extends StatelessWidget {
  const _WaitNotice({required this.title, required this.body, this.action});

  final String title;
  final String body;
  final Widget? action;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final text = context.fonts.fontUI.copyWith(
      fontSize: Fonts.size200,
      height: 1.4,
    );
    final action = this.action;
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
                this.title,
                style: text.copyWith(
                  color: p.foreground,
                  fontVariations: [context.fonts.weightSemiBold],
                ),
              ),
              const SizedBox(height: Space.s100),
              Text(this.body, style: text.copyWith(color: p.fgSecondary)),
              if (action != null) ...[
                const SizedBox(height: Space.s200),
                action,
              ],
            ],
          ),
        ),
      ],
    );
  }
}

/// A machine home's update, ready to restart into: that it is ready, what it
/// is and what restarting does, and the button that restarts it, which gives way to "Restarting" once pressed.
class UpdateNotice extends StatelessWidget {
  const UpdateNotice({
    super.key,
    required this.update,
    required this.onRestart,
  });

  final HomeUpdate update;
  final VoidCallback onRestart;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final text = context.fonts.fontUI.copyWith(
      fontSize: Fonts.size200,
      height: 1.4,
    );
    final restarting = this.update.restarting;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          "Update ready",
          style: text.copyWith(
            color: p.foreground,
            fontVariations: [InCard.labelWeight(context)],
          ),
        ),
        const SizedBox(height: Space.s100),
        Text(
          "lexebot ${this.update.release} is downloaded. Restarting takes a "
          "few seconds.",
          style: text.copyWith(color: p.fgSecondary),
        ),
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
      body: "A chat is running on this computer. Restarting stops the chat.",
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
class DiskRow extends StatelessWidget {
  const DiskRow({super.key, required this.disk});

  final DiskView disk;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final disk = this.disk;
    final warning = disk.warning;
    final small = context.fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size100,
    );
    final text = context.fonts.fontUI.copyWith(
      fontSize: Fonts.size200,
      height: 1.4,
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Text(
              disk.label,
              style: text.copyWith(
                color: p.foreground,
                fontVariations: [context.fonts.weightMedium],
              ),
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
                    fontVariations: [InCard.labelWeight(context)],
                  ),
                ),
                const SizedBox(height: Space.s100),
                Text(warning.body, style: text.copyWith(color: p.fgSecondary)),
              ],
            ),
          ),
        ],
      ],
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
    style: smallOutlined(context, touchTarget: InCard.of(context)),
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
        final digits = context.fonts.fontUI.copyWith(
          fontSize: Fonts.size600,
          letterSpacing: 2,
          fontFeatures: [Fonts.featTabularNumbers],
        );
        return AppAlertDialog(
          title: Text("Pair with ${home?.name ?? "this computer"}"),
          content: SizedBox(
            width: 380,
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Text(
                  "On the computer, run lexebot pair and enter the 8-digit "
                  "code it shows. The code works for 5 minutes.",
                  style: context.fonts.fontUI.copyWith(
                    color: p.fgSecondary,
                    fontSize: Fonts.size200,
                    height: 1.4,
                  ),
                ),
                const SizedBox(height: Space.s400),
                WordedField(
                  example: "0000 0000",
                  style: digits,
                  textAlign: TextAlign.center,
                  decoration: InputDecoration(errorText: error),
                  field: (decoration) => TextField(
                    controller: this.code,
                    autofocus: true,
                    enabled: !checking,
                    keyboardType: TextInputType.number,
                    inputFormatters: [_PairingCodeFormatter()],
                    textAlign: TextAlign.center,
                    style: digits,
                    decoration: decoration,
                    onSubmitted: (_) => this.pair(store),
                  ),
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

/// Confirms removal by name and returns the name once that removal finishes.
Future<String?> showRemoveHomeDialog(
  BuildContext context,
  ClientStore store,
  String home,
) => showDialog<String>(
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

  /// The name and last deletion state of a removal confirmed here.
  ({String name, rs.DeletionState? state})? submitted;

  @override
  void initState() {
    super.initState();
    this.widget.store.homes.addListener(this.followRemoval);
  }

  @override
  void dispose() {
    this.widget.store.homes.removeListener(this.followRemoval);
    this.typed.dispose();
    super.dispose();
  }

  /// Clears the submitted removal when the client reports a new failure.
  void followRemoval() {
    final submitted = this.submitted;
    final deletion = this.widget.store.home(this.widget.home)?.deletion;
    if (submitted == null || deletion == null) return;
    // On retry the old failure can still be in the view before work starts.
    if (deletion.state == submitted.state) return;
    this.submitted = deletion.state is FailedDeletionState
        ? null
        : (name: submitted.name, state: deletion.state);
  }

  void remove(HomeView home) {
    if (removing(home) || !confirmsName(this.typed.text, home)) return;
    this.submitted = (name: home.name, state: home.deletion?.state);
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
              if (context.mounted && ModalRoute.isCurrentOf(context) == true) {
                final removed = home == null ? this.submitted?.name : null;
                Navigator.of(context).pop(removed);
              }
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
          child: AppAlertDialog(
            title: Text("Remove ${home.name}?"),
            content: SizedBox(
              width: 380,
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Text(
                    deletion.warning,
                    style: context.fonts.fontUI.copyWith(
                      color: p.fgSecondary,
                      height: 1.4,
                    ),
                  ),
                  const SizedBox(height: Space.s400),
                  WordedField(
                    label: "Type the home's name to confirm",
                    field: (decoration) => TextField(
                      controller: this.typed,
                      autofocus: true,
                      enabled: !working,
                      autocorrect: false,
                      enableSuggestions: false,
                      decoration: decoration,
                      onSubmitted: (_) => this.remove(home),
                    ),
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
                style: forGoodFilled(p),
                child: working
                    ? const Row(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          Spinner(size: 16),
                          SizedBox(width: Space.s200),
                          Flexible(child: WholeWords("Removing…")),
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
