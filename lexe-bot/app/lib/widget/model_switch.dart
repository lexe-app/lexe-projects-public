import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';
import 'package:lexe_bot/level.dart' show modelExposure;
import 'package:lexe_bot/privacy.dart' show modelChoiceUnavailable;
import 'package:lexe_bot/style.dart' show Fonts, LxPalette, Space;
import 'package:lexe_bot/widget/models.dart' show ModelChoice;
import 'package:lexe_bot/widget/pick_menu.dart'
    show PickMenu, PickRow, PickWaits;

/// The home supplies the choices. The catalog supplies their names and prices.
class ChatModelPicker extends StatelessWidget {
  const ChatModelPicker({
    super.key,
    required this.options,
    required this.models,
    required this.model,
    required this.teeOnly,
    required this.chooseTee,
    required this.switching,
    required this.onSelected,
  });

  final List<rs.ModelChoiceOption> options;
  final List<rs.ModelView> models;
  final String? model;
  final bool teeOnly;
  final bool chooseTee;
  final bool switching;
  final ValueChanged<rs.ModelChoiceOption> onSelected;

  @override
  Widget build(BuildContext context) {
    final catalog = {for (final model in this.models) model.id: model};
    final name = catalog[this.model]?.name ?? this.model ?? "Default model";
    return PickMenu(
      label: "Model",
      picked: this.chooseTee ? "Choose a TEE model" : name,
      touchTarget: true,
      waits: this.switching ? PickWaits.named : null,
      children: [
        for (final option in this.options) this.row(context, option, catalog),
      ],
    );
  }

  Widget row(
    BuildContext context,
    rs.ModelChoiceOption option,
    Map<String, rs.ModelView> catalog,
  ) {
    final reason = modelChoiceUnavailable(option, teeOnly: this.teeOnly);
    final model = catalog[option.model];
    final detail = TextStyle(
      color: LxPalette.of(context).fgSecondary,
      fontSize: Fonts.size100,
    );
    return PickRow(
      key: ValueKey(option.model),
      checked: option.model == this.model,
      touchTarget: true,
      onPick: reason == null ? () => this.onSelected(option) : null,
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: Space.s200),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: Space.s100,
          children: [
            if (model == null)
              Text(option.model)
            else
              ModelChoice(model: model),
            Text(modelExposure(option.level), style: detail),
            if (reason != null) Text(reason, style: detail),
          ],
        ),
      ),
    );
  }
}

class ModelSwitchWarning extends StatefulWidget {
  const ModelSwitchWarning({
    super.key,
    required this.name,
    required this.level,
    required this.sharedMemory,
  });

  final String name;
  final rs.PrivacyLevelView? level;
  final bool sharedMemory;

  @override
  State<ModelSwitchWarning> createState() => _ModelSwitchWarningState();
}

class _ModelSwitchWarningState extends State<ModelSwitchWarning> {
  bool suppress = false;

  @override
  Widget build(BuildContext context) {
    final navigator = Navigator.of(context);
    final route = switch (this.widget.level) {
      rs.PrivacyLevelView.tee =>
        "Your next message goes only to a model in checked secure hardware.",
      rs.PrivacyLevelView.zdr =>
        "The model’s host can read your next message outside a TEE.",
      rs.PrivacyLevelView.unchecked =>
        "Whoever runs the model can read your next message. This home "
            "connects directly without checking the route.",
      null => "We can’t tell who can read your next message on this route.",
    };
    const target = Size.square(kMinInteractiveDimension);
    return AlertDialog(
      scrollable: true,
      insetPadding: const EdgeInsets.symmetric(
        horizontal: Space.s400,
        vertical: Space.s200,
      ),
      title: Text("Switch this chat to ${this.widget.name}?"),
      content: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 400),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: Space.s300,
          children: [
            Text(route),
            const Text(
              "Your next message can include this chat’s history, attachments, "
              "summaries and tool results, including memories quoted in them.",
            ),
            if (this.widget.sharedMemory)
              const Text("It can also include new shared memory."),
            const Text("Switching back can’t undo what you send."),
            CheckboxListTile(
              contentPadding: EdgeInsets.zero,
              visualDensity: VisualDensity.standard,
              controlAffinity: ListTileControlAffinity.leading,
              title: const Text("Don’t show again"),
              value: this.suppress,
              onChanged: (value) =>
                  this.setState(() => this.suppress = value ?? false),
            ),
          ],
        ),
      ),
      actions: [
        TextButton(
          autofocus: true,
          onPressed: navigator.pop,
          style: TextButton.styleFrom(
            minimumSize: target,
            visualDensity: VisualDensity.standard,
          ),
          child: const Text("Cancel"),
        ),
        FilledButton(
          onPressed: () => navigator.pop(
            this.suppress
                ? rs.ModelChoiceWarning.confirmedAndSuppress
                : rs.ModelChoiceWarning.confirmed,
          ),
          style: FilledButton.styleFrom(
            minimumSize: target,
            visualDensity: VisualDensity.standard,
          ),
          child: const Text("Switch model"),
        ),
      ],
    );
  }
}
