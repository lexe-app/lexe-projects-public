// What the user set about themselves, in Settings: the name and the time
// zone that every home's agent goes by, and the page that picks a zone's
// country or place.

import 'dart:async' show unawaited;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AboutView,
        ChangeAuthor,
        CountryView,
        Intent,
        NameAboutField,
        OneCountryZones,
        PlaceView,
        SetAboutIntent,
        SeveralCountryZones,
        TzAboutField,
        countries,
        zoneView;
import 'package:flutter/material.dart' hide Intent;
import 'package:lexe_bot/about.dart'
    show agentChanged, city, nameCount, oneLine, zoneClock;
import 'package:lexe_bot/style.dart'
    show Fonts, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/components.dart'
    show
        Description,
        DoneNote,
        InCard,
        OptionList,
        PartHeading,
        SectionLabel,
        announce,
        openPage,
        seconds;

/// What the user saved last in [AboutYou].
enum _Saved { name, tz }

/// Every country, by name, with its time zones, as the core lists them.
final List<CountryView> _countries = countries();

/// The groups of entries a [ZonePicker] lists: their names, under their
/// headings, if any.
typedef PickerGroups = List<({String? heading, List<String> names})>;

/// The fields shown by an about-you editor.
enum AboutFields {
  /// Name and time zone.
  both,

  /// Name only.
  name,

  /// Time zone only.
  timeZone,
}

/// What the user set about themselves, under its title: a name, saved as the
/// user leaves its field or presses Done, and a time zone, picked by country,
/// then, where its clocks differ, by place, and saved as it is picked.
/// `deviceZone` is this device's, which the agent goes by while none is set.
class AboutYou extends StatefulWidget {
  const AboutYou({
    super.key,
    required this.about,
    required this.dispatch,
    required this.deviceZone,
    this.reveal = false,
    this.fields = AboutFields.both,
  });

  final AboutView about;
  final ValueChanged<Intent> dispatch;
  final String? deviceZone;

  /// Scrolls into view once built, as Settings opened at it.
  final bool reveal;

  /// Which fields appear when a Settings row opens the editor.
  final AboutFields fields;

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

  /// The country picked, while none of its places is.
  CountryView? picked;

  /// The place picked last, which its zone alone may not tell: Texas.
  PlaceView? place;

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
    this.setState(() {
      this.picked = null;
      this.saved = _Saved.tz;
    });
    this.widget.dispatch(SetAboutIntent(field: TzAboutField(tz: tz)));
    announce(this.context, "Time zone saved");
  }

  /// Sets the zone of the country `name` if it has one, else waits for its
  /// place.
  void pickCountry(String name) {
    final country = _countries.where((c) => c.name == name).firstOrNull;
    if (country == null) return;
    this.place = null;
    switch (country.zones) {
      case OneCountryZones(:final zone):
        this.setTz(zone);
      case SeveralCountryZones():
        this.setState(() {
          this.picked = country;
          this.saved = null;
        });
    }
  }

  /// Sets the zone of the place `name` of `zones`.
  void pickPlace(SeveralCountryZones zones, String name) {
    final places = [...zones.common, ...zones.places];
    final chosen = places.where((place) => place.name == name).firstOrNull;
    if (chosen == null) return;
    this.place = chosen;
    this.setTz(chosen.zone);
  }

  /// Opens the page that picks one of `groups`' entries.
  Future<void> pick({
    required String title,
    required PickerGroups groups,
    required String? selected,
    required String hint,
    required ValueChanged<String> onPick,
  }) => openPage(
    this.context,
    (inDialog) => ZonePicker(
      title: title,
      groups: groups,
      selected: selected,
      hint: hint,
      inDialog: inDialog,
      onPick: onPick,
    ),
  );

  /// Opens the page of countries, `selected` first if it is none of them.
  Future<void> openCountries(String? selected) => this.pick(
    title: "Country",
    groups: [
      (heading: null, names: [for (final c in _countries) c.name]),
    ],
    selected: selected,
    hint: "Search countries",
    onPick: this.pickCountry,
  );

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final about = this.widget.about;
    final device = this.widget.deviceZone;
    final tz = about.tz;
    final chosen = tz != null || this.picked != null;
    final count = nameCount(this.field.text, about.maxNameChars);
    final name = this.widget.fields != AboutFields.timeZone;
    final timeZone = this.widget.fields != AboutFields.name;
    final changed = [
      if (name) ?agentChanged("name", about.nameChanged),
      if (timeZone) ?agentChanged("time zone", about.tzChanged),
    ];
    final quiet = Fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size100,
      height: 1.35,
    );
    final inCard = InCard.of(context);
    final inset = InCard.margin(
      context,
      const EdgeInsets.symmetric(horizontal: Space.s400),
    );

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        // A card has the title over this.
        if (!inCard && name && timeZone) const PartHeading("About you"),
        Padding(
          padding: inset.copyWith(top: inCard ? 0 : Space.s100),
          child: const Description(
            "Your agent uses this name and time zone in every chat. You can "
            "also tell your agent to change the name or time zone.",
            intro: true,
          ),
        ),
        SizedBox(height: inCard ? Space.s400 : Space.s300),
        if (name) ...[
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
            Padding(
              padding: inset.copyWith(top: Space.s200),
              child: const DoneNote("Name saved"),
            ),
        ],
        if (timeZone) ...[
          if (name) ...[
            SizedBox(height: inCard ? Space.s500 : Space.s300),
            const PartHeading("Time zone"),
          ],
          OptionList(
            options: [
              (
                false,
                device == null
                    ? "Same as my device"
                    : "Same as my device (${city(device)} now)",
              ),
              (true, "A time zone I choose"),
            ],
            value: chosen,
            onPick: (fixed) {
              if (!fixed) {
                this.setTz(null);
              } else if (device != null) {
                this.setTz(device);
              } else {
                unawaited(this.openCountries(null));
              }
            },
          ),
          if (chosen)
            Padding(
              padding: inCard
                  ? const EdgeInsets.only(top: Space.s400)
                  : const EdgeInsets.fromLTRB(
                      Space.s400,
                      Space.s100,
                      Space.s400,
                      Space.s300,
                    ),
              child: this.zone(tz, quiet),
            ),
          if (this.saved == _Saved.tz &&
              about.tzChanged?.by == ChangeAuthor.user)
            Padding(
              padding: inCard
                  ? const EdgeInsets.only(top: Space.s200)
                  : const EdgeInsets.fromLTRB(
                      Space.s400,
                      0,
                      Space.s400,
                      Space.s200,
                    ),
              child: const DoneNote("Time zone saved"),
            ),
        ],
        for (final line in changed)
          Padding(
            padding: inCard
                ? const EdgeInsets.only(top: Space.s200)
                : const EdgeInsets.fromLTRB(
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

  /// The fields that pick `tz`: its country, and its place where the
  /// country's clocks differ, side by side where they fit; and under them,
  /// in `style`, what its clock says.
  Widget zone(String? tz, TextStyle style) {
    final view = tz == null ? null : zoneView(zone: tz);
    final country =
        this.picked ??
        _countries.where((c) => c.code == view?.country).firstOrNull;
    final several = switch (country?.zones) {
      final SeveralCountryZones zones => zones,
      _ => null,
    };
    // The place shown: none while the country's is unanswered.
    final shown = switch ((this.picked, view, this.place)) {
      (null, _?, final place?) when place.zone == tz => place.name,
      (null, final view?, _) => view.place,
      _ => null,
    };

    // A zone of no country shows as it is.
    final countryField = PickerField(
      label: "Country",
      value: country?.name ?? tz,
      onTap: () => this.openCountries(country?.name ?? tz),
    );
    final placeField = several == null
        ? null
        : PickerField(
            label: several.label,
            value: shown,
            onTap: () => this.pick(
              title: several.label,
              groups: several.common.isEmpty
                  ? [(heading: null, names: _names(several.places))]
                  : [
                      (heading: "By time zone", names: _names(several.common)),
                      (heading: "By state", names: _names(several.places)),
                    ],
              selected: shown,
              hint: "Search",
              onPick: (name) => this.pickPlace(several, name),
            ),
          );

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        LayoutBuilder(
          builder: (context, constraints) => constraints.maxWidth < 400
              ? Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    countryField,
                    if (placeField != null) ...[
                      const SizedBox(height: Space.s300),
                      placeField,
                    ],
                  ],
                )
              : Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Expanded(child: countryField),
                    const SizedBox(width: Space.s300),
                    Expanded(child: placeField ?? const SizedBox.shrink()),
                  ],
                ),
        ),
        if (tz != null && this.picked == null)
          ListenableBuilder(
            listenable: seconds,
            builder: (context, _) {
              final clock = zoneClock(view?.name ?? tz, tz, DateTime.now());
              if (clock == null) return const SizedBox.shrink();
              return Padding(
                padding: const EdgeInsets.only(top: Space.s200),
                child: Text(clock, style: style),
              );
            },
          ),
      ],
    );
  }
}

List<String> _names(List<PlaceView> places) => [
  for (final place in places) place.name,
];

/// A field that shows `value` under `label`, or "Choose one" while there is
/// none, and opens a picker on a tap.
class PickerField extends StatefulWidget {
  const PickerField({
    super.key,
    required this.label,
    required this.value,
    required this.onTap,
  });

  final String label;
  final String? value;
  final VoidCallback onTap;

  @override
  State<PickerField> createState() => _PickerFieldState();
}

class _PickerFieldState extends State<PickerField> {
  bool hovering = false;
  bool focused = false;

  @override
  Widget build(BuildContext context) {
    final value = this.widget.value;
    return Semantics(
      button: true,
      child: InkWell(
        onTap: this.widget.onTap,
        onHover: (hovering) => this.setState(() => this.hovering = hovering),
        onFocusChange: (focused) => this.setState(() => this.focused = focused),
        borderRadius: BorderRadius.circular(LxRadius.r300),
        // The field shows hover and focus itself, and its fill would hide
        // the ink.
        hoverColor: Colors.transparent,
        focusColor: Colors.transparent,
        child: InputDecorator(
          isEmpty: value == null,
          isHovering: this.hovering,
          isFocused: this.focused,
          decoration: InputDecoration(
            labelText: this.widget.label,
            hintText: value == null ? "Choose one" : null,
            floatingLabelBehavior: FloatingLabelBehavior.always,
            suffixIcon: const Icon(LxIcons.chevronDown),
          ),
          // As a text field's text.
          child: Text(
            value ?? "",
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: Theme.of(context).textTheme.bodyLarge,
          ),
        ),
      ),
    );
  }
}

/// A page that picks one of `groups`' entries, by name, searchable;
/// `selected`, if no group has it, first. Picking one calls `onPick` and
/// closes it.
class ZonePicker extends StatefulWidget {
  const ZonePicker({
    super.key,
    required this.title,
    required this.groups,
    required this.selected,
    required this.hint,
    required this.inDialog,
    required this.onPick,
  });

  final String title;
  final PickerGroups groups;
  final String? selected;

  /// What the search field says while empty: "Search countries".
  final String hint;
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
    final selected = this.widget.selected;
    final listed = this.widget.groups.any(
      (group) => group.names.contains(selected),
    );
    final words = this.query.trim().toLowerCase();
    bool shows(String name) => name.toLowerCase().contains(words);
    // Each row: a group's heading, or an entry's name.
    final rows = <({String? heading, String? name})>[
      if (selected != null && !listed && shows(selected))
        (heading: null, name: selected),
      for (final group in this.widget.groups)
        if (group.names.where(shows).toList() case final names
            when names.isNotEmpty) ...[
          if (group.heading case final heading?) (heading: heading, name: null),
          for (final name in names) (heading: null, name: name),
        ],
    ];
    return Scaffold(
      backgroundColor: this.widget.inDialog ? p.surface : p.background,
      appBar: AppBar(
        backgroundColor: this.widget.inDialog ? p.surface : p.background,
        title: Text(this.widget.title),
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
                hintText: this.widget.hint,
                isDense: true,
                prefixIcon: Icon(LxIcons.search, size: 18, color: p.fgTertiary),
              ),
            ),
          ),
          Expanded(
            child: rows.isEmpty
                ? Padding(
                    padding: const EdgeInsets.all(Space.s400),
                    child: Text(
                      "Nothing matches.",
                      style: TextStyle(color: p.fgSecondary),
                    ),
                  )
                : ListView.builder(
                    itemCount: rows.length,
                    itemBuilder: (context, i) {
                      final (:heading, :name) = rows[i];
                      if (name == null) return SectionLabel(heading!);
                      return ListTile(
                        title: Text(name),
                        selected: name == selected,
                        trailing: name == selected
                            ? const Icon(LxIcons.check)
                            : null,
                        onTap: () {
                          this.widget.onPick(name);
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
