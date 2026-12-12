// Files dropped on a desktop's window: what a drop target takes, and where.

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/drop.dart' show Dropped, FileDrop;

import 'drops.dart';

/// A page that takes files dropped anywhere on it, into `drops`, and says
/// while files are dragged over it.
Future<void> pumpDrop(WidgetTester tester, List<Dropped> drops) =>
    tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: Scaffold(
          body: FileDrop(
            onDrop: drops.add,
            builder: (context, dragging, child) => Stack(
              fit: StackFit.expand,
              children: [child, if (dragging) const Text("Dragging")],
            ),
            child: const ColoredBox(color: Colors.white),
          ),
        ),
      ),
    );

void main() {
  testWidgets("takes the files dropped at once, and names the folders", (
    tester,
  ) async {
    final dir = await dropFolder(tester, files: ["a.txt"], folders: ["b"]);
    final drops = <Dropped>[];
    await pumpDrop(tester, drops);

    await dragFiles(tester, find.byType(FileDrop));
    expect(find.text("Dragging"), findsOne);

    await dropFiles(tester, ["${dir.path}/a.txt", "${dir.path}/b"]);
    final (:files, :folders) = drops.single;
    expect([for (final file in files) file.name], ["a.txt"]);
    expect(folders, ["b"]);
    expect(find.text("Dragging"), findsNothing);
  }, variant: desktop);

  testWidgets("takes nothing under a dialog", (tester) async {
    final dir = await dropFolder(tester, files: ["a.txt"]);
    final drops = <Dropped>[];
    await pumpDrop(tester, drops);
    showDialog<void>(
      context: tester.element(find.byType(FileDrop)),
      builder: (_) => const AlertDialog(content: Text("Over it")),
    ).ignore();
    await tester.pumpAndSettle();

    await dragFiles(tester, find.byType(FileDrop));
    expect(find.text("Dragging"), findsNothing);
    await dropFiles(tester, ["${dir.path}/a.txt"]);
    expect(drops, isEmpty);
  }, variant: desktop);

  testWidgets("takes nothing on a phone", (tester) async {
    final drops = <Dropped>[];
    await pumpDrop(tester, drops);
    await dragFiles(tester, find.byType(FileDrop));
    expect(find.text("Dragging"), findsNothing);
  });
}
