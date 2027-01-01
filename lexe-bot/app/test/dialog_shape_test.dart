// Nothing of an alert shows outside its rounded shape, however it scrolls.

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderPhysicalShape;
import 'package:flutter_test/flutter_test.dart';

import 'accessibility_dialogs_test.dart' show alerts;
import 'dialog_room_test.dart' show scrollTo, scroller;
import 'dialog_words_test.dart' show everywhere, show;

void main() {
  for (final (name, _, _) in alerts) {
    everywhere("$name draws nothing outside its shape", (
      tester,
      screen,
      scale,
    ) async {
      await show(tester, name, screen, scale);
      tester.takeException();
      for (final end in [false, true]) {
        await scrollTo(tester, end: end);
        final shape = tester.renderObject<RenderPhysicalShape>(
          find
              .ancestor(
                of: scroller.first,
                matching: find.byType(PhysicalShape),
              )
              .first,
        );
        expect(shape.clipBehavior, isNot(Clip.none));
        final path = shape.clipper!.getClip(shape.size);
        final box = Offset.zero & shape.size;
        for (final corner in [
          box.topLeft + const Offset(2, 2),
          box.topRight + const Offset(-2, 2),
          box.bottomLeft + const Offset(2, -2),
          box.bottomRight + const Offset(-2, -2),
        ]) {
          expect(path.contains(corner), isFalse);
        }
        expect(path.contains(box.center), isTrue);
      }
    });
  }
}
