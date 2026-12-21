import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AsleepHomeState,
        ChatSummary,
        ChatView,
        ComputerView,
        ConnectingHomeState,
        ErrorKind,
        ErrorView,
        FailedHomeState,
        HomeState,
        OfflineHomeState,
        OnlineHomeState,
        OpenChatIntent,
        RefusedSyncState,
        RunView,
        UnreachableHomeState,
        WakeIntent,
        WakeStep,
        WakingHomeState;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/route/chat.dart'
    show
        canStop,
        creditWait,
        runStatus,
        sendWait,
        unreachableWait,
        waitSince,
        wakeFailure;
import 'package:lexe_bot/widget/chats.dart' show ChatMarker;

import 'fake.dart';
import 'fixtures.dart' show cloudIn;

void main() {
  test("a routine's run waiting for you marks its chat and its header, with "
      "no Stop while its home sleeps, on the fake", () async {
    final store = startFake("routine_waits");
    ChatSummary? waiting() => store.chats.value
        .where((chat) => chat.run == RunView.waitingApproval)
        .firstOrNull;
    await until(() => waiting() != null);
    final chat = waiting()!;
    expect(ChatMarker.of(chat), ChatMarker.you);
    expect(ChatMarker.you.status, "Waiting for you");

    // The others don't wait.
    final others = store.chats.value.where((c) => c.id != chat.id);
    expect(others.map(ChatMarker.of), everyElement(isNull));

    // Open, its header leaves the asking to the approval's card. Its home
    // sleeps, so a stop would reach no home: Deny ends the call.
    store.dispatch(OpenChatIntent(chat: chat.id));
    await until(() => store.chat.value?.id == chat.id);
    expect(runStatus(store.chat.value!, store.home(chat.home)), isNull);
    expect(store.home(chat.home)?.state, isA<AsleepHomeState>());
    expect(canStop(store.chat.value!, store.home(chat.home)), isFalse);

    // Awake, it can.
    store.dispatch(WakeIntent(home: chat.home));
    await until(() => store.home(chat.home)?.state is OnlineHomeState);
    expect(store.chat.value!.run, RunView.waitingApproval);
    expect(canStop(store.chat.value!, store.home(chat.home)), isTrue);
  });

  test("a new chat its home took while its computer starts is working, and "
      "its header says Thinking", () {
    // The log doesn't have the chat yet, and its home reports the run.
    const starting = OnlineHomeState(computer: ComputerView.starting);
    final home = cloudIn(starting).first;
    const summary = ChatSummary(
      id: "a",
      home: "cloud",
      title: "Plan a trip",
      updatedAt: 0,
      run: RunView.thinking,
      pending: false,
      held: true,
      unread: false,
    );
    expect(ChatMarker.of(summary), ChatMarker.working);

    const chat = ChatView(
      id: "a",
      home: "cloud",
      title: "Plan a trip",
      run: RunView.thinking,
      modelQuiet: false,
      pending: false,
      held: true,
      browser: false,
    );
    expect(creditWait(chat, home, null), isNull);
    expect(unreachableWait(chat, home), isNull);
    expect(runStatus(chat, home), "Thinking");
  });

  test("a message sent to a home heard from, before the home took it, is "
      "working and says Thinking, and waits once the session ends", () {
    const ready = OnlineHomeState(computer: ComputerView.ready);
    const summary = ChatSummary(
      id: "a",
      home: "cloud",
      title: "Notes",
      updatedAt: 0,
      run: RunView.thinking,
      pending: false,
      held: true,
      unread: false,
    );
    expect(ChatMarker.of(summary), ChatMarker.working);
    const chat = ChatView(
      id: "a",
      home: "cloud",
      title: "Notes",
      run: RunView.thinking,
      modelQuiet: false,
      pending: false,
      held: true,
      browser: false,
    );
    expect(runStatus(chat, cloudIn(ready).first), "Thinking");

    const waits = ChatSummary(
      id: "a",
      home: "cloud",
      title: "Notes",
      updatedAt: 0,
      run: RunView.queued,
      pending: false,
      held: true,
      unread: false,
    );
    expect(ChatMarker.of(waits), ChatMarker.pending);
    const queued = ChatView(
      id: "a",
      home: "cloud",
      title: "Notes",
      run: RunView.queued,
      modelQuiet: false,
      pending: false,
      held: true,
      browser: false,
    );
    final connecting = cloudIn(const ConnectingHomeState()).first;
    expect(runStatus(queued, connecting), "Waiting for Cloud");
  });

  test("a message waiting to be sent says what it waits for, with a "
      "spinner only while something runs, in the web's words", () {
    const chat = ChatView(
      id: "a",
      home: "cloud",
      title: "Notes",
      run: RunView.idle,
      modelQuiet: false,
      pending: true,
      held: false,
      browser: false,
    );
    const error = ErrorView(kind: ErrorKind.other, message: "No");
    (String, bool)? said(HomeState state, {bool refused = false}) {
      final wait = sendWait(
        chat,
        cloudIn(state).first,
        null,
        refused ? const RefusedSyncState(error: error) : null,
      );
      return wait == null ? null : (wait.label, wait.busy);
    }

    const ready = OnlineHomeState(computer: ComputerView.ready);
    expect(said(ready), ("Sending", true));
    expect(said(const ConnectingHomeState()), ("Sending", true));
    expect(said(const WakingHomeState(step: WakeStep.placing)), (
      "Waiting for Cloud to wake",
      true,
    ));
    expect(said(const FailedHomeState(error: error)), (
      "Waiting for Cloud",
      false,
    ));
    expect(said(const UnreachableHomeState(error: error)), (
      "Waiting for Cloud",
      false,
    ));
    expect(said(const OfflineHomeState()), ("Waiting for Cloud", false));
    expect(said(ready, refused: true), ("Not sent", false));
  });

  test("the header says what the web's status says, in its words", () {
    const ready = OnlineHomeState(computer: ComputerView.ready);
    const booting = WakingHomeState(step: WakeStep.booting);
    const error = ErrorView(kind: ErrorKind.other, message: "No");
    const unreachable = UnreachableHomeState(error: error);
    String? said(RunView run, HomeState state) => runStatus(
      ChatView(
        id: "a",
        home: "cloud",
        title: "Notes",
        run: run,
        modelQuiet: false,
        pending: false,
        held: true,
        browser: false,
      ),
      cloudIn(state).first,
    );
    expect(said(RunView.tool, ready), "Working");
    expect(said(RunView.waking, const AsleepHomeState()), "Waking Cloud");
    expect(said(RunView.queued, booting), "Waking Cloud");
    expect(said(RunView.queued, const AsleepHomeState()), "Waiting for Cloud");
    expect(said(RunView.queued, const OfflineHomeState()), "Waiting for Cloud");
    expect(said(RunView.thinking, unreachable), "Can't reach Cloud");
    const stopping = "Stopping when Cloud wakes";
    expect(said(RunView.stopping, const AsleepHomeState()), stopping);
    expect(said(RunView.stopping, booting), stopping);
    expect(said(RunView.stopping, unreachable), "Can't reach Cloud");
  });

  test("a turn stopping while its home is out of reach has no Stop, and "
      "marks its chat as working", () {
    final asleep = cloudIn(const AsleepHomeState()).first;
    ChatView chat(RunView run) => ChatView(
      id: "a",
      home: "cloud",
      title: "Notes",
      run: run,
      modelQuiet: false,
      pending: false,
      held: true,
      browser: false,
    );
    expect(canStop(chat(RunView.queued), asleep), isTrue);
    expect(canStop(chat(RunView.stopping), asleep), isFalse);
    for (final pending in [false, true]) {
      final summary = ChatSummary(
        id: "a",
        home: "cloud",
        title: "Notes",
        updatedAt: 0,
        run: RunView.stopping,
        pending: pending,
        held: !pending,
        unread: false,
      );
      expect(ChatMarker.of(summary), ChatMarker.working, reason: "$pending");
    }
  });

  test("a turn queued on a cloud home whose wake failed says so, as the "
      "web does", () {
    const error = ErrorView(kind: ErrorKind.other, message: "No");
    final failed = cloudIn(const FailedHomeState(error: error)).first;
    const chat = ChatView(
      id: "a",
      home: "cloud",
      title: "Notes",
      run: RunView.queued,
      modelQuiet: false,
      pending: false,
      held: true,
      browser: false,
    );
    expect(runStatus(chat, failed), "Couldn't wake Cloud");
  });

  test("a chat waiting on a cloud home whose wake failed for a reason other "
      "than credit has the failure, which the header leaves out", () {
    const chat = ChatView(
      id: "a",
      home: "cloud",
      title: "Notes",
      run: RunView.queued,
      modelQuiet: false,
      pending: false,
      held: true,
      browser: false,
    );
    const error = ErrorView(kind: ErrorKind.other, message: "No host");
    const credit = ErrorView(kind: ErrorKind.noCredit, message: "Out");
    final cloud = cloudIn(const FailedHomeState(error: error)).first;
    expect(wakeFailure(chat, cloud, null), error);
    expect(
      wakeFailure(
        chat,
        cloudIn(const FailedHomeState(error: credit)).first,
        null,
      ),
      isNull,
    );
    const idle = ChatView(
      id: "a",
      home: "cloud",
      title: "Notes",
      run: RunView.idle,
      modelQuiet: false,
      pending: false,
      held: true,
      browser: false,
    );
    expect(wakeFailure(idle, cloud, null), isNull);
    // While this device can't sync, the header says so instead.
    const refused = RefusedSyncState(error: error);
    expect(wakeFailure(chat, cloud, refused), isNull);
  });

  test("the header counts how long a turn has waited, but not while it waits "
      "for the user, or for a home that can't take it", () {
    ChatView chat(RunView run) => ChatView(
      id: "a",
      home: "cloud",
      title: "Notes",
      run: run,
      waitingSince: 1000,
      modelQuiet: false,
      pending: false,
      held: true,
      browser: false,
    );
    const ready = OnlineHomeState(computer: ComputerView.ready);
    final online = cloudIn(ready).first;
    for (final run in [RunView.queued, RunView.thinking, RunView.tool]) {
      expect(waitSince(chat(run), online), 1000, reason: "$run");
    }
    expect(waitSince(chat(RunView.waitingApproval), online), isNull);

    const error = ErrorView(kind: ErrorKind.other, message: "No");
    final failed = cloudIn(const FailedHomeState(error: error)).first;
    expect(waitSince(chat(RunView.queued), failed), isNull);
  });
}
