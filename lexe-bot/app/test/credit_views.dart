// An account's credit, built by hand for a test, as the web's
// `test/credits.ts` builds it.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ActivePlanStanding,
        AllowanceView,
        CanView,
        CardView,
        ConnectView,
        CreditsChange,
        CreditsSummary,
        CreditsView,
        DuePlanStanding,
        DueView,
        FreeView,
        MethodsView,
        NormalCreditsStanding,
        OfferView,
        OutCreditsStanding,
        PayWith,
        PaymentView,
        PlanFailureView,
        PlanStanding,
        PlanView,
        PortalView,
        ReadyWalletStanding,
        TimedWords,
        WalletKind,
        WalletStanding,
        WalletView,
        WhyOut;

import 'credits_simple_test.dart' show creditSummary;

/// A summary for tests of the account's credit standing.
CreditsSummary standingSummary(WhyOut? why) => creditSummary(
  left: why == null ? 17345 : 0,
  standing: why == null
      ? const NormalCreditsStanding()
      : OutCreditsStanding(why: why),
);

/// The offer's $25 plan, and its extra credits from $10 to $1,000.
const offerView = OfferView(
  planPrice: r"$25",
  allowance: "5,000 credits",
  weekly: "5,000 weekly credits",
  topUpMinCents: 1000,
  topUpMin: r"$10",
  topUpDefaultCents: 2500,
  topUpDefault: r"$25",
  topUpMaxCents: 100000,
  topUpMax: r"$1,000",
  lexeReadOnly: false,
  planFreeMonths: 0,
  searchPrice: "75 credits",
);

/// What the core says a credit is worth and what spends credits, off the
/// free tier.
const worthWords =
    r"1,000 credits are worth $1. Credits pay for your agent's models and "
    "web searches, and for the time Cloud's computer is awake and the data "
    "that it sends.";

/// An account's credit, out of it for `whyOut` unless null, else with
/// 17,345 credits to spend, with no plan and the offer's $25 plan, but as
/// the rest says. The core's sentence for `whyOut` stands in as
/// `Out: <whyOut>.` `planWith` and `topUpWith` are the methods picked for
/// the plan and for extra credits. `free` is the free tier's day.
CreditsView creditsView(
  WhyOut? whyOut, {
  int balanceMicro = 12345678,
  String? spendable,
  String? spendableFrom,
  FreeView? free,
  PlanView? plan,
  CardView? card,
  List<WalletView> wallets = const [],
  PayWith? planWith,
  PayWith? topUpWith,
  ConnectView? connect,
  bool connectWallet = false,
  bool addCard = true,
  bool invoice = false,
  OfferView offer = offerView,
  PaymentView? payment,
  PortalView? portal,
  CreditsChange? changing,
  CreditsSummary? summary,
}) => CreditsView(
  balanceMicro: balanceMicro,
  balance: "12,345 credits",
  spendable: spendable ?? (whyOut == null ? "17,345 credits" : "0 credits"),
  spendableFrom: spendableFrom,
  worth: worthWords,
  outOfCredit: whyOut != null,
  whyOut: whyOut,
  whyOutMessage: whyOut == null ? null : "Out: ${whyOut.name}.",
  free: free,
  plan: plan,
  methods: MethodsView(
    card: card,
    wallets: wallets,
    plan: planWith,
    topUp: topUpWith,
  ),
  connect: connect,
  can: CanView(
    connectWallet: connectWallet,
    addCard: addCard,
    invoice: invoice,
  ),
  offer: offer,
  payment: payment,
  portal: portal,
  changing: changing,
  summary: summary,
);

/// The free tier's day, whose credit line is `line`, but as the rest says.
FreeView freeView(
  String line, {
  TimedWords? lead,
  TimedWords? low,
  String? balance,
  String? trial,
}) => FreeView(
  line: line,
  lead: lead,
  low: low,
  offersPlan: false,
  balance: balance,
  trial: trial,
  routines: "Routines wait.",
  routineWait: "Waits for Cloud.",
);

/// A plan that stands as `standing`.
PlanView planView(PlanStanding standing, {AllowanceView? allowance}) =>
    PlanView(name: "lexe.bot", allowance: allowance, standing: standing);

/// A plan paid for until `until`, which renews, but as the rest says.
PlanView activePlan(
  int until, {
  bool renews = true,
  bool free = false,
  int? breaksAt,
  AllowanceView? allowance,
}) => planView(
  ActivePlanStanding(
    until: until,
    renews: renews,
    free: free,
    breaksAt: breaksAt,
  ),
  allowance: allowance,
);

/// A plan due since `since`, a month of $25, within its grace, failed by
/// `failure`, but as the rest says.
PlanView duePlan(
  int since, {
  bool paused = false,
  String price = r"$25",
  PlanFailureView? failure,
  AllowanceView? allowance,
}) {
  const day = 86400;
  return planView(
    DuePlanStanding(
      due: DueView(
        since: since,
        graceUntil: since + day,
        paused: paused,
        months: 1,
        price: price,
        paidUntil: since + 30 * day,
        breaksAt: since + 45 * day,
        failure: failure,
      ),
    ),
    allowance: allowance,
  );
}

/// Wallet `id`, a ready Alby Hub connected Nov 2, 2026, but as the rest
/// says.
WalletView walletView(
  int id, {
  WalletKind kind = WalletKind.nwc,
  String name = "Alby Hub",
  int? expiresAt,
  WalletStanding standing = const ReadyWalletStanding(),
  bool pays = true,
}) => WalletView(
  id: id,
  kind: kind,
  name: name,
  connectedAt: DateTime.utc(2026, 11, 2, 12).millisecondsSinceEpoch ~/ 1000,
  expiresAt: expiresAt,
  standing: standing,
  pays: pays,
);

/// The Visa that the account's methods name.
const visa = CardView(name: "Visa ending in 4242");
