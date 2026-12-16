// What the user set about themselves, in Settings: the name and the time
// zone that every home's agent goes by, and the page that picks a zone.

import 'dart:async' show unawaited;

import 'package:app_rs_dart/ffi/app_rs.dart' as app_rs;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AboutView,
        ChangeAuthor,
        Intent,
        NameAboutField,
        SetAboutIntent,
        TzAboutField;
import 'package:flutter/material.dart' hide Intent;
import 'package:lexe_bot/about.dart'
    show agentChanged, city, nameCount, oneLine;
import 'package:lexe_bot/style.dart' show Fonts, LxIcons, LxPalette, Space;
import 'package:lexe_bot/widget/components.dart'
    show DoneNote, SectionLabel, announce, openPage;

/// What the user saved last in [AboutYou].
enum _Saved { name, tz }

/// What the user set about themselves, under its label: a name, saved as
/// the user leaves its field or presses Done, and a time zone, saved as it
/// is picked. `deviceZone` is this device's, which the agent goes by while
/// none is set.
class AboutYou extends StatefulWidget {
  const AboutYou({
    super.key,
    required this.about,
    required this.dispatch,
    required this.deviceZone,
    this.reveal = false,
  });

  final AboutView about;
  final ValueChanged<Intent> dispatch;
  final String? deviceZone;

  /// Scrolls into view once built, as Settings opened at it.
  final bool reveal;

  @override
  State<AboutYou> createState() => _AboutYouState();
}

class _AboutYouState extends State<AboutYou> {
  late final TextEditingController field = TextEditingController(
    text: this.kept,
  );
  final FocusNode focus = FocusNode();

  /// Whether the field holds the user's name, which differs from what is
  /// kept.
  bool editing = false;

  /// What the user saved last, until they change something else.
  _Saved? saved;

  /// The name saved since the user last typed, so that Done, then leaving
  /// the field, saves it once.
  String? sent;

  String get kept => this.widget.about.name ?? "";

  @override
  void initState() {
    super.initState();
    this.focus.addListener(() {
      if (!this.focus.hasFocus) this.saveName();
    });
    if (!this.widget.reveal) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (this.mounted) Scrollable.ensureVisible(this.context);
    });
  }

  @override
  void didUpdateWidget(AboutYou oldWidget) {
    super.didUpdateWidget(oldWidget);
    // The field follows what is kept until the user edits it, and edits
    // that come to what is kept, as once a save is kept, are no edits.
    if (!this.editing) {
      // Setting it, even to the same text, would move the cursor.
      if (this.field.text != this.kept) this.field.text = this.kept;
    } else if (this.field.text == this.kept) {
      this.editing = false;
    }
  }

  @override
  void dispose() {
    this.field.dispose();
    this.focus.dispose();
    super.dispose();
  }

  void edit(String text) => this.setState(() {
    this.saved = null;
    this.sent = null;
    this.editing = text != this.kept;
  });

  void saveName() {
    if (!this.mounted) return;
    final count = nameCount(this.field.text, this.widget.about.maxNameChars);
    if (!this.editing || (count?.over ?? false)) return;
    final name = oneLine(this.field.text);
    if (this.field.text != name) this.field.text = name;
    if (name == this.kept) {
      this.setState(() => this.editing = false);
      return;
    }
    if (name == this.sent) return;
    this.sent = name;
    this.setState(() => this.saved = _Saved.name);
    this.widget.dispatch(SetAboutIntent(field: NameAboutField(name: name)));
    announce(this.context, "Name saved");
  }

  void setTz(String? tz) {
    this.setState(() => this.saved = _Saved.tz);
    this.widget.dispatch(SetAboutIntent(field: TzAboutField(tz: tz)));
    announce(this.context, "Time zone saved");
  }

  /// Opens the list of zones, which sets the one picked.
  Future<void> pick() => openPage(
    this.context,
    (inDialog) => ZonePicker(
      zones: app_rs.timeZones(),
      current: this.widget.about.tz ?? this.widget.deviceZone,
      inDialog: inDialog,
      onPick: this.setTz,
    ),
  );

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final about = this.widget.about;
    final device = this.widget.deviceZone;
    final tz = about.tz;
    final count = nameCount(this.field.text, about.maxNameChars);
    final changed = [
      ?agentChanged("name", about.nameChanged),
      ?agentChanged("time zone", about.tzChanged),
    ];
    final quiet = Fonts.fontUI.copyWith(
      color: p.fgTertiary,
      fontSize: Fonts.size100,
      height: 1.35,
    );
    const inset = EdgeInsets.symmetric(horizontal: Space.s400);

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const SectionLabel("ABOUT YOU"),
        Padding(
          padding: inset,
          child: Text(
            "Your agent goes by these in every chat. You can also tell it to "
            "change them.",
            style: Fonts.fontUI.copyWith(
              color: p.fgSecondary,
              fontSize: Fonts.size200,
              height: 1.35,
            ),
          ),
        ),
        const SizedBox(height: Space.s300),
        Padding(
          padding: inset,
          child: TextField(
            controller: this.field,
            focusNode: this.focus,
            onChanged: this.edit,
            onSubmitted: (_) => this.saveName(),
            textInputAction: TextInputAction.done,
            textCapitalization: TextCapitalization.words,
            autofillHints: const [AutofillHints.name],
            autocorrect: false,
            decoration: InputDecoration(
              labelText: "Name",
              hintText: "What should your agent call you?",
              floatingLabelBehavior: FloatingLabelBehavior.always,
              errorText: (count?.over ?? false) ? count?.line : null,
              helperText: (count?.over ?? false) ? null : count?.line,
            ),
          ),
        ),
        if (this.saved == _Saved.name &&
            about.nameChanged?.by == ChangeAuthor.user)
          const Padding(
            padding: EdgeInsets.fromLTRB(Space.s400, Space.s200, Space.s400, 0),
            child: DoneNote("Name saved"),
          ),
        RadioGroup<bool>(
          groupValue: tz != null,
          onChanged: (fixed) {
            if (fixed != true) {
              this.setTz(null);
            } else if (device != null) {
              this.setTz(device);
            } else {
              unawaited(this.pick());
            }
          },
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              const ListTile(title: Text("Time zone")),
              RadioListTile.adaptive(
                value: false,
                title: Text(
                  device == null
                      ? "Same as my device"
                      : "Same as my device (${city(device)} now)",
                ),
              ),
              const RadioListTile.adaptive(
                value: true,
                title: Text("One I choose"),
              ),
            ],
          ),
        ),
        if (tz != null)
          // Under its choice's words, past the button.
          ListTile(
            contentPadding: const EdgeInsets.only(left: 72, right: Space.s400),
            title: Text(city(tz)),
            subtitle: Text(tz),
            trailing: const Icon(LxIcons.chevronRight),
            onTap: this.pick,
          ),
        if (this.saved == _Saved.tz && about.tzChanged?.by == ChangeAuthor.user)
          const Padding(
            padding: EdgeInsets.fromLTRB(Space.s400, 0, Space.s400, Space.s200),
            child: DoneNote("Time zone saved"),
          ),
        for (final line in changed)
          Padding(
            padding: const EdgeInsets.fromLTRB(
              Space.s400,
              0,
              Space.s400,
              Space.s200,
            ),
            child: Text(line, style: quiet),
          ),
      ],
    );
  }
}

/// The IANA time `zones` to pick from, by city and by name, searchable;
/// `current`, if set, first. Picking one calls `onPick` and closes it.
class ZonePicker extends StatefulWidget {
  const ZonePicker({
    super.key,
    required this.zones,
    required this.current,
    required this.inDialog,
    required this.onPick,
  });

  final List<String> zones;
  final String? current;
  final bool inDialog;
  final ValueChanged<String> onPick;

  @override
  State<ZonePicker> createState() => _ZonePickerState();
}

class _ZonePickerState extends State<ZonePicker> {
  String query = "";

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final current = this.widget.current;
    // A zone kept but missing from this device's list still shows, by name.
    final zones = [
      ?current,
      ...this.widget.zones.where((zone) => zone != current),
    ];
    final words = this.query.trim().toLowerCase();
    final shown = words.isEmpty
        ? zones
        : zones.where((zone) {
            final names = "$zone ${city(zone)}".toLowerCase();
            return names.contains(words);
          }).toList();
    return Scaffold(
      backgroundColor: this.widget.inDialog ? p.surface : p.background,
      appBar: AppBar(
        backgroundColor: this.widget.inDialog ? p.surface : p.background,
        title: const Text("Time zone"),
        automaticallyImplyLeading: false,
        leading: IconButton(
          tooltip: "Close",
          onPressed: () => Navigator.of(context).pop(),
          icon: Icon(this.widget.inDialog ? LxIcons.close : LxIcons.back),
        ),
      ),
      body: Column(
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(
              Space.s400,
              0,
              Space.s400,
              Space.s200,
            ),
            child: TextField(
              autofocus: true,
              onChanged: (query) => this.setState(() => this.query = query),
              textInputAction: TextInputAction.search,
              autocorrect: false,
              decoration: InputDecoration(
                hintText: "Search by city",
                isDense: true,
                prefixIcon: Icon(LxIcons.search, size: 18, color: p.fgTertiary),
              ),
            ),
          ),
          Expanded(
            child: shown.isEmpty
                ? Padding(
                    padding: const EdgeInsets.all(Space.s400),
                    child: Text(
                      "No time zone matches.",
                      style: TextStyle(color: p.fgSecondary),
                    ),
                  )
                : ListView.builder(
                    itemCount: shown.length,
                    itemBuilder: (context, i) {
                      final zone = shown[i];
                      return ListTile(
                        title: Text(city(zone)),
                        subtitle: Text(zone),
                        selected: zone == current,
                        trailing: zone == current
                            ? const Icon(LxIcons.check)
                            : null,
                        onTap: () {
                          this.widget.onPick(zone);
                          Navigator.of(context).pop();
                        },
                      );
                    },
                  ),
          ),
        ],
      ),
    );
  }
}
