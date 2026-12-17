// The words and decisions of the credit page and the credit line, as the
// web's `credits/` says them. Every amount is the core's words, and every
// date `date_format`'s.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AllowanceDrawnFrom,
        AllowanceView,
        BothDrawnFrom,
        ConnectBy,
        ConnectLexeIntent,
        ConnectNwcIntent,
        CreditEntryView,
        CreditHistoryView,
        CreditKind,
        CreditsDrawnFrom,
        CreditsView,
        DrawnFrom,
        ExpiredWalletStanding,
        Intent,
        LexeConnectBy,
        NwcConnectBy,
        NwcWallet,
        OfferView,
        OpenPortalIntent,
        PaidPaymentState,
        PastedConnectBy,
        PayMethod,
        PaymentPurpose,
        PaymentView,
        PeriodView,
        PlanAction,
        PlanCheckoutIntent,
        PlanRenewal,
        PlanState,
        PlanView,
        ReadOnlyWalletStanding,
        ReadyPaymentState,
        ReadyPortalView,
        ReadyWalletStanding,
        RenewsBy,
        RetryingWalletStanding,
        RevokedWalletStanding,
        SetRenewalIntent,
        StartingPaymentState,
        StartingPortalView,
        UnknownWalletStanding,
        WalletKind,
        WalletView,
        WhyOut,
        dollarWords,
        topUpCreditWords;
import 'package:intl/intl.dart' show NumberFormat;
import 'package:lexe_bot/date_format.dart' as date_format;
import 'package:lexe_bot/widget/components.dart' show takesPayment;
import 'package:lexe_bot/widget/markdown.dart' show pageLink;

// --- Out of credit --- //

/// The credit line always on screen: why while out, else what the account
/// may spend, the week's allowance left and the balance.
String creditLine(CreditsView credits) {
  if (!credits.outOfCredit) return credits.spendable;
  return whyOutWords(credits.whyOut) ?? credits.spendable;
}

/// Why an account is out of credit, in the credit line's words. Null for a
/// reason this version doesn't know.
String? whyOutWords(WhyOut? why) => switch (why) {
  WhyOut.noPlan || WhyOut.broken => "No plan",
  WhyOut.lapsed || WhyOut.ended => "Plan lapsed",
  WhyOut.usedUp => "Allowance used up",
  WhyOut.belowZero => "Credit below zero",
  WhyOut.unknown || null => null,
};

/// What an account that can't run for want of a plan must do: start one,
/// or come back to the one that lapsed. Null for one that has a plan, even
/// with its allowance used up, and while the credit is unread.
PlanAction? planWanted(CreditsView? credits) => switch (credits) {
  CreditsView(outOfCredit: true, whyOut: WhyOut.noPlan || WhyOut.broken) =>
    PlanAction.start,
  CreditsView(outOfCredit: true, whyOut: WhyOut.lapsed || WhyOut.ended) =>
    PlanAction.comeBack,
  _ => null,
};

// --- What may be spent --- //

/// What the credit page says first: why the account can spend nothing,
/// while it can't, or else what it may spend now, and where that comes
/// from.
sealed class Summary {
  const Summary();

  static Summary of(CreditsView credits) {
    if (credits.whyOutMessage case final why?) return SummaryOut(why);
    return SummaryLeft(
      left: "${credits.spendable} left",
      from: credits.spendableFrom,
    );
  }
}

/// The core's sentence on why the account can spend nothing.
final class SummaryOut extends Summary {
  const SummaryOut(this.why);

  final String why;
}

/// What it may spend, `3,515 credits left`, and the core's sentence on
/// where that comes from.
final class SummaryLeft extends Summary {
  const SummaryLeft({required this.left, required this.from});

  final String left;
  final String? from;
}

/// What a credit is worth, as the core counts it, and what spends them.
String creditWorth() =>
    "${topUpCreditWords(cents: 100)} are worth ${dollarWords(cents: 100)}. "
    "Your agent's models and web searches use them, as do its cloud "
    "computer's time awake and the data it sends.";

// --- The plan --- //

/// A button of the plan block: its label, what it sends, and a note under
/// it on what it does, or what happens without it.
typedef PlanButton = ({String label, Intent intent, String? note});

/// The plan on offer to an account that starts it: what is paid now,
/// `$25`, what that covers, `a month` or the first months, what is paid
/// after that and how it ends, if said, and what the plan includes, a line
/// each.
typedef PlanOffer = ({
  String price,
  String covers,
  String? after,
  List<String> includes,
});

/// The plan block: where the plan stands, in sentences, the plan on offer
/// if the account has none to renew or come back to, its buttons, and
/// whether the web sells the plan in their place, where the app takes no
/// payment.
typedef PlanBlock = ({
  List<String> lines,
  PlanOffer? offer,
  List<PlanButton> buttons,
  bool onWeb,
});

/// The plan block, from `credits`: its words by the plan, its buttons by
/// `can`.
PlanBlock planBlock(CreditsView credits, {DateTime? now}) {
  // `can.plan` is `start` for a plan this version can't read, too.
  if (credits.plan?.state == PlanState.unknown) {
    return (
      lines: const ["Update lexe.bot to see the plan."],
      offer: null,
      buttons: [],
      onWeb: false,
    );
  }
  String date(int at) => date_format.formatDay(at * 1000, now: now);
  final can = credits.can;
  final starts = switch (credits.plan?.state) {
    null || PlanState.broken => true,
    _ => false,
  };
  return (
    lines: _planLines(credits, date),
    offer: starts ? _planOffer(credits.offer) : null,
    buttons: _planButtons(credits, date),
    onWeb:
        !takesPayment &&
        can.planBy.isNotEmpty &&
        (can.plan == PlanAction.start || can.plan == PlanAction.comeBack),
  );
}

/// The line by a new chat's greeting while a plan Lexe gave is in force
/// and the account has no chat yet, [freeTimeEnding]'s in its last days;
/// null otherwise.
String? freeTimeLine(PlanView? plan, int chats, {DateTime? now}) {
  if (plan case PlanView(
    state: PlanState.active,
    method: PayMethod.comp,
    :final paidUntil,
  ) when chats == 0) {
    final until = date_format.formatDay(paidUntil * 1000, now: now);
    return freeTimeEnding(plan, now: now) ??
        "lexe.bot is free for you until $until.";
  }
  return null;
}

/// How many days before its end a plan Lexe gave says it is ending.
const _freeTimeEndingDays = 7;

/// In the last [_freeTimeEndingDays] days of a plan Lexe gave that no card
/// or wallet can renew, the line that says when it ends, and where the app
/// takes payment, to add a card; null otherwise. Its days are the device's,
/// by its clock in its zone, as `date_format` dates them.
String? freeTimeEnding(PlanView? plan, {DateTime? now}) {
  if (plan case PlanView(
    state: PlanState.active,
    method: PayMethod.comp,
    renewsBy: null,
    renewal: null,
    :final paidUntil,
  )) {
    final today = now ?? DateTime.now();
    final at = paidUntil * 1000;
    final left = _daysUntil(at, today);
    if (left < 0 || left > _freeTimeEndingDays) return null;
    final ends = left == 0 ? "today" : date_format.formatDay(at, now: today);
    final ask = takesPayment ? " Add a card to keep going." : "";
    return "Your free time ends $ends.$ask";
  }
  return null;
}

/// The days from `now`'s date to `unixMs`'s, in the local zone.
int _daysUntil(int unixMs, DateTime now) {
  // Each date's midnight read as UTC's, so a change of the clocks in between
  // doesn't shorten or lengthen a day.
  DateTime date(DateTime local) =>
      DateTime.utc(local.year, local.month, local.day);
  final at = DateTime.fromMillisecondsSinceEpoch(unixMs);
  return date(at).difference(date(now.toLocal())).inDays;
}

/// The plan to start, from `offer`. Where the app takes no payment, its
/// price a month alone: no months free, and no way to cancel.
PlanOffer _planOffer(OfferView offer) {
  final price = offer.planPrice;
  final free = takesPayment ? offer.planFreeMonths : 0;
  const cancel = "Cancel any time.";
  return (
    price: price,
    covers: free == 0 ? "a month" : "for your first ${_months(free)} months",
    after: switch (free) {
      _ when !takesPayment => null,
      0 => cancel,
      _ => "Then $price a month. $cancel",
    },
    includes: [
      "Your own cloud computer, storage included",
      "${offer.allowance} to use each week",
    ],
  );
}

/// Where the plan stands, if the account has had one. Where the app takes no
/// payment, a lapsed plan's lines say until when its computer is kept, and
/// not what paying would bring back.
List<String> _planLines(CreditsView credits, String Function(int at) date) {
  final first = _firstMonths(credits.offer);
  final plan = credits.plan;
  if (plan == null) return const [];
  final ended = "The plan ended on ${date(plan.paidUntil)}.";
  return switch (plan.state) {
    PlanState.broken => [ended],
    PlanState.lapsed => switch (plan.comeback) {
      null => [ended],
      final back when !takesPayment => [
        ended,
        "Your computer and its files are kept until ${date(back.breaksAt)}.",
      ],
      final back => [
        "$ended Pay ${back.price} to come back: that covers it until "
            "${date(back.paidUntil)}.$first",
        "Pay by ${date(back.breaksAt)} to keep your computer and its files.",
      ],
    },
    PlanState.active || PlanState.unknown => [
      switch ((plan.renewal, plan.renewsBy)) {
        (PlanRenewal.renews, RenewsBy.wallet) =>
          "Renews on ${date(plan.paidUntil)} from your wallet",
        (PlanRenewal.renews, _) => "Renews on ${date(plan.paidUntil)}",
        (PlanRenewal.ends, _) => "Ends on ${date(plan.paidUntil)}",
        (null, _) when plan.method == PayMethod.comp =>
          "Free until ${date(plan.paidUntil)}",
        (null, _) => "Paid until ${date(plan.paidUntil)}",
      },
      "${credits.offer.planPrice} a month, with ${credits.offer.allowance} "
          "each week.$first",
    ],
  };
}

/// The months free with a first payment, said after a price's line, if the
/// offer has any and the app takes payment.
String _firstMonths(OfferView offer) => switch (offer.planFreeMonths) {
  _ when !takesPayment => "",
  0 => "",
  final free => " Your first ${_months(free)} months for the price of one.",
};

/// How many months a first payment buys with `free` free ones, in words.
String _months(int free) => free == 1 ? "two" : "${free + 1}";

/// What the user may do about the plan: resume an active plan's renewal,
/// pay by each method it may be paid by now, manage a card that renews it
/// on Stripe, and, rarely wanted, stop its renewal. Where the app takes no
/// payment, only stop the renewal, which pays for nothing.
List<PlanButton> _planButtons(
  CreditsView credits,
  String Function(int at) date,
) {
  final plan = credits.plan;
  final action = credits.can.plan;
  final renewsBy = plan?.renewsBy;
  // A wallet that takes over the renewal pays from the end of the months
  // paid for.
  final from = plan == null ? "" : date(plan.paidUntil);
  final price = switch (plan?.comeback?.price) {
    final price? => " $price",
    null => "",
  };
  PlanButton? by(PayMethod method) {
    final intent = PlanCheckoutIntent(method: method);
    final (label, note) = switch ((action, method)) {
      (PlanAction.start, PayMethod.card) => ("Start the plan", null),
      (PlanAction.start, PayMethod.wallet) => (
        "Start the plan from wallet",
        null,
      ),
      (PlanAction.comeBack, PayMethod.card) => ("Pay$price", null),
      (PlanAction.comeBack, PayMethod.wallet) => (
        "Pay$price from wallet",
        null,
      ),
      (PlanAction.addCard, PayMethod.card) when renewsBy == RenewsBy.wallet => (
        "Renew by card instead",
        null,
      ),
      (PlanAction.addCard, PayMethod.card) => (
        "Add a card",
        "The plan ends then unless a card is added.",
      ),
      (PlanAction.addCard, PayMethod.wallet) => (
        "Renew from wallet",
        "Nothing is charged now. The wallet pays for each month from $from.",
      ),
      (PlanAction.manage, PayMethod.wallet) => (
        "Renew from wallet instead",
        "Nothing is charged now. The wallet pays for each month from $from, "
            "and the renewal on Stripe ends.",
      ),
      _ => (null, null),
    };
    return label == null ? null : (label: label, intent: intent, note: note);
  }

  // Only an active plan's line says when it renews or ends.
  final renewal = plan?.state == PlanState.active ? plan?.renewal : null;
  return [
    if (renewal == PlanRenewal.ends && takesPayment)
      (
        label: "Resume renewal",
        intent: const SetRenewalIntent(renews: true),
        note: null,
      ),
    if (takesPayment) ...[
      if (action == PlanAction.manage)
        (
          label: "Manage on Stripe",
          intent: const OpenPortalIntent(),
          note: null,
        ),
      for (final method in credits.can.planBy) ?by(method),
    ],
    if (renewal == PlanRenewal.renews)
      (
        label: "Stop renewal",
        intent: const SetRenewalIntent(renews: false),
        note: null,
      ),
  ];
}

/// The allowance's line under its bar: how much is left, or what is owed
/// past it, and when it resets, by day and time in the user's zone.
String allowanceLine(AllowanceView allowance, {DateTime? now}) {
  final reset = date_format.formatDayAndTime(
    allowance.resetsAt * 1000,
    now: now,
  );
  if (allowance.over case final over?) {
    return "Over by $over, paid first from the next allowance · $reset";
  }
  return allowance.usedUp
      ? "Used up · resets $reset"
      : "${allowance.left} of ${allowance.size} credits left · resets $reset";
}

// --- Top-ups --- //

/// A top-up's amount as the user types it in dollars, `25` or `25.50`, in
/// cents; null if it isn't one. This is the one place the app reads money,
/// to send the core its cents.
int? centsOf(String dollars) {
  // A longer amount could overflow `int` and wrap into an allowed one, so
  // read at most twelve digits of dollars, far past any top-up.
  final typed = RegExp(
    r"^(\d{1,12})(?:\.(\d{1,2}))?$",
  ).firstMatch(dollars.trim());
  if (typed == null) return null;
  final cents = int.parse((typed[2] ?? "").padRight(2, "0"));
  return int.parse(typed[1]!) * 100 + cents;
}

/// What the amount field starts at: the top-up the offer suggests.
String startingDollars(OfferView offer) {
  final cents = offer.topUpDefaultCents;
  final (dollars, part) = (cents ~/ 100, cents % 100);
  if (part == 0) return "$dollars";
  return "$dollars.${part.toString().padLeft(2, "0")}";
}

/// Whether `cents` is a top-up the offer allows; the core checks again.
bool allowed(int cents, OfferView offer) =>
    cents >= offer.topUpMinCents && cents <= offer.topUpMaxCents;

/// The button that pays for a top-up by `method`: by card, its amount in
/// `cents` once it is one.
String topUpLabel(PayMethod method, int? cents) => switch (method) {
  PayMethod.wallet => "Pay from wallet",
  PayMethod.invoice => "Pay a Lightning invoice",
  _ when cents != null => "Pay ${dollarWords(cents: cents)}",
  _ => "Pay",
};

/// While no top-up can be paid: the link to the plan, which credits need, and
/// the words after it; null if there is no plan to start, or where the app
/// takes no payment, which says nothing that asks for one.
({String link, String rest})? planFirst(CreditsView credits) {
  final link = switch (credits.plan?.state) {
    _ when !takesPayment => null,
    null || PlanState.broken => "Start a plan",
    PlanState.lapsed => "Restart your plan",
    PlanState.active || PlanState.unknown => null,
  };
  if (link == null) return null;
  final left = credits.balanceMicro > 0;
  return (link: link, rest: left ? "to use your credits." : "to get credits.");
}

// --- Lightning --- //

/// An amount in sats, in the user's locale: "41,234 sats".
String satsWords(int sats) =>
    "${NumberFormat.decimalPattern().format(sats)} sats";

/// How long is left until `expiresAt`, unix seconds, as minutes and
/// seconds: "9:05", and "0:00" once it is past.
String timeLeft(int expiresAt, {DateTime? now}) {
  final at = DateTime.fromMillisecondsSinceEpoch(expiresAt * 1000);
  final left = at.difference(now ?? DateTime.now());
  final seconds = left.isNegative ? 0 : left.inSeconds;
  return "${seconds ~/ 60}:${(seconds % 60).toString().padLeft(2, "0")}";
}

// --- The wallet --- //

/// Whether the credit page shows the wallet card: one is connected, or the
/// card offers to connect one.
bool showsWallet(CreditsView credits) =>
    credits.wallet != null || offersConnect(credits);

/// Whether the card offers to connect a wallet: the app takes payment,
/// wallets are on here, and none is connected that can pay.
bool offersConnect(CreditsView credits) =>
    takesPayment &&
    credits.can.connectWallet &&
    switch (credits.wallet?.standing) {
      null || RevokedWalletStanding() || ExpiredWalletStanding() => true,
      _ => false,
    };

/// The NWC wallets the app offers, in the order of lexe-router's picker.
/// Coinos and Alby Hub approve on their page, whose way back into the app
/// needs a universal link, so the app leaves them out.
const offeredWallets = [
  NwcWallet.albyGo,
  NwcWallet.zeus,
  NwcWallet.primal,
  NwcWallet.other,
];

/// Where an NWC wallet makes a connection string to paste, as lexe-router's
/// picker says it, or null for one that approves a link in its app or on its
/// page.
String? pasteHint(NwcWallet wallet) => switch (wallet) {
  NwcWallet.zeus =>
    "In Zeus, open Tools → Nostr Wallet Connect service, create a "
        "connection and copy it.",
  NwcWallet.primal =>
    "In Primal, open Settings → Wallet → Connected Apps, create a "
        "connection and copy it.",
  NwcWallet.other =>
    "Create a connection for lexe.bot in your wallet and paste it here.",
  NwcWallet.alby || NwcWallet.albyGo || NwcWallet.coinos => null,
};

/// An NWC wallet's name, as lexe-router's picker says it.
String nwcName(NwcWallet wallet) => switch (wallet) {
  NwcWallet.alby => "Alby Hub",
  NwcWallet.albyGo => "Alby Go",
  NwcWallet.coinos => "Coinos",
  NwcWallet.primal => "Primal",
  NwcWallet.zeus => "Zeus",
  NwcWallet.other => "Other wallet",
};

/// Under the wallets to connect: that staging can't charge Lexe's.
String? connectHint(OfferView offer) => offer.lexeReadOnly
    ? "A Lexe wallet connects read only here, so staging can't charge it."
    : null;

/// What a connect flow asks for again: the same connection, unless the flow
/// was pasted, whose string isn't kept, or another page started it.
Intent? connectAgain(ConnectBy by) => switch (by) {
  LexeConnectBy() => const ConnectLexeIntent(),
  NwcConnectBy(:final wallet?) => ConnectNwcIntent(wallet: wallet),
  NwcConnectBy() || PastedConnectBy() => null,
};

/// What approving lets lexe.bot do with an NWC wallet. It says nothing of the
/// wallet's own features, such as a budget, as those aren't ours to promise.
const List<String> _nwcGrants = [
  "lexe.bot can charge this wallet for your plan and any top-ups you buy",
  "You won't have to approve each payment",
  "Nothing is charged when you approve",
];

/// What approving lets lexe.bot do with a Lexe wallet, which asks for a
/// monthly budget and counts fees toward it.
List<String> _lexeGrants({required bool readOnly}) => readOnly
    ? const [
        "lexe.bot can see your Lexe wallet and its balance",
        "It can't charge the wallet, as this is staging",
      ]
    : const [
        "lexe.bot can charge your Lexe wallet for your plan and any top-ups "
            "you buy",
        "You won't have to approve each payment",
        "It can't charge more than the monthly budget you approve, fees "
            "included",
        "Nothing is charged when you approve",
      ];

/// A flow waiting for the user's approval: what it asks, whether the wallet
/// approves on its `page`, which no QR code reaches, rather than by its link
/// as one to scan; what approving lets lexe.bot do, and the label of the
/// button that opens the link.
typedef OpenFlow = ({String ask, bool page, List<String> grants, String open});

/// An open flow's words, or null for a web address that [pageLink] refuses,
/// which may open another host than it reads as, so the flow offers it
/// neither way. An NWC wallet whose link is a web page approves there; any
/// other flow's link is scanned or opened in the wallet's app. A Lexe wallet
/// connects read only where `offer` says.
OpenFlow? openFlow(ConnectBy by, String link, OfferView offer) {
  final web = RegExp("^https?:", caseSensitive: false).hasMatch(link);
  if (web && pageLink(link) == null) return null;
  final grants = by is LexeConnectBy
      ? _lexeGrants(readOnly: offer.lexeReadOnly)
      : _nwcGrants;
  final name = switch (by) {
    NwcConnectBy(wallet: final wallet?) when wallet != NwcWallet.other =>
      nwcName(wallet),
    _ => "your wallet",
  };
  if (by is NwcConnectBy && web) {
    return (
      ask: "Approve the connection on $name's page",
      page: true,
      grants: grants,
      open: "Open $name",
    );
  }
  return (
    ask: "Scan with ${by is NwcConnectBy ? name : "the Lexe app"}",
    page: false,
    grants: grants,
    open: by is NwcConnectBy ? "Open in wallet" : "Open in Lexe",
  );
}

/// When an open flow expires, `expiresAt` in unix seconds, as of `now`:
/// "QR code expires in 9 minutes (at 4:19 PM)", or "This request expires
/// in …" for one approved on the wallet's `page`.
String expiryLine(int expiresAt, {required bool page, DateTime? now}) {
  final at = DateTime.fromMillisecondsSinceEpoch(expiresAt * 1000);
  final left = at.difference(now ?? DateTime.now());
  final minutes = (left.inMilliseconds / 60000).round();
  final wait = switch (minutes) {
    _ when left < const Duration(minutes: 1) => "less than a minute",
    1 => "1 minute",
    _ => "$minutes minutes",
  };
  final what = page ? "This request" : "QR code";
  final time = date_format.formatTimeOfDay(at.hour, at.minute);
  return "$what expires in $wait (at $time)";
}

/// The connected wallet's lines under its name: what it is, unless its name
/// says so, and since when, when its connection ends, and how it stands.
/// Where the app takes payment, an ended connection's line asks to connect
/// the wallet again.
List<String> walletLines(WalletView wallet, {DateTime? now}) {
  String day(int at) => date_format.formatDay(at * 1000, now: now);
  final again = takesPayment ? " Connect the wallet again to pay with it." : "";
  final kind = switch (wallet.kind) {
    WalletKind.lexe => "Lexe",
    WalletKind.nwc => "Nostr Wallet Connect",
    WalletKind.other => null,
  };
  final repeats = kind?.toLowerCase() == wallet.name.toLowerCase();
  final said = kind == null || repeats ? "" : "$kind · ";
  final standing = wallet.standing;
  return [
    "${said}Connected ${day(wallet.connectedAt)}",
    if (wallet.expiresAt case final ends?
        when standing is! ExpiredWalletStanding)
      "Its connection ends ${day(ends)}.",
    ...switch (standing) {
      RetryingWalletStanding(:final why, :final at) => [
        "Couldn't charge it for the plan. Trying again "
            "${date_format.formatDayAndTime(at * 1000, now: now)}.",
        "Reason: $why",
      ],
      RevokedWalletStanding(:final why) => [
        "This connection was revoked, so lexe.bot can't charge it.$again",
        if (why.isNotEmpty) "Reason: $why",
      ],
      ExpiredWalletStanding() => [
        switch (wallet.expiresAt) {
          final ended? => "This connection ended on ${day(ended)}.$again",
          null => "This connection has ended.$again",
        },
      ],
      ReadOnlyWalletStanding() => const [
        "Read only: staging can't charge a Lexe wallet.",
      ],
      ReadyWalletStanding() || UnknownWalletStanding() => const <String>[],
    },
  ];
}

/// Beside "Disconnect" while the wallet renews the plan: that the plan then
/// ends with its paid months, or at once if they already have, unless paid
/// another way where the app takes payment.
String? disconnectNote(CreditsView credits, {DateTime? now}) {
  if (credits.plan case PlanView(renewsBy: RenewsBy.wallet, :final paidUntil)) {
    final at = paidUntil * 1000;
    final ended = at <= (now ?? DateTime.now()).millisecondsSinceEpoch;
    final ends = ended
        ? "at once"
        : "on ${date_format.formatDay(at, now: now)}";
    final unless = takesPayment ? " unless you pay another way" : "";
    return "The plan then ends $ends$unless.";
  }
  return null;
}

// --- On the web --- //

/// What stands in the buttons that pay for `purpose` where the app takes no
/// payment: where the app may link to the web, what the web sells, and
/// otherwise that this app doesn't sell it.
String onWebLine(
  PaymentPurpose purpose,
  OfferView offer, {
  required bool linked,
}) => switch ((purpose, linked)) {
  (PaymentPurpose.plan || PaymentPurpose.card, true) =>
    "The plan is ${offer.planPrice} a month on the web.",
  (PaymentPurpose.topUp, true) => "Buy credits on the web.",
  (PaymentPurpose.plan || PaymentPurpose.card, false) =>
    "The plan can't be bought in this app.",
  (PaymentPurpose.topUp, false) => "Credits can't be bought in this app.",
};

// --- Stripe --- //

/// The payment for `purpose`, whose panel stands in its button's place:
/// the plan's, or the credits'.
PaymentView? paymentFor(CreditsView credits, PaymentPurpose purpose) =>
    credits.payment?.purpose == purpose ? credits.payment : null;

/// What a paid payment says: the plan's new end, a payment method saved,
/// or what a top-up added.
String paidWords(PaymentView payment, {DateTime? now}) {
  if (payment.purpose == PaymentPurpose.topUp) {
    return "Paid. ${payment.buys} added.";
  }
  if (payment.price == null) return "Payment method saved.";
  return switch (payment.state) {
    PaidPaymentState(:final paidUntil?) =>
      "Paid. The plan is paid until "
          "${date_format.formatDay(paidUntil * 1000, now: now)}.",
    _ => "Paid.",
  };
}

/// What an expired payment says: its invoice's, its charge's or its page's.
String expiredLine(PaymentView payment) => switch (payment.method) {
  PayMethod.invoice => "This invoice expired unpaid.",
  PayMethod.wallet => "This charge expired unpaid.",
  _ => "The payment page expired. Nothing was charged.",
};

/// The link to Stripe's page: for the portal, a payment method saved
/// alone, or a payment.
String stripeLink(PaymentView? payment) => switch (payment) {
  null => "Manage on Stripe",
  PaymentView(price: null) => "Add the card on Stripe",
  _ => "Continue on Stripe",
};

/// Stripe's page to open now: a payment's or the portal's, once ready.
String? stripeUrl(CreditsView credits) =>
    switch ((credits.payment?.state, credits.portal)) {
      (ReadyPaymentState(:final url), _) => url,
      (_, ReadyPortalView(:final url)) => url,
      _ => null,
    };

/// Whether a page on Stripe is coming or open.
bool onStripe(CreditsView credits) =>
    switch ((credits.payment?.state, credits.portal)) {
      (StartingPaymentState() || ReadyPaymentState(), _) => true,
      (null, StartingPortalView() || ReadyPortalView()) => true,
      _ => false,
    };

/// Whether coming back to the app checks: a page on Stripe coming or open,
/// or the credit, while out of it with no payment shown, as a plan paid or
/// given elsewhere may have changed it.
bool checksOnReturn(CreditsView credits) =>
    onStripe(credits) || (credits.outOfCredit && credits.payment == null);

// --- History --- //

/// How many entries the history shows at first, so that the page stays short
/// for someone who didn't come for it; "Load more" then shows the whole page
/// that was read, and the next pages after that.
const firstEntries = 4;

/// What the history shows in place of its rows, if anything: the first page
/// on its way, the first page failed, or no entries at all.
enum HistoryShown {
  loading,
  failed,
  empty,
  entries;

  static HistoryShown of(CreditHistoryView? history) {
    if (history != null && history.entries.isNotEmpty) return entries;
    if (history == null || history.loading) return loading;
    return history.error != null ? failed : empty;
  }
}

/// What the kinds of charge are, under the history's heading, with what a
/// web search costs where the offer says.
String kindsNote(String? searchPrice) {
  final each = searchPrice == null ? "" : ", $searchPrice each";
  return "Cloud computer is the time your agent's computer is awake, and the "
      "data it sends. Models is what the AI models charge for its replies, "
      "and what its web searches cost$each.";
}

/// What an entry was: `Plan`, `Cloud computer`.
String entryLabel(CreditEntryView entry) => switch (entry.kind) {
  CreditKind.payment => "Plan",
  CreditKind.topUp => "Top-up",
  CreditKind.adjustment => "Adjustment",
  CreditKind.compute => "Cloud computer",
  CreditKind.models => "Models",
  CreditKind.webSearch => "Web search",
  CreditKind.other => "Other",
};

/// When an entry was: for a day's sum, that UTC day, said as one, `Nov 12,
/// UTC`; else its local day and time, `Nov 12, 9:14 AM`.
String entryWhen(CreditEntryView entry, {DateTime? now}) {
  final at = entry.at * 1000;
  return entry.day
      ? date_format.formatUtcDay(at, now: now)
      : date_format.formatDayAndTime(at, now: now);
}

/// What a row says where its amount stands, beside it (what a top-up paid)
/// and under it.
typedef EntryAmount = ({String amount, String? paid, String? under});

EntryAmount entryAmount(CreditEntryView entry, {DateTime? now}) {
  String day(int at) => date_format.formatDay(at * 1000, now: now);
  return switch (entry.kind) {
    // A payment for the plan buys no credit: what it paid stands in the
    // amount's place, and the months it bought under it.
    CreditKind.payment => (
      amount: entry.paid ?? "",
      paid: null,
      under: switch (entry.period) {
        PeriodView(:final from, :final to) => "${day(from)} – ${day(to)}",
        null => null,
      },
    ),
    CreditKind.topUp => (
      amount: entry.amount ?? "",
      paid: entry.paid,
      under: _owed(entry),
    ),
    _ => (
      amount: entry.amount ?? entry.paid ?? "",
      paid: null,
      under: _drawnFrom(entry.from) ?? _owed(entry),
    ),
  };
}

/// What part of a credit paid what was owed, if any did.
String? _owed(CreditEntryView entry) => switch (entry.owed) {
  final owed? => "$owed paid what was owed",
  null => null,
};

/// Where a day's charge came from, unless it was all the credits.
String? _drawnFrom(DrawnFrom? from) => switch (from) {
  AllowanceDrawnFrom() => "from the allowance",
  BothDrawnFrom(:final credits) => "from the allowance, and $credits",
  CreditsDrawnFrom() || null => null,
};
