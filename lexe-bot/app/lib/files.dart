// How a home's files read on the Files page: their paths, a folder's pages,
// the pictures it shows, why none show, and when a copy of them is from.

import 'dart:convert' show jsonDecode, utf8;
import 'dart:math' show max;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AsleepHomeState,
        ConnectingHomeState,
        CreditsView,
        ErrorKind,
        FailedHomeState,
        HaltedHomeState,
        HomeKind,
        HomeView,
        NextComputer,
        NoComputerHomeState,
        OfflineHomeState,
        OnlineHomeState,
        ToolStatus,
        UnpairedHomeState,
        UnreachableHomeState,
        WakingHomeState;
import 'package:lexe_bot/date_format.dart' show formatWhen;
import 'package:lexe_bot/widget/homes.dart'
    show removing, unreachableWords, wakeRefused;

/// What Files shows of `home`: its Trash if `trash`, else the file at `file`,
/// else the folder at `folder`. Under a file or the Trash, `folder` is the
/// one that shows once they close.
typedef FilesPlace = ({String home, String folder, String? file, bool trash});

/// A part of a folder's path, which goes to that folder.
typedef Crumb = ({String label, String path});

/// The parts of the folder at `path` on `home`: the agent's working
/// directory, by the home's name, then for an absolute path the root, then
/// each folder down to it. On a computer, the home's name stands for the
/// list of the folders it shares, and `share`, the one that holds `path`, is
/// a part whole.
List<Crumb> crumbs(String home, String path, [String? share]) {
  final all = <Crumb>[(label: home, path: "")];
  var at = "";
  if (share != null && (path == share || path.startsWith("$share/"))) {
    all.add((label: share, path: share));
    at = share;
  } else if (path.startsWith("/")) {
    all.add((label: "/", path: "/"));
    at = "/";
  }
  final rest = path.substring(at.length).split("/");
  for (final part in rest.where((part) => part.isNotEmpty)) {
    at = childPath(at, part);
    all.add((label: part, path: at));
  }
  return all;
}

/// The folder or file at `path` on `home`, written as its trail is: "Cloud
/// › notes › summary.md".
String trailText(String home, String path) =>
    crumbs(home, path).map((crumb) => crumb.label).join(" › ");

/// The path of `name`, in the folder at `folder`.
String childPath(String folder, String name) {
  if (folder.isEmpty) return name;
  return folder.endsWith("/") ? "$folder$name" : "$folder/$name";
}

/// The path of the folder that holds `path`.
String parentPath(String path) {
  final trimmed = path.replaceFirst(RegExp(r"/+$"), "");
  final at = trimmed.lastIndexOf("/");
  if (at < 0) return "";
  return at == 0 ? "/" : trimmed.substring(0, at);
}

/// The last part of `path`.
String baseName(String path) {
  final last = path.replaceFirst(RegExp(r"/+$"), "").split("/").last;
  return last.isEmpty ? path : last;
}

/// How many of a folder's entries a page of its list holds.
const int perPage = 100;

/// How many pages `count` entries fill: one, even for none.
int pageCount(int count) => max(1, (count + perPage - 1) ~/ perPage);

/// The entries on page `page`, from 1, of `entries`.
List<T> pageEntries<T>(List<T> entries, int page) =>
    entries.skip((page - 1) * perPage).take(perPage).toList();

/// The numbers a pager shows on page `page` of `count`: each, of seven pages
/// or fewer; else the first, the last, and the page with a neighbour each
/// side, a null for each run left out between them, or for a run of one, its
/// number.
List<int?> pagerNumbers(int page, int count) {
  if (count <= 7) return [for (var n = 1; n <= count; n++) n];
  final kept = {
    1,
    page - 1,
    page,
    page + 1,
    count,
  }.where((n) => n >= 1 && n <= count);
  final numbers = <int?>[];
  var last = 0;
  for (final n in kept) {
    if (n - last == 2) numbers.add(n - 1);
    if (n - last > 2) numbers.add(null);
    numbers.add(n);
    last = n;
  }
  return numbers;
}

/// The tools that write the file their `path` names: the agent's, and the
/// fake's.
const Set<String> _writers = {"write", "edit", "write_file"};

/// Every tool whose call can change files on its home.
const Set<String> _changers = {
  ..._writers,
  "save_attachment",
  "save_cloud_file",
  "shell",
};

/// Whether a call of the tool `name` can change files on its home.
bool changesFiles(String? name) => _changers.contains(name);

/// The file that a finished call wrote, as its `path` says, if it wrote one.
String? writtenFile(String? name, ToolStatus status, String input) {
  if (status != ToolStatus.done || !_writers.contains(name)) return null;
  final Object? args;
  try {
    args = jsonDecode(input);
  } on FormatException {
    return null;
  }
  return switch (args) {
    {"path": final String path} when path.isNotEmpty => path,
    _ => null,
  };
}

/// `text` in pieces of about `size` characters, each a run of whole lines
/// where its lines are short enough, without the line break between two
/// pieces: so that a long text lays out a piece at a time.
List<String> textPieces(String text, {int size = 4096}) {
  assert(size > 1, "A piece holds a character of two code units");
  final pieces = <String>[];
  var start = 0;
  while (start < text.length) {
    var end = start + size;
    var next = end;
    if (end >= text.length) {
      // The last line's break would show as an empty line.
      next = text.length;
      end = text.endsWith("\n") ? next - 1 : next;
    } else if (text.lastIndexOf("\n", end) case final at when at >= start) {
      end = at;
      next = at + 1;
    } else if (isHighSurrogate(text.codeUnitAt(end - 1))) {
      // A line longer than a piece breaks anywhere but within a character.
      end = next = end - 1;
    }
    pieces.add(text.substring(start, end));
    start = next;
  }
  return pieces;
}

/// Whether `unit` is the first of a character's two UTF-16 code units.
bool isHighSurrogate(int unit) => unit >= 0xD800 && unit <= 0xDBFF;

/// Why `name` can't be a file's or folder's name in a folder, or null if it
/// can be.
String? badName(String name) {
  if (name.contains("/")) return "A name can't hold a /.";
  if (name == "." || name == "..") return "That name is taken by the system.";
  return null;
}

/// The pictures shown in place, by their names' endings, as on the web.
const Set<String> _pictures = {"gif", "jpeg", "jpg", "png", "svg", "webp"};

/// Whether a file named `name` shows in place, as a picture.
bool isPicture(String name) {
  final dot = name.lastIndexOf(".");
  return dot >= 0 && _pictures.contains(name.substring(dot + 1).toLowerCase());
}

/// Whether the file `name` is a PDF, by its name's ending.
bool isPdf(String name) => name.toLowerCase().endsWith(".pdf");

/// Whether the file `name`, if it is text, shows as text, to edit.
bool isEditable(String name) => !isPicture(name) && !isPdf(name);

/// Whether the file `name` is a CSV, by its name's ending, as the core reads
/// it.
bool isCsv(String name) => name.toLowerCase().endsWith(".csv");

/// `name`, a file's on a home and so untrusted, as a name safe to write on
/// this device: its last part, of letters, digits, spaces and `._()-`
/// alone, with no dot or space at either end, and at most 200 bytes in
/// UTF-8, cut before a short extension, which it keeps. An empty one is
/// `file`, and one that Windows reserves, as `CON` or `com1.txt`, gets a
/// `_` before it.
String safeFileName(String name) {
  final kept = _trimmed(baseName(name).replaceAll(_unsafe, ""));
  final extension = _extension.firstMatch(kept)?[0] ?? "";
  return _named(kept.substring(0, kept.length - extension.length), extension);
}

/// `name` as [safeFileName] makes it, but ending in `.pdf`.
String safePdfName(String name) => _named(
  baseName(name).replaceAll(_unsafe, "").replaceFirst(_pdfEnding, ""),
  ".pdf",
);

/// `stem`, trimmed and cut to fit at most 200 bytes with `extension`, then
/// `extension`. An empty stem is `file`, and a name that Windows reserves
/// gets a `_` before it.
String _named(String stem, String extension) {
  var start = _trimmed(stem);
  if (start.isEmpty) start = "file";
  if (_reserved.hasMatch("$start$extension")) start = "_$start";
  final room = 200 - utf8.encode(extension).length;
  return "${_trimmed(_cutToBytes(start, room))}$extension";
}

/// `text`'s longest start of at most `most` bytes in UTF-8.
String _cutToBytes(String text, int most) {
  var bytes = 0;
  return String.fromCharCodes(
    text.runes.takeWhile((rune) {
      bytes += switch (rune) {
        < 0x80 => 1,
        < 0x800 => 2,
        < 0x10000 => 3,
        _ => 4,
      };
      return bytes <= most;
    }),
  );
}

String _trimmed(String text) => text.replaceAll(_untrimmed, "");

final _unsafe = RegExp(r"[^\p{L}\p{N} ._()-]", unicode: true);
final _pdfEnding = RegExp(r"\.pdf[. ]*$", caseSensitive: false);
final _untrimmed = RegExp(r"^[. ]+|[. ]+$");
final _extension = RegExp(r"\.[^.]{1,16}$");

/// A name Windows reserves for a device, whatever its case and extension.
final _reserved = RegExp(
  r"^(CON|PRN|AUX|NUL|COM[0-9¹²³]|LPT[0-9¹²³]) *(\.|$)",
  caseSensitive: false,
);

/// What the user can do for a home whose files can't show.
enum NoticeAction { wake, credits, pair }

/// Why a home's files can't show, and what mends it.
typedef FilesNotice = ({
  /// A heading, for a home the client can't reach.
  String? title,
  String text,
  NoticeAction? action,

  /// The wake's label, for [NoticeAction.wake].
  String? wakeLabel,
});

/// Why `home`'s files can't show now, with the account's `credits`, and
/// what mends it; or null while its session is open, and its files are
/// asked of it.
FilesNotice? filesNotice(HomeView home, CreditsView? credits) {
  final name = home.name;
  final refused = wakeRefused(home, credits);
  FilesNotice notice(
    String text, {
    String? title,
    NoticeAction? action,
    String? wakeLabel,
  }) => (
    title: title,
    text: text,
    // A home being removed has nothing to do but wait.
    action: removing(home) ? null : action,
    wakeLabel: wakeLabel,
  );
  FilesNotice wakes(String text, String label) =>
      notice(text, action: NoticeAction.wake, wakeLabel: label);

  return switch (home.state) {
    OnlineHomeState() || HaltedHomeState() => null,
    AsleepHomeState() when refused => notice(
      "$name is asleep. "
      "${credits?.whyOutMessage ?? "Wake $name to see the files."}",
      action: NoticeAction.credits,
    ),
    // The credit, once read, may yet refuse a wake.
    AsleepHomeState() when credits == null => notice(
      "$name is asleep. Wake $name to see the files.",
    ),
    AsleepHomeState() => wakes(
      "$name is asleep. Wake $name to see the files.",
      "Wake now",
    ),
    WakingHomeState() => notice(
      "$name is waking. The files show once $name is awake.",
    ),
    ConnectingHomeState() => notice("Connecting to $name…"),
    UnreachableHomeState() => notice(
      unreachableWords(home)!,
      title: "Can't reach $name",
    ),
    OfflineHomeState() => notice(
      "$name is offline. The files show once $name is back online.",
    ),
    UnpairedHomeState() => notice(
      "Pair this device with $name to see the files.",
      action: NoticeAction.pair,
    ),
    NoComputerHomeState(:final next) => switch (next) {
      NextComputer.withPlan => notice(
        "$name has no computer, so it has no files.",
        action: NoticeAction.credits,
      ),
      NextComputer.whenUsed => wakes(
        "$name has no computer, so it has no files.",
        "Start now",
      ),
    },
    FailedHomeState(:final error) => switch (error.kind) {
      ErrorKind.noCredit => notice(
        "$name didn't start. Reason: ${error.message}",
        action: NoticeAction.credits,
      ),
      _ when home.kind == HomeKind.cloud => wakes(
        "$name didn't start. Reason: ${error.message}",
        "Try again",
      ),
      _ => notice("$name didn't start. Reason: ${error.message}"),
    },
  };
}

/// What a bar over `home`'s folder or file says while it shows as this
/// device has it, which matched what the home had at `matchedAt` (unix ms),
/// with the account's `credits`, and what mends it: why the home can't be
/// asked, as [filesNotice] says it but for the files that don't show, then
/// when the copy is from.
FilesNotice copyNotice(
  HomeView home,
  CreditsView? credits,
  int matchedAt, {
  DateTime? now,
}) {
  final copy = "This is your copy from ${formatWhen(matchedAt, now: now)}.";
  final notice = filesNotice(home, credits);
  final (title, text) = switch (home.state) {
    AsleepHomeState() => switch (wakeRefused(home, credits)
        ? credits?.whyOutMessage
        : null) {
      final why? => (null, "${home.name} is asleep. $why $copy"),
      null => (null, "${home.name} is asleep. $copy"),
    },
    WakingHomeState() || ConnectingHomeState() => (null, copy),
    _ => (notice?.title, notice == null ? copy : "${notice.text} $copy"),
  };
  return (
    title: title,
    text: text,
    action: notice?.action,
    wakeLabel: notice?.wakeLabel,
  );
}
