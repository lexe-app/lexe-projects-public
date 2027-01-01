// Lexe's design system, from the Lexe app's `style.dart`: its greys, spacing,
// radii, type and icons, with a dark theme beside its light one.

import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show SystemUiOverlayStyle;
import 'package:material_symbols_icons/symbols.dart';

/// Lexe's colors. Widgets take theirs from [LxPalette], which picks these for
/// light or dark.
final class LxColors {
  LxColors._();

  static const Color grey0 = Color(0xff000000);
  static const Color grey50 = Color(0xff050607);
  static const Color grey75 = Color(0xff090b0c);
  static const Color grey100 = Color(0xff0d1011);
  static const Color grey125 = Color(0xff111415);
  static const Color grey150 = Color(0xff141819);
  static const Color grey175 = Color(0xff181c1e);
  static const Color grey200 = Color(0xff1c2123);
  static const Color grey225 = Color(0xff212628);
  static const Color grey250 = Color(0xff262b2e);
  static const Color grey275 = Color(0xff2b3134);
  static const Color grey300 = Color(0xff31383b);
  static const Color grey325 = Color(0xff373f42);
  static const Color grey350 = Color(0xff3e464a);
  static const Color grey400 = Color(0xff4c565a);
  static const Color grey450 = Color(0xff5c676c);
  static const Color grey500 = Color(0xff6c797f);
  static const Color grey550 = Color(0xff7d8c92);
  static const Color grey600 = Color(0xff8e9ea5);
  static const Color grey650 = Color(0xff9eb0b8);
  static const Color grey700 = Color(0xffaec2ca);
  static const Color grey750 = Color(0xffc0d1d8);
  static const Color grey800 = Color(0xffd3dee3);
  static const Color grey825 = Color(0xffdbe4e8);
  static const Color grey850 = Color(0xffe3eaed);
  static const Color grey875 = Color(0xffe9eff1);
  static const Color grey900 = Color(0xffeff3f5);
  static const Color grey925 = Color(0xfff4f7f8);
  static const Color grey950 = Color(0xfff9fafb);
  static const Color grey1000 = Color(0xffffffff);

  /// hsl(158deg 80% 40%)
  static const Color moneyGoUp = Color(0xff14b87d);

  static const Color errorText = Color(0xffb82a14);

  /// hsl(257deg 95% 68%)
  static const Color linkText = Color(0xff8d60fb);

  /// hsl(198deg 35% 34%): an off-grey with the greys' cyan cast, the web's
  /// `--lx-accent`, for links and marks.
  static const Color accent = Color(0xff386375);

  /// hsl(8deg 80% 60%)
  static const Color warningText = Color(0xffeb5d47);

  static const Color clearB0 = Color(0x00000000);
  static const Color clearB200 = Color(0x33000000);
  static const Color clearB300 = Color(0x4c000000);
  static const Color clearB500 = Color(0x7f000000);
}

/// The colors of a theme, by role.
@immutable
final class LxPalette extends ThemeExtension<LxPalette> {
  const LxPalette({
    required this.background,
    required this.sidebar,
    required this.surface,
    required this.sunken,
    required this.userBubble,
    required this.foreground,
    required this.fgSecondary,
    required this.fgTertiary,
    required this.optionChosen,
    required this.option,
    required this.optionHover,
    required this.fgOption,
    required this.optionLine,
    required this.border,
    required this.link,
    required this.error,
    required this.success,
    required this.warning,
    required this.fgWarning,
    required this.notice,
  });

  /// The chat's and the pages' background.
  final Color background;

  /// The chats' sidebar, and the list of chats on a phone.
  final Color sidebar;

  /// Cards, dialogs and the composer.
  final Color surface;

  /// Code blocks, inline code and tool output.
  final Color sunken;

  final Color userBubble;
  final Color foreground;

  /// Secondary text, including captions and placeholders, and icons that
  /// carry an action or state on their own.
  final Color fgSecondary;

  /// Decorative marks and disabled controls. Use [fgSecondary] or
  /// [foreground] for text a person reads.
  final Color fgTertiary;

  /// A setting's options, the web's `--option-*`: the chosen one's fill,
  /// which contrasts most with the words; the others' fill, at rest and
  /// under a pointer or a press; the others' words; and the line between two
  /// options. The chosen fill is the lightest in the light theme and the
  /// darkest in the dark one.
  final Color optionChosen;
  final Color option;
  final Color optionHover;
  final Color fgOption;
  final Color optionLine;

  final Color border;
  final Color link;
  final Color error;
  final Color success;
  final Color warning;

  /// Warning text on the page or a surface, matching the web's `--warn-text`.
  final Color fgWarning;

  /// A note to read before answering, as an approval's: lavender, apart
  /// from the warning's amber and an error's red, as the web's `--notice`.
  final Color notice;

  static const LxPalette light = LxPalette(
    background: LxColors.grey950,
    sidebar: LxColors.grey900,
    surface: LxColors.grey1000,
    sunken: LxColors.grey900,
    userBubble: LxColors.grey875,
    foreground: LxColors.grey200,
    fgSecondary: LxColors.grey450,
    fgTertiary: LxColors.grey650,
    optionChosen: LxColors.grey1000,
    option: LxColors.grey875,
    optionHover: LxColors.grey900,
    fgOption: LxColors.grey400,
    // The web's, 10% black over white: [border] hardly shows on [option].
    optionLine: Color(0xffe6e6e6),
    border: LxColors.grey850,
    link: LxColors.accent,
    error: LxColors.errorText,
    success: LxColors.moneyGoUp,
    warning: Color(0xffd9771e),
    fgWarning: Color(0xff8a4b00),
    notice: LxColors.linkText,
  );

  static const LxPalette dark = LxPalette(
    background: LxColors.grey125,
    sidebar: LxColors.grey100,
    surface: LxColors.grey175,
    sunken: LxColors.grey75,
    userBubble: LxColors.grey250,
    foreground: LxColors.grey900,
    fgSecondary: LxColors.grey650,
    fgTertiary: LxColors.grey450,
    optionChosen: LxColors.grey100,
    option: LxColors.grey175,
    optionHover: LxColors.grey150,
    fgOption: LxColors.grey700,
    optionLine: LxColors.grey275,
    border: LxColors.grey275,
    // The web's dark `--accent`: 40% of the accent, in oklab, over white.
    link: Color(0xffacbec6),
    error: LxColors.warningText,
    success: LxColors.moneyGoUp,
    warning: Color(0xfff0a35e),
    fgWarning: Color(0xfff5c26b),
    notice: Color(0xffa98bfc),
  );

  static LxPalette of(BuildContext context) =>
      Theme.of(context).extension<LxPalette>()!;

  @override
  LxPalette copyWith() => this;

  @override
  LxPalette lerp(LxPalette? other, double t) {
    if (other == null) return this;
    Color c(Color a, Color b) => Color.lerp(a, b, t)!;
    return LxPalette(
      background: c(this.background, other.background),
      sidebar: c(this.sidebar, other.sidebar),
      surface: c(this.surface, other.surface),
      sunken: c(this.sunken, other.sunken),
      userBubble: c(this.userBubble, other.userBubble),
      foreground: c(this.foreground, other.foreground),
      fgSecondary: c(this.fgSecondary, other.fgSecondary),
      fgTertiary: c(this.fgTertiary, other.fgTertiary),
      optionChosen: c(this.optionChosen, other.optionChosen),
      option: c(this.option, other.option),
      optionHover: c(this.optionHover, other.optionHover),
      fgOption: c(this.fgOption, other.fgOption),
      optionLine: c(this.optionLine, other.optionLine),
      border: c(this.border, other.border),
      link: c(this.link, other.link),
      error: c(this.error, other.error),
      success: c(this.success, other.success),
      warning: c(this.warning, other.warning),
      fgWarning: c(this.fgWarning, other.fgWarning),
      notice: c(this.notice, other.notice),
    );
  }
}

/// The colours of code's tokens, the web's, each at least 4.5:1 against
/// [LxPalette.sunken].
@immutable
final class LxCodeColors {
  const LxCodeColors({
    required this.keyword,
    required this.string,
    required this.number,
    required this.title,
    required this.name,
    required this.comment,
    required this.meta,
  });

  static const LxCodeColors light = LxCodeColors(
    keyword: Color(0xff6a48bc),
    string: Color(0xff0b7a52),
    number: Color(0xff8a4b00),
    title: Color(0xff386375),
    name: LxColors.errorText,
    comment: LxColors.grey450,
    meta: LxColors.grey350,
  );

  static const LxCodeColors dark = LxCodeColors(
    keyword: Color(0xffaf90fc),
    string: Color(0xff4fd6a3),
    number: Color(0xfff5c26b),
    title: Color(0xffacbec6),
    name: Color(0xffff8e7c),
    comment: LxColors.grey600,
    meta: Color(0xffb6cad2),
  );

  static LxCodeColors of(BuildContext context) =>
      Theme.of(context).brightness == Brightness.dark ? dark : light;

  final Color keyword;
  final Color string;
  final Color number;
  final Color title;
  final Color name;
  final Color comment;
  final Color meta;
}

final class Space {
  Space._();

  /// 4 px
  static const double s100 = 4.0;

  /// 8 px
  static const double s200 = 8.0;

  /// 12 px
  static const double s300 = 12.0;

  /// 16 px
  static const double s400 = 16.0;

  /// 20 px
  static const double s450 = 20.0;

  /// 24 px
  static const double s500 = 24.0;

  /// 32 px
  static const double s600 = 32.0;

  /// 40 px
  static const double s650 = 40.0;

  /// 48 px
  static const double s700 = 48.0;

  /// 64 px
  static const double s800 = 64.0;

  /// 96 px
  static const double s900 = 96.0;

  /// The height of a full-size button.
  static const double buttonHeight = 52.0;

  /// The widest a form or a chat's column of messages gets.
  static const double readableWidth = 760.0;
}

final class LxRadius {
  LxRadius._();

  /// 6 px
  static const double r200 = 6.0;

  /// 14 px
  static const double r300 = 14.0;

  /// 30 px
  static const double r400 = 30.0;
}

/// The app's type: its sizes, and the weights and styles that a
/// theme draws them in.
@immutable
final class Fonts {
  const Fonts._({
    required this._normal,
    required this._medium,
    required this._semiBold,
    required this._bold,
    required this.iconWeight,
    required this.iconOpticalSize,
  });

  /// The usual weights, 400 to 700, for every platform but macOS.
  static const Fonts _plain = Fonts._(
    normal: 400,
    medium: 500,
    semiBold: 600,
    bold: 700,
    iconWeight: 500,
    iconOpticalSize: 24,
  );

  /// macOS smooths an app's text, which thickens it, and light text on dark
  /// more so. These numbers come out there with as much ink as [_plain]'s do
  /// in the web client, which turns the smoothing off.
  ///
  /// The icons are a font too, and come out with strokes of about 1.5 px at
  /// 20 px, near the web's.
  static const Fonts _macLight = Fonts._(
    normal: 335,
    medium: 418,
    semiBold: 515,
    bold: 613,
    iconWeight: 350,
    iconOpticalSize: 20,
  );
  static const Fonts _macDark = Fonts._(
    normal: 280,
    medium: 356,
    semiBold: 444,
    bold: 541,
    iconWeight: 300,
    iconOpticalSize: 20,
  );

  /// Whether the platform thickens text, as only macOS does.
  static bool get thickened => defaultTargetPlatform == TargetPlatform.macOS;

  /// The type for a theme of this brightness. A widget asks
  /// [FontsOf.fonts] instead, which finds its theme.
  static Fonts of(Brightness brightness) => !thickened
      ? _plain
      : brightness == Brightness.light
      ? _macLight
      : _macDark;

  final int _normal;
  final int _medium;
  final int _semiBold;
  final int _bold;

  /// The icons' weight, and the size their drawing is made for.
  final double iconWeight;
  final double iconOpticalSize;

  /// Send's icon, heavier than the others.
  double get sendIconWeight => this.iconWeight * 1.2;

  FontVariation get weightNormal => _weight(this._normal);
  FontVariation get weightMedium => _weight(this._medium);
  FontVariation get weightSemiBold => _weight(this._semiBold);
  FontVariation get weightBold => _weight(this._bold);
  static FontVariation _weight(int value) =>
      FontVariation("wght", value.toDouble());

  /// 12 px
  static const double size100 = 12.0;

  /// 14 px
  static const double size200 = 14.0;

  /// 15 px: messages.
  static const double size250 = 15.0;

  /// 16 px
  static const double size300 = 16.0;

  /// 18 px
  static const double size400 = 18.0;

  /// 20 px
  static const double size500 = 20.0;

  /// 24 px
  static const double size600 = 24.0;

  /// 30 px
  static const double size700 = 30.0;

  /// 36 px
  static const double size800 = 36.0;

  static const FontVariation italic = FontVariation("ital", 10);

  /// Fixed-width digits, for numbers in columns and codes.
  static const FontFeature featTabularNumbers = FontFeature.tabularFigures();

  static const String inter = "Inter V";

  /// Code, tool calls and their output. Each platform's own monospace font.
  static TextStyle get fontMono => TextStyle(
    fontFamily: _monoFamily,
    fontFamilyFallback: const ["Menlo", "Consolas", "monospace"],
    fontSize: size200 - 0.5,
    height: 1.45,
  );

  static String get _monoFamily => switch (defaultTargetPlatform) {
    TargetPlatform.iOS || TargetPlatform.macOS => "Menlo",
    TargetPlatform.windows => "Consolas",
    _ => "monospace",
  };

  TextStyle get fontUI => TextStyle(
    fontFamily: inter,
    fontSize: size300,
    height: 1.25,
    fontVariations: [this.weightNormal],
  );

  TextStyle get fontBody => TextStyle(
    fontFamily: inter,
    fontSize: size250,
    height: 1.55,
    letterSpacing: -0.1,
    fontVariations: [this.weightNormal],
  );

  TextStyle get fontButton => TextStyle(
    fontFamily: inter,
    fontSize: size300,
    height: 1.0,
    fontVariations: [this.weightMedium],
  );

  TextStyle get fontHeadline => TextStyle(
    fontFamily: inter,
    fontSize: size700,
    height: 1.15,
    letterSpacing: -0.6,
    fontVariations: [this.weightMedium],
  );

  TextStyle get fontLogo => TextStyle(
    fontFamily: "Hubot Sans",
    fontSize: size500,
    height: 1.0,
    letterSpacing: -0.4,
    fontVariations: [this.weightBold, italic],
  );
}

extension FontsOf on BuildContext {
  /// The type for the theme here, which follows the theme as it changes.
  Fonts get fonts => Fonts.of(Theme.of(this).brightness);
}

/// Every icon the app uses: Material Symbols, rounded, as in the Lexe app.
final class LxIcons {
  LxIcons._();

  static const IconData add = Symbols.add_rounded;
  static const IconData agent = Symbols.smart_toy_rounded;
  static const IconData approve = Symbols.check_rounded;
  static const IconData arrowDown = Symbols.arrow_downward_rounded;
  static const IconData arrowRight = Symbols.arrow_forward_rounded;
  static const IconData attach = Symbols.attach_file_rounded;

  /// A chevron on Apple's platforms, an arrow elsewhere, as each platform's
  /// own back buttons are.
  static IconData get back => switch (defaultTargetPlatform) {
    TargetPlatform.iOS ||
    TargetPlatform.macOS => Symbols.arrow_back_ios_new_rounded,
    _ => Symbols.arrow_back_rounded,
  };
  static const IconData calendar = Symbols.calendar_month_rounded;
  static const IconData card = Symbols.credit_card_rounded;
  static const IconData check = Symbols.check_rounded;
  static const IconData chevronDown = Symbols.expand_more_rounded;
  static const IconData chevronUp = Symbols.expand_less_rounded;
  static const IconData chevronLeft = Symbols.chevron_left_rounded;
  static const IconData chevronRight = Symbols.chevron_right_rounded;
  static const IconData close = Symbols.close_rounded;
  static const IconData cloud = Symbols.cloud_rounded;
  static const IconData copy = Symbols.content_copy_rounded;
  static const IconData credits = Symbols.toll_rounded;
  static const IconData delete = Symbols.delete_rounded;
  static const IconData deny = Symbols.block_rounded;
  static const IconData done = Symbols.check_circle_rounded;
  static const IconData download = Symbols.download_rounded;
  static const IconData edit = Symbols.edit_rounded;
  static const IconData effect = Symbols.bolt_rounded;
  static const IconData error = Symbols.error_rounded;
  static const IconData feedback = Symbols.feedback_rounded;
  static const IconData file = Symbols.description_rounded;
  static const IconData files = Symbols.folder_open_rounded;
  static const IconData folder = Symbols.folder_rounded;
  static const IconData image = Symbols.image_rounded;
  static const IconData fork = Symbols.call_split_rounded;
  static const IconData home = Symbols.home_rounded;
  static const IconData key = Symbols.key_rounded;
  static const IconData keyboard = Symbols.keyboard_rounded;
  static const IconData laptop = Symbols.laptop_mac_rounded;
  static const IconData link = Symbols.link_rounded;
  static const IconData lock = Symbols.lock_rounded;
  static const IconData lockOpen = Symbols.lock_open_right_rounded;
  static const IconData logout = Symbols.logout_rounded;
  static const IconData mail = Symbols.mail_rounded;
  static const IconData memory = Symbols.bookmark_rounded;
  static const IconData menu = Symbols.menu_rounded;
  static const IconData monitor = Symbols.monitor_rounded;
  static const IconData more = Symbols.more_horiz_rounded;
  static const IconData newFolder = Symbols.create_new_folder_rounded;
  static const IconData newChat = Symbols.edit_square_rounded;
  static const IconData offline = Symbols.cloud_off_rounded;
  static const IconData routines = Symbols.event_repeat_rounded;
  static const IconData openElsewhere = Symbols.select_window_rounded;

  /// A window with a panel at its right.
  static const IconData panel = Symbols.dock_to_left_rounded;
  static const IconData pending = Symbols.schedule_rounded;
  static const IconData person = Symbols.person_rounded;
  static const IconData plug = Symbols.power_rounded;
  static const IconData pointer = Symbols.arrow_selector_tool_rounded;
  static const IconData putBack = Symbols.restore_from_trash_rounded;
  static const IconData reasoning = Symbols.lightbulb_rounded;
  static const IconData regenerate = Symbols.refresh_rounded;
  static const IconData report = Symbols.flag_rounded;
  static const IconData rewind = Symbols.undo_rounded;
  static const IconData run = Symbols.play_arrow_rounded;
  static const IconData search = Symbols.search_rounded;
  static const IconData send = Symbols.arrow_upward_rounded;
  static const IconData settings = Symbols.settings_rounded;

  /// Apple's share icon on its platforms, Android's elsewhere.
  static IconData get share => switch (defaultTargetPlatform) {
    TargetPlatform.iOS || TargetPlatform.macOS => Symbols.ios_share_rounded,
    _ => Symbols.share_rounded,
  };
  static const IconData shield = Symbols.verified_user_rounded;
  static const IconData stop = Symbols.stop_rounded;
  static const IconData summary = Symbols.compress_rounded;
  static const IconData terminal = Symbols.terminal_rounded;
  static const IconData tool = Symbols.build_rounded;
  static const IconData update = Symbols.upgrade_rounded;
  static const IconData upload = Symbols.upload_rounded;
  static const IconData visibility = Symbols.visibility_rounded;
  static const IconData visibilityOff = Symbols.visibility_off_rounded;
  static const IconData wallet = Symbols.account_balance_wallet_rounded;
  static const IconData warning = Symbols.warning_rounded;
  static const IconData wrap = Symbols.wrap_text_rounded;
}

/// Screen widths at which the layout changes.
final class LxBreakpoints {
  LxBreakpoints._();

  /// The widest a single page's content grows, as in the Lexe app.
  static const double mobile = 500.0;

  /// From here on, the chats sit in a sidebar beside the open chat.
  static const double wide = 760.0;

  /// From here on, a chat's tabs sit in a panel beside the chat.
  static const double beside = 1100.0;
}

/// The app's themes.
final class LxTheme {
  LxTheme._();

  static ThemeData light() => _build(LxPalette.light, Brightness.light);

  static ThemeData dark() => _build(LxPalette.dark, Brightness.dark);

  /// Material's text styles ask for 400 and 500. These give them the weights
  /// in `fonts` instead.
  static TextTheme _weights(Fonts fonts) {
    final normal = TextStyle(fontWeight: FontWeight(fonts._normal));
    final medium = TextStyle(fontWeight: FontWeight(fonts._medium));
    return TextTheme(
      displayLarge: normal,
      displayMedium: normal,
      displaySmall: normal,
      headlineLarge: normal,
      headlineMedium: normal,
      headlineSmall: normal,
      titleLarge: normal,
      titleMedium: medium,
      titleSmall: medium,
      bodyLarge: normal,
      bodyMedium: normal,
      bodySmall: normal,
      labelLarge: medium,
      labelMedium: medium,
      labelSmall: medium,
    );
  }

  static ThemeData _build(LxPalette p, Brightness brightness) {
    final isLight = brightness == Brightness.light;
    final fonts = Fonts.of(brightness);
    final colorScheme = ColorScheme(
      brightness: brightness,
      primary: p.foreground,
      onPrimary: p.background,
      secondary: p.fgSecondary,
      onSecondary: p.background,
      error: p.error,
      onError: p.background,
      surface: p.surface,
      onSurface: p.foreground,
      onSurfaceVariant: p.fgSecondary,
      surfaceContainerLowest: p.background,
      surfaceContainerLow: p.surface,
      surfaceContainer: p.surface,
      surfaceContainerHigh: p.surface,
      surfaceContainerHighest: p.userBubble,
      outline: p.border,
      outlineVariant: p.border,
      inverseSurface: p.foreground,
      onInverseSurface: p.background,
      surfaceTint: LxColors.clearB0,
      shadow: LxColors.grey0,
      scrim: LxColors.clearB500,
    );

    final typography = Typography.material2021(
      platform: defaultTargetPlatform,
      colorScheme: colorScheme,
    );
    final textTheme = (isLight ? typography.black : typography.white)
        .apply(
          fontFamily: Fonts.inter,
          displayColor: p.foreground,
          bodyColor: p.foreground,
        )
        .merge(_weights(fonts));

    final base = ThemeData.from(
      colorScheme: colorScheme,
      useMaterial3: true,
      textTheme: textTheme,
    );

    final overlay = isLight
        ? SystemUiOverlayStyle.dark.copyWith(
            statusBarColor: LxColors.clearB0,
            systemNavigationBarColor: p.background,
          )
        : SystemUiOverlayStyle.light.copyWith(
            statusBarColor: LxColors.clearB0,
            systemNavigationBarColor: p.background,
          );

    final buttonShape = RoundedRectangleBorder(
      borderRadius: BorderRadius.circular(LxRadius.r300),
    );

    return base.copyWith(
      extensions: [p],
      scaffoldBackgroundColor: p.background,
      canvasColor: p.background,
      dividerColor: p.border,
      splashFactory: InkSparkle.splashFactory,
      textSelectionTheme: TextSelectionThemeData(
        cursorColor: p.foreground,
        selectionColor: p.link.withValues(alpha: 0.28),
        selectionHandleColor: p.link,
      ),
      iconTheme: IconThemeData(
        color: p.foreground,
        size: 22.0,
        weight: fonts.iconWeight,
        opticalSize: fonts.iconOpticalSize,
      ),
      appBarTheme: AppBarTheme(
        backgroundColor: p.background,
        foregroundColor: p.foreground,
        surfaceTintColor: LxColors.clearB0,
        elevation: 0.0,
        scrolledUnderElevation: 0.0,
        systemOverlayStyle: overlay,
        titleTextStyle: fonts.fontUI.copyWith(
          color: p.foreground,
          fontSize: Fonts.size400,
          fontVariations: [fonts.weightSemiBold],
        ),
      ),
      dividerTheme: DividerThemeData(color: p.border, thickness: 1, space: 1),
      filledButtonTheme: FilledButtonThemeData(
        style: FilledButton.styleFrom(
          foregroundColor: p.background,
          backgroundColor: p.foreground,
          disabledForegroundColor: p.fgSecondary,
          disabledBackgroundColor: p.border,
          minimumSize: const Size(64, Space.buttonHeight),
          padding: const EdgeInsets.symmetric(horizontal: Space.s500),
          textStyle: fonts.fontButton,
          shape: buttonShape,
        ),
      ),
      outlinedButtonTheme: OutlinedButtonThemeData(
        style: OutlinedButton.styleFrom(
          foregroundColor: p.foreground,
          disabledForegroundColor: p.fgTertiary,
          minimumSize: const Size(64, Space.buttonHeight),
          padding: const EdgeInsets.symmetric(horizontal: Space.s500),
          textStyle: fonts.fontButton,
          shape: buttonShape,
          side: BorderSide(color: p.border, width: 1.5),
        ),
      ),
      textButtonTheme: TextButtonThemeData(
        style: TextButton.styleFrom(
          foregroundColor: p.foreground,
          textStyle: fonts.fontButton.copyWith(fontSize: Fonts.size200),
          shape: buttonShape,
        ),
      ),
      iconButtonTheme: IconButtonThemeData(
        style: IconButton.styleFrom(foregroundColor: p.foreground),
      ),
      inputDecorationTheme: InputDecorationTheme(
        filled: true,
        fillColor: p.surface,
        hintStyle: TextStyle(color: p.fgSecondary),
        labelStyle: TextStyle(color: p.fgSecondary),
        floatingLabelStyle: TextStyle(color: p.fgSecondary),
        contentPadding: const EdgeInsets.symmetric(
          horizontal: Space.s400,
          vertical: Space.s400,
        ),
        border: OutlineInputBorder(
          borderRadius: BorderRadius.circular(LxRadius.r300),
          borderSide: BorderSide(color: p.border),
        ),
        enabledBorder: OutlineInputBorder(
          borderRadius: BorderRadius.circular(LxRadius.r300),
          borderSide: BorderSide(color: p.border),
        ),
        focusedBorder: OutlineInputBorder(
          borderRadius: BorderRadius.circular(LxRadius.r300),
          borderSide: BorderSide(color: p.fgSecondary, width: 1.5),
        ),
        errorBorder: OutlineInputBorder(
          borderRadius: BorderRadius.circular(LxRadius.r300),
          borderSide: BorderSide(color: p.error),
        ),
        focusedErrorBorder: OutlineInputBorder(
          borderRadius: BorderRadius.circular(LxRadius.r300),
          borderSide: BorderSide(color: p.error, width: 1.5),
        ),
      ),
      listTileTheme: ListTileThemeData(
        iconColor: p.fgSecondary,
        titleTextStyle: fonts.fontUI.copyWith(
          color: p.foreground,
          fontSize: Fonts.size250,
          fontVariations: [fonts.weightMedium],
        ),
        subtitleTextStyle: fonts.fontUI.copyWith(
          color: p.fgSecondary,
          fontSize: Fonts.size200,
        ),
      ),
      dialogTheme: DialogThemeData(
        backgroundColor: p.surface,
        surfaceTintColor: LxColors.clearB0,
        elevation: 0.0,
        // An edge, so that a dark dialog stands out from a dark page.
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(LxRadius.r400),
          side: BorderSide(color: p.border),
        ),
        barrierColor: LxColors.clearB300,
        titleTextStyle: fonts.fontUI.copyWith(
          color: p.foreground,
          fontSize: Fonts.size500,
          fontVariations: [fonts.weightSemiBold],
        ),
      ),
      bottomSheetTheme: BottomSheetThemeData(
        backgroundColor: p.surface,
        surfaceTintColor: LxColors.clearB0,
        showDragHandle: true,
        dragHandleColor: p.fgTertiary,
      ),
      popupMenuTheme: PopupMenuThemeData(
        color: p.surface,
        surfaceTintColor: LxColors.clearB0,
        elevation: 6.0,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(LxRadius.r200),
          side: BorderSide(color: p.border),
        ),
        textStyle: fonts.fontUI.copyWith(
          color: p.foreground,
          fontSize: Fonts.size200,
        ),
      ),
      menuTheme: MenuThemeData(
        style: MenuStyle(
          backgroundColor: WidgetStatePropertyAll(p.surface),
          surfaceTintColor: const WidgetStatePropertyAll(LxColors.clearB0),
          shape: WidgetStatePropertyAll(
            RoundedRectangleBorder(
              borderRadius: BorderRadius.circular(LxRadius.r200),
              side: BorderSide(color: p.border),
            ),
          ),
        ),
      ),
      snackBarTheme: SnackBarThemeData(
        behavior: SnackBarBehavior.floating,
        backgroundColor: p.foreground,
        contentTextStyle: fonts.fontUI.copyWith(
          color: p.background,
          fontSize: Fonts.size200,
        ),
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(LxRadius.r200),
        ),
      ),
      tooltipTheme: TooltipThemeData(
        waitDuration: const Duration(milliseconds: 500),
        textStyle: fonts.fontUI.copyWith(
          color: p.background,
          fontSize: Fonts.size100,
        ),
        decoration: BoxDecoration(
          color: p.foreground,
          borderRadius: BorderRadius.circular(LxRadius.r200),
        ),
      ),
      // Material's, off, is too faint to see on our backgrounds.
      switchTheme: SwitchThemeData(
        thumbColor: WidgetStateProperty.resolveWith(
          (states) => states.contains(WidgetState.selected)
              ? null
              : states.contains(WidgetState.disabled)
              ? p.fgTertiary
              : p.fgSecondary,
        ),
        trackOutlineColor: WidgetStateProperty.resolveWith(
          (states) =>
              states.contains(WidgetState.selected) ? null : p.fgTertiary,
        ),
      ),
      adaptations: [_AppleSwitchTheme(p)],
      checkboxTheme: CheckboxThemeData(
        fillColor: WidgetStateProperty.resolveWith(
          (states) => states.contains(WidgetState.selected)
              ? p.foreground
              : LxColors.clearB0,
        ),
        checkColor: WidgetStatePropertyAll(p.background),
        side: BorderSide(color: p.fgSecondary, width: 1.5),
      ),
      progressIndicatorTheme: ProgressIndicatorThemeData(
        color: p.foreground,
        linearTrackColor: p.border,
        circularTrackColor: LxColors.clearB0,
        strokeCap: StrokeCap.round,
        // ignore: deprecated_member_use
        year2023: true,
      ),
      scrollbarTheme: ScrollbarThemeData(
        thumbColor: WidgetStatePropertyAll(p.fgTertiary.withValues(alpha: 0.5)),
        radius: const Radius.circular(4),
      ),
    );
  }
}

/// The switches' theme on Apple's platforms, where Flutter drops the app's
/// for system green: on, a track in the palette's foreground and a thumb in
/// its background, as Material's.
final class _AppleSwitchTheme extends Adaptation<SwitchThemeData> {
  const _AppleSwitchTheme(this.p);

  final LxPalette p;

  @override
  SwitchThemeData adapt(ThemeData theme, SwitchThemeData defaultValue) {
    Color? on(Set<WidgetState> states, Color color) =>
        states.contains(WidgetState.selected) ? color : null;
    return switch (theme.platform) {
      TargetPlatform.iOS || TargetPlatform.macOS => SwitchThemeData(
        trackColor: WidgetStateProperty.resolveWith(
          (states) => on(states, this.p.foreground),
        ),
        thumbColor: WidgetStateProperty.resolveWith(
          (states) => on(states, this.p.background),
        ),
      ),
      _ => defaultValue,
    };
  }
}
