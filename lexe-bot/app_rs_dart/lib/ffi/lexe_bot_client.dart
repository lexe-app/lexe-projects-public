// ignore_for_file: unused_import

library app_rs_dart;

import "dart:async";
import "dart:convert";
import "dart:ffi";
import "dart:io" show Platform, File, Directory;
import "dart:isolate";
import "dart:typed_data";
import "package:ffi/ffi.dart";

class FileEntryView {
  final String name;
  final FileKind kind;
  final int? size;
  final bool hidden;
  const FileEntryView({
    required this.name,
    required this.kind,
    this.size,
    required this.hidden,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is FileEntryView &&
          name == other.name &&
          kind == other.kind &&
          size == other.size &&
          hidden == other.hidden;
  @override
  get hashCode => (name, kind, size, hidden).hashCode;
}

class FfiConverterFileEntryView {
  static FileEntryView lift(RustBuffer buf) {
    return FfiConverterFileEntryView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<FileEntryView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final name_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    final kind_lifted = FfiConverterFileKind.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final kind = kind_lifted.value;
    new_offset += kind_lifted.bytesRead;
    final size_lifted = FfiConverterOptionalUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final size = size_lifted.value;
    new_offset += size_lifted.bytesRead;
    final hidden_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final hidden = hidden_lifted.value;
    new_offset += hidden_lifted.bytesRead;
    return LiftRetVal(
      FileEntryView(name: name, kind: kind, size: size, hidden: hidden),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(FileEntryView value) {
    final total_length =
        FfiConverterString.allocationSize(value.name) +
        FfiConverterFileKind.allocationSize(value.kind) +
        FfiConverterOptionalUInt64.allocationSize(value.size) +
        FfiConverterBool.allocationSize(value.hidden) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(FileEntryView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.name,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterFileKind.write(
      value.kind,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalUInt64.write(
      value.size,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.hidden,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(FileEntryView value) {
    return FfiConverterString.allocationSize(value.name) +
        FfiConverterFileKind.allocationSize(value.kind) +
        FfiConverterOptionalUInt64.allocationSize(value.size) +
        FfiConverterBool.allocationSize(value.hidden) +
        0;
  }
}

class FileRangeView {
  final int offset;
  final int size;
  final Uint8List data;
  const FileRangeView({
    required this.offset,
    required this.size,
    required this.data,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is FileRangeView &&
          offset == other.offset &&
          size == other.size &&
          _uniffiDeepEquals(data, other.data);
  @override
  get hashCode => (offset, size, _uniffiDeepHash(data)).hashCode;
}

class FfiConverterFileRangeView {
  static FileRangeView lift(RustBuffer buf) {
    return FfiConverterFileRangeView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<FileRangeView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final offset_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final offset = offset_lifted.value;
    new_offset += offset_lifted.bytesRead;
    final size_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final size = size_lifted.value;
    new_offset += size_lifted.bytesRead;
    final data_lifted = FfiConverterUint8List.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final data = data_lifted.value;
    new_offset += data_lifted.bytesRead;
    return LiftRetVal(
      FileRangeView(offset: offset, size: size, data: data),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(FileRangeView value) {
    final total_length =
        FfiConverterUInt64.allocationSize(value.offset) +
        FfiConverterUInt64.allocationSize(value.size) +
        FfiConverterUint8List.allocationSize(value.data) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(FileRangeView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterUInt64.write(
      value.offset,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt64.write(
      value.size,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUint8List.write(
      value.data,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(FileRangeView value) {
    return FfiConverterUInt64.allocationSize(value.offset) +
        FfiConverterUInt64.allocationSize(value.size) +
        FfiConverterUint8List.allocationSize(value.data) +
        0;
  }
}

class FileView {
  final String path;
  final String name;
  final FileState state;
  const FileView({required this.path, required this.name, required this.state});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is FileView &&
          path == other.path &&
          name == other.name &&
          state == other.state;
  @override
  get hashCode => (path, name, state).hashCode;
}

class FfiConverterFileView {
  static FileView lift(RustBuffer buf) {
    return FfiConverterFileView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<FileView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final path_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final path = path_lifted.value;
    new_offset += path_lifted.bytesRead;
    final name_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    final state_lifted = FfiConverterFileState.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final state = state_lifted.value;
    new_offset += state_lifted.bytesRead;
    return LiftRetVal(
      FileView(path: path, name: name, state: state),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(FileView value) {
    final total_length =
        FfiConverterString.allocationSize(value.path) +
        FfiConverterString.allocationSize(value.name) +
        FfiConverterFileState.allocationSize(value.state) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(FileView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.path,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.name,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterFileState.write(
      value.state,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(FileView value) {
    return FfiConverterString.allocationSize(value.path) +
        FfiConverterString.allocationSize(value.name) +
        FfiConverterFileState.allocationSize(value.state) +
        0;
  }
}

class FileWrittenView {
  final String upload;
  final int taken;
  const FileWrittenView({required this.upload, required this.taken});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is FileWrittenView &&
          upload == other.upload &&
          taken == other.taken;
  @override
  get hashCode => (upload, taken).hashCode;
}

class FfiConverterFileWrittenView {
  static FileWrittenView lift(RustBuffer buf) {
    return FfiConverterFileWrittenView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<FileWrittenView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final upload_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final upload = upload_lifted.value;
    new_offset += upload_lifted.bytesRead;
    final taken_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final taken = taken_lifted.value;
    new_offset += taken_lifted.bytesRead;
    return LiftRetVal(
      FileWrittenView(upload: upload, taken: taken),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(FileWrittenView value) {
    final total_length =
        FfiConverterString.allocationSize(value.upload) +
        FfiConverterUInt64.allocationSize(value.taken) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(FileWrittenView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.upload,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt64.write(
      value.taken,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(FileWrittenView value) {
    return FfiConverterString.allocationSize(value.upload) +
        FfiConverterUInt64.allocationSize(value.taken) +
        0;
  }
}

class FolderView {
  final String path;
  final String? share;
  final FolderState state;
  const FolderView({required this.path, this.share, required this.state});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is FolderView &&
          path == other.path &&
          share == other.share &&
          state == other.state;
  @override
  get hashCode => (path, share, state).hashCode;
}

class FfiConverterFolderView {
  static FolderView lift(RustBuffer buf) {
    return FfiConverterFolderView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<FolderView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final path_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final path = path_lifted.value;
    new_offset += path_lifted.bytesRead;
    final share_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final share = share_lifted.value;
    new_offset += share_lifted.bytesRead;
    final state_lifted = FfiConverterFolderState.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final state = state_lifted.value;
    new_offset += state_lifted.bytesRead;
    return LiftRetVal(
      FolderView(path: path, share: share, state: state),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(FolderView value) {
    final total_length =
        FfiConverterString.allocationSize(value.path) +
        FfiConverterOptionalString.allocationSize(value.share) +
        FfiConverterFolderState.allocationSize(value.state) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(FolderView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.path,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.share,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterFolderState.write(
      value.state,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(FolderView value) {
    return FfiConverterString.allocationSize(value.path) +
        FfiConverterOptionalString.allocationSize(value.share) +
        FfiConverterFolderState.allocationSize(value.state) +
        0;
  }
}

class HomeFilesView {
  final FolderView? folder;
  final FileView? file;
  final bool changesFiles;
  const HomeFilesView({this.folder, this.file, required this.changesFiles});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is HomeFilesView &&
          folder == other.folder &&
          file == other.file &&
          changesFiles == other.changesFiles;
  @override
  get hashCode => (folder, file, changesFiles).hashCode;
}

class FfiConverterHomeFilesView {
  static HomeFilesView lift(RustBuffer buf) {
    return FfiConverterHomeFilesView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<HomeFilesView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final folder_lifted = FfiConverterOptionalFolderView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final folder = folder_lifted.value;
    new_offset += folder_lifted.bytesRead;
    final file_lifted = FfiConverterOptionalFileView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final file = file_lifted.value;
    new_offset += file_lifted.bytesRead;
    final changesFiles_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final changesFiles = changesFiles_lifted.value;
    new_offset += changesFiles_lifted.bytesRead;
    return LiftRetVal(
      HomeFilesView(folder: folder, file: file, changesFiles: changesFiles),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(HomeFilesView value) {
    final total_length =
        FfiConverterOptionalFolderView.allocationSize(value.folder) +
        FfiConverterOptionalFileView.allocationSize(value.file) +
        FfiConverterBool.allocationSize(value.changesFiles) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(HomeFilesView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterOptionalFolderView.write(
      value.folder,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalFileView.write(
      value.file,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.changesFiles,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(HomeFilesView value) {
    return FfiConverterOptionalFolderView.allocationSize(value.folder) +
        FfiConverterOptionalFileView.allocationSize(value.file) +
        FfiConverterBool.allocationSize(value.changesFiles) +
        0;
  }
}

class LiveViewState {
  final String? host;
  final String title;
  final LiveControl control;
  final bool waiting;
  const LiveViewState({
    this.host,
    required this.title,
    required this.control,
    required this.waiting,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is LiveViewState &&
          host == other.host &&
          title == other.title &&
          control == other.control &&
          waiting == other.waiting;
  @override
  get hashCode => (host, title, control, waiting).hashCode;
}

class FfiConverterLiveViewState {
  static LiveViewState lift(RustBuffer buf) {
    return FfiConverterLiveViewState.read(buf.asUint8List()).value;
  }

  static LiftRetVal<LiveViewState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final host_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final host = host_lifted.value;
    new_offset += host_lifted.bytesRead;
    final title_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final title = title_lifted.value;
    new_offset += title_lifted.bytesRead;
    final control_lifted = FfiConverterLiveControl.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final control = control_lifted.value;
    new_offset += control_lifted.bytesRead;
    final waiting_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final waiting = waiting_lifted.value;
    new_offset += waiting_lifted.bytesRead;
    return LiftRetVal(
      LiveViewState(
        host: host,
        title: title,
        control: control,
        waiting: waiting,
      ),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(LiveViewState value) {
    final total_length =
        FfiConverterOptionalString.allocationSize(value.host) +
        FfiConverterString.allocationSize(value.title) +
        FfiConverterLiveControl.allocationSize(value.control) +
        FfiConverterBool.allocationSize(value.waiting) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(LiveViewState value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterOptionalString.write(
      value.host,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.title,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterLiveControl.write(
      value.control,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.waiting,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(LiveViewState value) {
    return FfiConverterOptionalString.allocationSize(value.host) +
        FfiConverterString.allocationSize(value.title) +
        FfiConverterLiveControl.allocationSize(value.control) +
        FfiConverterBool.allocationSize(value.waiting) +
        0;
  }
}

class ListItem {
  final bool? checked;
  final List<MdBlock> blocks;
  const ListItem({this.checked, required this.blocks});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ListItem &&
          checked == other.checked &&
          _uniffiDeepEquals(blocks, other.blocks);
  @override
  get hashCode => (checked, _uniffiDeepHash(blocks)).hashCode;
}

class FfiConverterListItem {
  static ListItem lift(RustBuffer buf) {
    return FfiConverterListItem.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ListItem> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final checked_lifted = FfiConverterOptionalBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final checked = checked_lifted.value;
    new_offset += checked_lifted.bytesRead;
    final blocks_lifted = FfiConverterSequenceMdBlock.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final blocks = blocks_lifted.value;
    new_offset += blocks_lifted.bytesRead;
    return LiftRetVal(
      ListItem(checked: checked, blocks: blocks),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(ListItem value) {
    final total_length =
        FfiConverterOptionalBool.allocationSize(value.checked) +
        FfiConverterSequenceMdBlock.allocationSize(value.blocks) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(ListItem value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterOptionalBool.write(
      value.checked,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceMdBlock.write(
      value.blocks,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(ListItem value) {
    return FfiConverterOptionalBool.allocationSize(value.checked) +
        FfiConverterSequenceMdBlock.allocationSize(value.blocks) +
        0;
  }
}

class QrCode {
  final int size;
  final List<bool> dark;
  const QrCode({required this.size, required this.dark});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is QrCode &&
          size == other.size &&
          _uniffiDeepEquals(dark, other.dark);
  @override
  get hashCode => (size, _uniffiDeepHash(dark)).hashCode;
}

class FfiConverterQrCode {
  static QrCode lift(RustBuffer buf) {
    return FfiConverterQrCode.read(buf.asUint8List()).value;
  }

  static LiftRetVal<QrCode> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final size_lifted = FfiConverterUInt32.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final size = size_lifted.value;
    new_offset += size_lifted.bytesRead;
    final dark_lifted = FfiConverterSequenceBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final dark = dark_lifted.value;
    new_offset += dark_lifted.bytesRead;
    return LiftRetVal(
      QrCode(size: size, dark: dark),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(QrCode value) {
    final total_length =
        FfiConverterUInt32.allocationSize(value.size) +
        FfiConverterSequenceBool.allocationSize(value.dark) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(QrCode value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterUInt32.write(
      value.size,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceBool.write(
      value.dark,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(QrCode value) {
    return FfiConverterUInt32.allocationSize(value.size) +
        FfiConverterSequenceBool.allocationSize(value.dark) +
        0;
  }
}

class HomeSecretsView {
  final List<SecretView> kept;
  final SecretChangeView? change;
  const HomeSecretsView({required this.kept, this.change});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is HomeSecretsView &&
          _uniffiDeepEquals(kept, other.kept) &&
          change == other.change;
  @override
  get hashCode => (_uniffiDeepHash(kept), change).hashCode;
}

class FfiConverterHomeSecretsView {
  static HomeSecretsView lift(RustBuffer buf) {
    return FfiConverterHomeSecretsView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<HomeSecretsView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final kept_lifted = FfiConverterSequenceSecretView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final kept = kept_lifted.value;
    new_offset += kept_lifted.bytesRead;
    final change_lifted = FfiConverterOptionalSecretChangeView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final change = change_lifted.value;
    new_offset += change_lifted.bytesRead;
    return LiftRetVal(
      HomeSecretsView(kept: kept, change: change),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(HomeSecretsView value) {
    final total_length =
        FfiConverterSequenceSecretView.allocationSize(value.kept) +
        FfiConverterOptionalSecretChangeView.allocationSize(value.change) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(HomeSecretsView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterSequenceSecretView.write(
      value.kept,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalSecretChangeView.write(
      value.change,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(HomeSecretsView value) {
    return FfiConverterSequenceSecretView.allocationSize(value.kept) +
        FfiConverterOptionalSecretChangeView.allocationSize(value.change) +
        0;
  }
}

class SecretChangeView {
  final String name;
  final bool deleting;
  final bool accepted;
  final SecretChangeState state;
  const SecretChangeView({
    required this.name,
    required this.deleting,
    required this.accepted,
    required this.state,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is SecretChangeView &&
          name == other.name &&
          deleting == other.deleting &&
          accepted == other.accepted &&
          state == other.state;
  @override
  get hashCode => (name, deleting, accepted, state).hashCode;
}

class FfiConverterSecretChangeView {
  static SecretChangeView lift(RustBuffer buf) {
    return FfiConverterSecretChangeView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<SecretChangeView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final name_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    final deleting_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final deleting = deleting_lifted.value;
    new_offset += deleting_lifted.bytesRead;
    final accepted_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final accepted = accepted_lifted.value;
    new_offset += accepted_lifted.bytesRead;
    final state_lifted = FfiConverterSecretChangeState.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final state = state_lifted.value;
    new_offset += state_lifted.bytesRead;
    return LiftRetVal(
      SecretChangeView(
        name: name,
        deleting: deleting,
        accepted: accepted,
        state: state,
      ),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(SecretChangeView value) {
    final total_length =
        FfiConverterString.allocationSize(value.name) +
        FfiConverterBool.allocationSize(value.deleting) +
        FfiConverterBool.allocationSize(value.accepted) +
        FfiConverterSecretChangeState.allocationSize(value.state) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(SecretChangeView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.name,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.deleting,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.accepted,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSecretChangeState.write(
      value.state,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(SecretChangeView value) {
    return FfiConverterString.allocationSize(value.name) +
        FfiConverterBool.allocationSize(value.deleting) +
        FfiConverterBool.allocationSize(value.accepted) +
        FfiConverterSecretChangeState.allocationSize(value.state) +
        0;
  }
}

class SecretView {
  final String name;
  final List<SecretUseView> uses;
  final List<String> sites;
  const SecretView({
    required this.name,
    required this.uses,
    required this.sites,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is SecretView &&
          name == other.name &&
          _uniffiDeepEquals(uses, other.uses) &&
          _uniffiDeepEquals(sites, other.sites);
  @override
  get hashCode =>
      (name, _uniffiDeepHash(uses), _uniffiDeepHash(sites)).hashCode;
}

class FfiConverterSecretView {
  static SecretView lift(RustBuffer buf) {
    return FfiConverterSecretView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<SecretView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final name_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    final uses_lifted = FfiConverterSequenceSecretUseView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final uses = uses_lifted.value;
    new_offset += uses_lifted.bytesRead;
    final sites_lifted = FfiConverterSequenceString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final sites = sites_lifted.value;
    new_offset += sites_lifted.bytesRead;
    return LiftRetVal(
      SecretView(name: name, uses: uses, sites: sites),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(SecretView value) {
    final total_length =
        FfiConverterString.allocationSize(value.name) +
        FfiConverterSequenceSecretUseView.allocationSize(value.uses) +
        FfiConverterSequenceString.allocationSize(value.sites) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(SecretView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.name,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceSecretUseView.write(
      value.uses,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceString.write(
      value.sites,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(SecretView value) {
    return FfiConverterString.allocationSize(value.name) +
        FfiConverterSequenceSecretUseView.allocationSize(value.uses) +
        FfiConverterSequenceString.allocationSize(value.sites) +
        0;
  }
}

class EnclaveReportView {
  final String host;
  final String repo;
  final String? release;
  final String? releaseLink;
  final int verifiedAt;
  final String proxy;
  final List<MeasurementView> measurements;
  const EnclaveReportView({
    required this.host,
    required this.repo,
    this.release,
    this.releaseLink,
    required this.verifiedAt,
    required this.proxy,
    required this.measurements,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is EnclaveReportView &&
          host == other.host &&
          repo == other.repo &&
          release == other.release &&
          releaseLink == other.releaseLink &&
          verifiedAt == other.verifiedAt &&
          proxy == other.proxy &&
          _uniffiDeepEquals(measurements, other.measurements);
  @override
  get hashCode => (
    host,
    repo,
    release,
    releaseLink,
    verifiedAt,
    proxy,
    _uniffiDeepHash(measurements),
  ).hashCode;
}

class FfiConverterEnclaveReportView {
  static EnclaveReportView lift(RustBuffer buf) {
    return FfiConverterEnclaveReportView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<EnclaveReportView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final host_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final host = host_lifted.value;
    new_offset += host_lifted.bytesRead;
    final repo_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final repo = repo_lifted.value;
    new_offset += repo_lifted.bytesRead;
    final release_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final release = release_lifted.value;
    new_offset += release_lifted.bytesRead;
    final releaseLink_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final releaseLink = releaseLink_lifted.value;
    new_offset += releaseLink_lifted.bytesRead;
    final verifiedAt_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final verifiedAt = verifiedAt_lifted.value;
    new_offset += verifiedAt_lifted.bytesRead;
    final proxy_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final proxy = proxy_lifted.value;
    new_offset += proxy_lifted.bytesRead;
    final measurements_lifted = FfiConverterSequenceMeasurementView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final measurements = measurements_lifted.value;
    new_offset += measurements_lifted.bytesRead;
    return LiftRetVal(
      EnclaveReportView(
        host: host,
        repo: repo,
        release: release,
        releaseLink: releaseLink,
        verifiedAt: verifiedAt,
        proxy: proxy,
        measurements: measurements,
      ),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(EnclaveReportView value) {
    final total_length =
        FfiConverterString.allocationSize(value.host) +
        FfiConverterString.allocationSize(value.repo) +
        FfiConverterOptionalString.allocationSize(value.release) +
        FfiConverterOptionalString.allocationSize(value.releaseLink) +
        FfiConverterUInt64.allocationSize(value.verifiedAt) +
        FfiConverterString.allocationSize(value.proxy) +
        FfiConverterSequenceMeasurementView.allocationSize(value.measurements) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(EnclaveReportView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.host,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.repo,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.release,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.releaseLink,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt64.write(
      value.verifiedAt,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.proxy,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceMeasurementView.write(
      value.measurements,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(EnclaveReportView value) {
    return FfiConverterString.allocationSize(value.host) +
        FfiConverterString.allocationSize(value.repo) +
        FfiConverterOptionalString.allocationSize(value.release) +
        FfiConverterOptionalString.allocationSize(value.releaseLink) +
        FfiConverterUInt64.allocationSize(value.verifiedAt) +
        FfiConverterString.allocationSize(value.proxy) +
        FfiConverterSequenceMeasurementView.allocationSize(value.measurements) +
        0;
  }
}

class EnclavesView {
  final int at;
  final EnclaveCheckView models;
  final EnclaveCheckView? search;
  const EnclavesView({required this.at, required this.models, this.search});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is EnclavesView &&
          at == other.at &&
          models == other.models &&
          search == other.search;
  @override
  get hashCode => (at, models, search).hashCode;
}

class FfiConverterEnclavesView {
  static EnclavesView lift(RustBuffer buf) {
    return FfiConverterEnclavesView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<EnclavesView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final at_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final at = at_lifted.value;
    new_offset += at_lifted.bytesRead;
    final models_lifted = FfiConverterEnclaveCheckView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final models = models_lifted.value;
    new_offset += models_lifted.bytesRead;
    final search_lifted = FfiConverterOptionalEnclaveCheckView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final search = search_lifted.value;
    new_offset += search_lifted.bytesRead;
    return LiftRetVal(
      EnclavesView(at: at, models: models, search: search),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(EnclavesView value) {
    final total_length =
        FfiConverterUInt64.allocationSize(value.at) +
        FfiConverterEnclaveCheckView.allocationSize(value.models) +
        FfiConverterOptionalEnclaveCheckView.allocationSize(value.search) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(EnclavesView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterUInt64.write(
      value.at,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterEnclaveCheckView.write(
      value.models,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalEnclaveCheckView.write(
      value.search,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(EnclavesView value) {
    return FfiConverterUInt64.allocationSize(value.at) +
        FfiConverterEnclaveCheckView.allocationSize(value.models) +
        FfiConverterOptionalEnclaveCheckView.allocationSize(value.search) +
        0;
  }
}

class FailedCheckView {
  final int at;
  final String error;
  const FailedCheckView({required this.at, required this.error});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is FailedCheckView && at == other.at && error == other.error;
  @override
  get hashCode => (at, error).hashCode;
}

class FfiConverterFailedCheckView {
  static FailedCheckView lift(RustBuffer buf) {
    return FfiConverterFailedCheckView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<FailedCheckView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final at_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final at = at_lifted.value;
    new_offset += at_lifted.bytesRead;
    final error_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final error = error_lifted.value;
    new_offset += error_lifted.bytesRead;
    return LiftRetVal(
      FailedCheckView(at: at, error: error),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(FailedCheckView value) {
    final total_length =
        FfiConverterUInt64.allocationSize(value.at) +
        FfiConverterString.allocationSize(value.error) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(FailedCheckView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterUInt64.write(
      value.at,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.error,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(FailedCheckView value) {
    return FfiConverterUInt64.allocationSize(value.at) +
        FfiConverterString.allocationSize(value.error) +
        0;
  }
}

class HostCheckView {
  final PassedCheckView? passed;
  final FailedCheckView? failed;
  const HostCheckView({this.passed, this.failed});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is HostCheckView &&
          passed == other.passed &&
          failed == other.failed;
  @override
  get hashCode => (passed, failed).hashCode;
}

class FfiConverterHostCheckView {
  static HostCheckView lift(RustBuffer buf) {
    return FfiConverterHostCheckView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<HostCheckView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final passed_lifted = FfiConverterOptionalPassedCheckView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final passed = passed_lifted.value;
    new_offset += passed_lifted.bytesRead;
    final failed_lifted = FfiConverterOptionalFailedCheckView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final failed = failed_lifted.value;
    new_offset += failed_lifted.bytesRead;
    return LiftRetVal(
      HostCheckView(passed: passed, failed: failed),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(HostCheckView value) {
    final total_length =
        FfiConverterOptionalPassedCheckView.allocationSize(value.passed) +
        FfiConverterOptionalFailedCheckView.allocationSize(value.failed) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(HostCheckView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterOptionalPassedCheckView.write(
      value.passed,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalFailedCheckView.write(
      value.failed,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(HostCheckView value) {
    return FfiConverterOptionalPassedCheckView.allocationSize(value.passed) +
        FfiConverterOptionalFailedCheckView.allocationSize(value.failed) +
        0;
  }
}

class MeasurementView {
  final String name;
  final String value;
  const MeasurementView({required this.name, required this.value});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is MeasurementView && name == other.name && value == other.value;
  @override
  get hashCode => (name, value).hashCode;
}

class FfiConverterMeasurementView {
  static MeasurementView lift(RustBuffer buf) {
    return FfiConverterMeasurementView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<MeasurementView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final name_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    final value_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final value = value_lifted.value;
    new_offset += value_lifted.bytesRead;
    return LiftRetVal(
      MeasurementView(name: name, value: value),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(MeasurementView value) {
    final total_length =
        FfiConverterString.allocationSize(value.name) +
        FfiConverterString.allocationSize(value.value) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(MeasurementView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.name,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.value,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(MeasurementView value) {
    return FfiConverterString.allocationSize(value.name) +
        FfiConverterString.allocationSize(value.value) +
        0;
  }
}

class PassedCheckView {
  final int at;
  final ProofView? proof;
  const PassedCheckView({required this.at, this.proof});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is PassedCheckView && at == other.at && proof == other.proof;
  @override
  get hashCode => (at, proof).hashCode;
}

class FfiConverterPassedCheckView {
  static PassedCheckView lift(RustBuffer buf) {
    return FfiConverterPassedCheckView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<PassedCheckView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final at_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final at = at_lifted.value;
    new_offset += at_lifted.bytesRead;
    final proof_lifted = FfiConverterOptionalProofView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final proof = proof_lifted.value;
    new_offset += proof_lifted.bytesRead;
    return LiftRetVal(
      PassedCheckView(at: at, proof: proof),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(PassedCheckView value) {
    final total_length =
        FfiConverterUInt64.allocationSize(value.at) +
        FfiConverterOptionalProofView.allocationSize(value.proof) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(PassedCheckView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterUInt64.write(
      value.at,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalProofView.write(
      value.proof,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(PassedCheckView value) {
    return FfiConverterUInt64.allocationSize(value.at) +
        FfiConverterOptionalProofView.allocationSize(value.proof) +
        0;
  }
}

class ProofView {
  final bool vtpm;
  final bool keyHostRole;
  final String version;
  final ReleaseView? release;
  final TcbView tcb;
  final List<MeasurementView> measurements;
  const ProofView({
    required this.vtpm,
    required this.keyHostRole,
    required this.version,
    this.release,
    required this.tcb,
    required this.measurements,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ProofView &&
          vtpm == other.vtpm &&
          keyHostRole == other.keyHostRole &&
          version == other.version &&
          release == other.release &&
          tcb == other.tcb &&
          _uniffiDeepEquals(measurements, other.measurements);
  @override
  get hashCode => (
    vtpm,
    keyHostRole,
    version,
    release,
    tcb,
    _uniffiDeepHash(measurements),
  ).hashCode;
}

class FfiConverterProofView {
  static ProofView lift(RustBuffer buf) {
    return FfiConverterProofView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ProofView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final vtpm_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final vtpm = vtpm_lifted.value;
    new_offset += vtpm_lifted.bytesRead;
    final keyHostRole_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final keyHostRole = keyHostRole_lifted.value;
    new_offset += keyHostRole_lifted.bytesRead;
    final version_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final version = version_lifted.value;
    new_offset += version_lifted.bytesRead;
    final release_lifted = FfiConverterOptionalReleaseView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final release = release_lifted.value;
    new_offset += release_lifted.bytesRead;
    final tcb_lifted = FfiConverterTcbView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final tcb = tcb_lifted.value;
    new_offset += tcb_lifted.bytesRead;
    final measurements_lifted = FfiConverterSequenceMeasurementView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final measurements = measurements_lifted.value;
    new_offset += measurements_lifted.bytesRead;
    return LiftRetVal(
      ProofView(
        vtpm: vtpm,
        keyHostRole: keyHostRole,
        version: version,
        release: release,
        tcb: tcb,
        measurements: measurements,
      ),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(ProofView value) {
    final total_length =
        FfiConverterBool.allocationSize(value.vtpm) +
        FfiConverterBool.allocationSize(value.keyHostRole) +
        FfiConverterString.allocationSize(value.version) +
        FfiConverterOptionalReleaseView.allocationSize(value.release) +
        FfiConverterTcbView.allocationSize(value.tcb) +
        FfiConverterSequenceMeasurementView.allocationSize(value.measurements) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(ProofView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterBool.write(
      value.vtpm,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.keyHostRole,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.version,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalReleaseView.write(
      value.release,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterTcbView.write(
      value.tcb,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceMeasurementView.write(
      value.measurements,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(ProofView value) {
    return FfiConverterBool.allocationSize(value.vtpm) +
        FfiConverterBool.allocationSize(value.keyHostRole) +
        FfiConverterString.allocationSize(value.version) +
        FfiConverterOptionalReleaseView.allocationSize(value.release) +
        FfiConverterTcbView.allocationSize(value.tcb) +
        FfiConverterSequenceMeasurementView.allocationSize(value.measurements) +
        0;
  }
}

class ReleaseLogView {
  final String name;
  final String key;
  const ReleaseLogView({required this.name, required this.key});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ReleaseLogView && name == other.name && key == other.key;
  @override
  get hashCode => (name, key).hashCode;
}

class FfiConverterReleaseLogView {
  static ReleaseLogView lift(RustBuffer buf) {
    return FfiConverterReleaseLogView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ReleaseLogView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final name_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    final key_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final key = key_lifted.value;
    new_offset += key_lifted.bytesRead;
    return LiftRetVal(
      ReleaseLogView(name: name, key: key),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(ReleaseLogView value) {
    final total_length =
        FfiConverterString.allocationSize(value.name) +
        FfiConverterString.allocationSize(value.key) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(ReleaseLogView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.name,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.key,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(ReleaseLogView value) {
    return FfiConverterString.allocationSize(value.name) +
        FfiConverterString.allocationSize(value.key) +
        0;
  }
}

class ReleaseView {
  final String date;
  final String revision;
  final String image;
  final String? link;
  const ReleaseView({
    required this.date,
    required this.revision,
    required this.image,
    this.link,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ReleaseView &&
          date == other.date &&
          revision == other.revision &&
          image == other.image &&
          link == other.link;
  @override
  get hashCode => (date, revision, image, link).hashCode;
}

class FfiConverterReleaseView {
  static ReleaseView lift(RustBuffer buf) {
    return FfiConverterReleaseView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ReleaseView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final date_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final date = date_lifted.value;
    new_offset += date_lifted.bytesRead;
    final revision_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final revision = revision_lifted.value;
    new_offset += revision_lifted.bytesRead;
    final image_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final image = image_lifted.value;
    new_offset += image_lifted.bytesRead;
    final link_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final link = link_lifted.value;
    new_offset += link_lifted.bytesRead;
    return LiftRetVal(
      ReleaseView(date: date, revision: revision, image: image, link: link),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(ReleaseView value) {
    final total_length =
        FfiConverterString.allocationSize(value.date) +
        FfiConverterString.allocationSize(value.revision) +
        FfiConverterString.allocationSize(value.image) +
        FfiConverterOptionalString.allocationSize(value.link) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(ReleaseView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.date,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.revision,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.image,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.link,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(ReleaseView value) {
    return FfiConverterString.allocationSize(value.date) +
        FfiConverterString.allocationSize(value.revision) +
        FfiConverterString.allocationSize(value.image) +
        FfiConverterOptionalString.allocationSize(value.link) +
        0;
  }
}

class VerificationView {
  final HostCheckView cloudHome;
  final HostCheckView keyHost;
  final EnclavesView? enclaves;
  final String enclavesSince;
  final ReleaseLogView? log;
  final bool computer;
  final String verifyUrl;
  final String logUrl;
  const VerificationView({
    required this.cloudHome,
    required this.keyHost,
    this.enclaves,
    required this.enclavesSince,
    this.log,
    required this.computer,
    required this.verifyUrl,
    required this.logUrl,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is VerificationView &&
          cloudHome == other.cloudHome &&
          keyHost == other.keyHost &&
          enclaves == other.enclaves &&
          enclavesSince == other.enclavesSince &&
          log == other.log &&
          computer == other.computer &&
          verifyUrl == other.verifyUrl &&
          logUrl == other.logUrl;
  @override
  get hashCode => (
    cloudHome,
    keyHost,
    enclaves,
    enclavesSince,
    log,
    computer,
    verifyUrl,
    logUrl,
  ).hashCode;
}

class FfiConverterVerificationView {
  static VerificationView lift(RustBuffer buf) {
    return FfiConverterVerificationView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<VerificationView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final cloudHome_lifted = FfiConverterHostCheckView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final cloudHome = cloudHome_lifted.value;
    new_offset += cloudHome_lifted.bytesRead;
    final keyHost_lifted = FfiConverterHostCheckView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final keyHost = keyHost_lifted.value;
    new_offset += keyHost_lifted.bytesRead;
    final enclaves_lifted = FfiConverterOptionalEnclavesView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final enclaves = enclaves_lifted.value;
    new_offset += enclaves_lifted.bytesRead;
    final enclavesSince_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final enclavesSince = enclavesSince_lifted.value;
    new_offset += enclavesSince_lifted.bytesRead;
    final log_lifted = FfiConverterOptionalReleaseLogView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final log = log_lifted.value;
    new_offset += log_lifted.bytesRead;
    final computer_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final computer = computer_lifted.value;
    new_offset += computer_lifted.bytesRead;
    final verifyUrl_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final verifyUrl = verifyUrl_lifted.value;
    new_offset += verifyUrl_lifted.bytesRead;
    final logUrl_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final logUrl = logUrl_lifted.value;
    new_offset += logUrl_lifted.bytesRead;
    return LiftRetVal(
      VerificationView(
        cloudHome: cloudHome,
        keyHost: keyHost,
        enclaves: enclaves,
        enclavesSince: enclavesSince,
        log: log,
        computer: computer,
        verifyUrl: verifyUrl,
        logUrl: logUrl,
      ),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(VerificationView value) {
    final total_length =
        FfiConverterHostCheckView.allocationSize(value.cloudHome) +
        FfiConverterHostCheckView.allocationSize(value.keyHost) +
        FfiConverterOptionalEnclavesView.allocationSize(value.enclaves) +
        FfiConverterString.allocationSize(value.enclavesSince) +
        FfiConverterOptionalReleaseLogView.allocationSize(value.log) +
        FfiConverterBool.allocationSize(value.computer) +
        FfiConverterString.allocationSize(value.verifyUrl) +
        FfiConverterString.allocationSize(value.logUrl) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(VerificationView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterHostCheckView.write(
      value.cloudHome,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterHostCheckView.write(
      value.keyHost,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalEnclavesView.write(
      value.enclaves,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.enclavesSince,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalReleaseLogView.write(
      value.log,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.computer,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.verifyUrl,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.logUrl,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(VerificationView value) {
    return FfiConverterHostCheckView.allocationSize(value.cloudHome) +
        FfiConverterHostCheckView.allocationSize(value.keyHost) +
        FfiConverterOptionalEnclavesView.allocationSize(value.enclaves) +
        FfiConverterString.allocationSize(value.enclavesSince) +
        FfiConverterOptionalReleaseLogView.allocationSize(value.log) +
        FfiConverterBool.allocationSize(value.computer) +
        FfiConverterString.allocationSize(value.verifyUrl) +
        FfiConverterString.allocationSize(value.logUrl) +
        0;
  }
}

class AboutView {
  final String? name;
  final int maxNameChars;
  final String? tz;
  final ChangeView? nameChanged;
  final ChangeView? tzChanged;
  const AboutView({
    this.name,
    required this.maxNameChars,
    this.tz,
    this.nameChanged,
    this.tzChanged,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is AboutView &&
          name == other.name &&
          maxNameChars == other.maxNameChars &&
          tz == other.tz &&
          nameChanged == other.nameChanged &&
          tzChanged == other.tzChanged;
  @override
  get hashCode => (name, maxNameChars, tz, nameChanged, tzChanged).hashCode;
}

class FfiConverterAboutView {
  static AboutView lift(RustBuffer buf) {
    return FfiConverterAboutView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<AboutView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final name_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    final maxNameChars_lifted = FfiConverterUInt32.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final maxNameChars = maxNameChars_lifted.value;
    new_offset += maxNameChars_lifted.bytesRead;
    final tz_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final tz = tz_lifted.value;
    new_offset += tz_lifted.bytesRead;
    final nameChanged_lifted = FfiConverterOptionalChangeView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final nameChanged = nameChanged_lifted.value;
    new_offset += nameChanged_lifted.bytesRead;
    final tzChanged_lifted = FfiConverterOptionalChangeView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final tzChanged = tzChanged_lifted.value;
    new_offset += tzChanged_lifted.bytesRead;
    return LiftRetVal(
      AboutView(
        name: name,
        maxNameChars: maxNameChars,
        tz: tz,
        nameChanged: nameChanged,
        tzChanged: tzChanged,
      ),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(AboutView value) {
    final total_length =
        FfiConverterOptionalString.allocationSize(value.name) +
        FfiConverterUInt32.allocationSize(value.maxNameChars) +
        FfiConverterOptionalString.allocationSize(value.tz) +
        FfiConverterOptionalChangeView.allocationSize(value.nameChanged) +
        FfiConverterOptionalChangeView.allocationSize(value.tzChanged) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(AboutView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterOptionalString.write(
      value.name,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt32.write(
      value.maxNameChars,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.tz,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalChangeView.write(
      value.nameChanged,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalChangeView.write(
      value.tzChanged,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(AboutView value) {
    return FfiConverterOptionalString.allocationSize(value.name) +
        FfiConverterUInt32.allocationSize(value.maxNameChars) +
        FfiConverterOptionalString.allocationSize(value.tz) +
        FfiConverterOptionalChangeView.allocationSize(value.nameChanged) +
        FfiConverterOptionalChangeView.allocationSize(value.tzChanged) +
        0;
  }
}

class AccountView {
  final String number;
  final String? email;
  final bool emailRefused;
  final bool changingPassword;
  final AccountDeletion? deletion;
  final EmailChange? emailChange;
  final bool noRecoveryCode;
  final RecoveryChange? recoveryChange;
  final AttachState? attach;
  final SyncView sync_;
  final bool erases;
  final bool? keepUnlocked;
  final bool modelConsent;
  const AccountView({
    required this.number,
    this.email,
    required this.emailRefused,
    required this.changingPassword,
    this.deletion,
    this.emailChange,
    required this.noRecoveryCode,
    this.recoveryChange,
    this.attach,
    required this.sync_,
    required this.erases,
    this.keepUnlocked,
    required this.modelConsent,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is AccountView &&
          number == other.number &&
          email == other.email &&
          emailRefused == other.emailRefused &&
          changingPassword == other.changingPassword &&
          deletion == other.deletion &&
          emailChange == other.emailChange &&
          noRecoveryCode == other.noRecoveryCode &&
          recoveryChange == other.recoveryChange &&
          attach == other.attach &&
          sync_ == other.sync_ &&
          erases == other.erases &&
          keepUnlocked == other.keepUnlocked &&
          modelConsent == other.modelConsent;
  @override
  get hashCode => (
    number,
    email,
    emailRefused,
    changingPassword,
    deletion,
    emailChange,
    noRecoveryCode,
    recoveryChange,
    attach,
    sync_,
    erases,
    keepUnlocked,
    modelConsent,
  ).hashCode;
}

class FfiConverterAccountView {
  static AccountView lift(RustBuffer buf) {
    return FfiConverterAccountView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<AccountView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final number_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final number = number_lifted.value;
    new_offset += number_lifted.bytesRead;
    final email_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final email = email_lifted.value;
    new_offset += email_lifted.bytesRead;
    final emailRefused_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final emailRefused = emailRefused_lifted.value;
    new_offset += emailRefused_lifted.bytesRead;
    final changingPassword_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final changingPassword = changingPassword_lifted.value;
    new_offset += changingPassword_lifted.bytesRead;
    final deletion_lifted = FfiConverterOptionalAccountDeletion.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final deletion = deletion_lifted.value;
    new_offset += deletion_lifted.bytesRead;
    final emailChange_lifted = FfiConverterOptionalEmailChange.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final emailChange = emailChange_lifted.value;
    new_offset += emailChange_lifted.bytesRead;
    final noRecoveryCode_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final noRecoveryCode = noRecoveryCode_lifted.value;
    new_offset += noRecoveryCode_lifted.bytesRead;
    final recoveryChange_lifted = FfiConverterOptionalRecoveryChange.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final recoveryChange = recoveryChange_lifted.value;
    new_offset += recoveryChange_lifted.bytesRead;
    final attach_lifted = FfiConverterOptionalAttachState.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final attach = attach_lifted.value;
    new_offset += attach_lifted.bytesRead;
    final sync__lifted = FfiConverterSyncView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final sync_ = sync__lifted.value;
    new_offset += sync__lifted.bytesRead;
    final erases_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final erases = erases_lifted.value;
    new_offset += erases_lifted.bytesRead;
    final keepUnlocked_lifted = FfiConverterOptionalBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final keepUnlocked = keepUnlocked_lifted.value;
    new_offset += keepUnlocked_lifted.bytesRead;
    final modelConsent_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final modelConsent = modelConsent_lifted.value;
    new_offset += modelConsent_lifted.bytesRead;
    return LiftRetVal(
      AccountView(
        number: number,
        email: email,
        emailRefused: emailRefused,
        changingPassword: changingPassword,
        deletion: deletion,
        emailChange: emailChange,
        noRecoveryCode: noRecoveryCode,
        recoveryChange: recoveryChange,
        attach: attach,
        sync_: sync_,
        erases: erases,
        keepUnlocked: keepUnlocked,
        modelConsent: modelConsent,
      ),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(AccountView value) {
    final total_length =
        FfiConverterString.allocationSize(value.number) +
        FfiConverterOptionalString.allocationSize(value.email) +
        FfiConverterBool.allocationSize(value.emailRefused) +
        FfiConverterBool.allocationSize(value.changingPassword) +
        FfiConverterOptionalAccountDeletion.allocationSize(value.deletion) +
        FfiConverterOptionalEmailChange.allocationSize(value.emailChange) +
        FfiConverterBool.allocationSize(value.noRecoveryCode) +
        FfiConverterOptionalRecoveryChange.allocationSize(
          value.recoveryChange,
        ) +
        FfiConverterOptionalAttachState.allocationSize(value.attach) +
        FfiConverterSyncView.allocationSize(value.sync_) +
        FfiConverterBool.allocationSize(value.erases) +
        FfiConverterOptionalBool.allocationSize(value.keepUnlocked) +
        FfiConverterBool.allocationSize(value.modelConsent) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(AccountView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.number,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.email,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.emailRefused,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.changingPassword,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalAccountDeletion.write(
      value.deletion,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalEmailChange.write(
      value.emailChange,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.noRecoveryCode,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalRecoveryChange.write(
      value.recoveryChange,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalAttachState.write(
      value.attach,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSyncView.write(
      value.sync_,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.erases,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalBool.write(
      value.keepUnlocked,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.modelConsent,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(AccountView value) {
    return FfiConverterString.allocationSize(value.number) +
        FfiConverterOptionalString.allocationSize(value.email) +
        FfiConverterBool.allocationSize(value.emailRefused) +
        FfiConverterBool.allocationSize(value.changingPassword) +
        FfiConverterOptionalAccountDeletion.allocationSize(value.deletion) +
        FfiConverterOptionalEmailChange.allocationSize(value.emailChange) +
        FfiConverterBool.allocationSize(value.noRecoveryCode) +
        FfiConverterOptionalRecoveryChange.allocationSize(
          value.recoveryChange,
        ) +
        FfiConverterOptionalAttachState.allocationSize(value.attach) +
        FfiConverterSyncView.allocationSize(value.sync_) +
        FfiConverterBool.allocationSize(value.erases) +
        FfiConverterOptionalBool.allocationSize(value.keepUnlocked) +
        FfiConverterBool.allocationSize(value.modelConsent) +
        0;
  }
}

class AllowanceView {
  final String size;
  final String left;
  final int percentUsed;
  final bool usedUp;
  final String? over;
  final int resetsAt;
  const AllowanceView({
    required this.size,
    required this.left,
    required this.percentUsed,
    required this.usedUp,
    this.over,
    required this.resetsAt,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is AllowanceView &&
          size == other.size &&
          left == other.left &&
          percentUsed == other.percentUsed &&
          usedUp == other.usedUp &&
          over == other.over &&
          resetsAt == other.resetsAt;
  @override
  get hashCode => (size, left, percentUsed, usedUp, over, resetsAt).hashCode;
}

class FfiConverterAllowanceView {
  static AllowanceView lift(RustBuffer buf) {
    return FfiConverterAllowanceView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<AllowanceView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final size_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final size = size_lifted.value;
    new_offset += size_lifted.bytesRead;
    final left_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final left = left_lifted.value;
    new_offset += left_lifted.bytesRead;
    final percentUsed_lifted = FfiConverterUInt8.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final percentUsed = percentUsed_lifted.value;
    new_offset += percentUsed_lifted.bytesRead;
    final usedUp_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final usedUp = usedUp_lifted.value;
    new_offset += usedUp_lifted.bytesRead;
    final over_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final over = over_lifted.value;
    new_offset += over_lifted.bytesRead;
    final resetsAt_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final resetsAt = resetsAt_lifted.value;
    new_offset += resetsAt_lifted.bytesRead;
    return LiftRetVal(
      AllowanceView(
        size: size,
        left: left,
        percentUsed: percentUsed,
        usedUp: usedUp,
        over: over,
        resetsAt: resetsAt,
      ),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(AllowanceView value) {
    final total_length =
        FfiConverterString.allocationSize(value.size) +
        FfiConverterString.allocationSize(value.left) +
        FfiConverterUInt8.allocationSize(value.percentUsed) +
        FfiConverterBool.allocationSize(value.usedUp) +
        FfiConverterOptionalString.allocationSize(value.over) +
        FfiConverterUInt64.allocationSize(value.resetsAt) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(AllowanceView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.size,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.left,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt8.write(
      value.percentUsed,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.usedUp,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.over,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt64.write(
      value.resetsAt,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(AllowanceView value) {
    return FfiConverterString.allocationSize(value.size) +
        FfiConverterString.allocationSize(value.left) +
        FfiConverterUInt8.allocationSize(value.percentUsed) +
        FfiConverterBool.allocationSize(value.usedUp) +
        FfiConverterOptionalString.allocationSize(value.over) +
        FfiConverterUInt64.allocationSize(value.resetsAt) +
        0;
  }
}

class AttachmentView {
  final String hash;
  final String? name;
  final String mediaType;
  final int size;
  const AttachmentView({
    required this.hash,
    this.name,
    required this.mediaType,
    required this.size,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is AttachmentView &&
          hash == other.hash &&
          name == other.name &&
          mediaType == other.mediaType &&
          size == other.size;
  @override
  get hashCode => (hash, name, mediaType, size).hashCode;
}

class FfiConverterAttachmentView {
  static AttachmentView lift(RustBuffer buf) {
    return FfiConverterAttachmentView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<AttachmentView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final hash_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final hash = hash_lifted.value;
    new_offset += hash_lifted.bytesRead;
    final name_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    final mediaType_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final mediaType = mediaType_lifted.value;
    new_offset += mediaType_lifted.bytesRead;
    final size_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final size = size_lifted.value;
    new_offset += size_lifted.bytesRead;
    return LiftRetVal(
      AttachmentView(hash: hash, name: name, mediaType: mediaType, size: size),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(AttachmentView value) {
    final total_length =
        FfiConverterString.allocationSize(value.hash) +
        FfiConverterOptionalString.allocationSize(value.name) +
        FfiConverterString.allocationSize(value.mediaType) +
        FfiConverterUInt64.allocationSize(value.size) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(AttachmentView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.hash,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.name,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.mediaType,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt64.write(
      value.size,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(AttachmentView value) {
    return FfiConverterString.allocationSize(value.hash) +
        FfiConverterOptionalString.allocationSize(value.name) +
        FfiConverterString.allocationSize(value.mediaType) +
        FfiConverterUInt64.allocationSize(value.size) +
        0;
  }
}

class Block {
  final String key;
  final int? at;
  final BlockContent content;
  const Block({required this.key, this.at, required this.content});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is Block &&
          key == other.key &&
          at == other.at &&
          content == other.content;
  @override
  get hashCode => (key, at, content).hashCode;
}

class FfiConverterBlock {
  static Block lift(RustBuffer buf) {
    return FfiConverterBlock.read(buf.asUint8List()).value;
  }

  static LiftRetVal<Block> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final key_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final key = key_lifted.value;
    new_offset += key_lifted.bytesRead;
    final at_lifted = FfiConverterOptionalUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final at = at_lifted.value;
    new_offset += at_lifted.bytesRead;
    final content_lifted = FfiConverterBlockContent.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final content = content_lifted.value;
    new_offset += content_lifted.bytesRead;
    return LiftRetVal(
      Block(key: key, at: at, content: content),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(Block value) {
    final total_length =
        FfiConverterString.allocationSize(value.key) +
        FfiConverterOptionalUInt64.allocationSize(value.at) +
        FfiConverterBlockContent.allocationSize(value.content) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(Block value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.key,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalUInt64.write(
      value.at,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBlockContent.write(
      value.content,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(Block value) {
    return FfiConverterString.allocationSize(value.key) +
        FfiConverterOptionalUInt64.allocationSize(value.at) +
        FfiConverterBlockContent.allocationSize(value.content) +
        0;
  }
}

class Branches {
  final int index;
  final int count;
  final String? previous;
  final String? next;
  const Branches({
    required this.index,
    required this.count,
    this.previous,
    this.next,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is Branches &&
          index == other.index &&
          count == other.count &&
          previous == other.previous &&
          next == other.next;
  @override
  get hashCode => (index, count, previous, next).hashCode;
}

class FfiConverterBranches {
  static Branches lift(RustBuffer buf) {
    return FfiConverterBranches.read(buf.asUint8List()).value;
  }

  static LiftRetVal<Branches> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final index_lifted = FfiConverterUInt32.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final index = index_lifted.value;
    new_offset += index_lifted.bytesRead;
    final count_lifted = FfiConverterUInt32.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final count = count_lifted.value;
    new_offset += count_lifted.bytesRead;
    final previous_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final previous = previous_lifted.value;
    new_offset += previous_lifted.bytesRead;
    final next_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final next = next_lifted.value;
    new_offset += next_lifted.bytesRead;
    return LiftRetVal(
      Branches(index: index, count: count, previous: previous, next: next),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(Branches value) {
    final total_length =
        FfiConverterUInt32.allocationSize(value.index) +
        FfiConverterUInt32.allocationSize(value.count) +
        FfiConverterOptionalString.allocationSize(value.previous) +
        FfiConverterOptionalString.allocationSize(value.next) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(Branches value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterUInt32.write(
      value.index,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt32.write(
      value.count,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.previous,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.next,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(Branches value) {
    return FfiConverterUInt32.allocationSize(value.index) +
        FfiConverterUInt32.allocationSize(value.count) +
        FfiConverterOptionalString.allocationSize(value.previous) +
        FfiConverterOptionalString.allocationSize(value.next) +
        0;
  }
}

class CanView {
  final PlanAction plan;
  final List<PayMethod> planBy;
  final List<PayMethod> topUpBy;
  final bool connectWallet;
  const CanView({
    required this.plan,
    required this.planBy,
    required this.topUpBy,
    required this.connectWallet,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is CanView &&
          plan == other.plan &&
          _uniffiDeepEquals(planBy, other.planBy) &&
          _uniffiDeepEquals(topUpBy, other.topUpBy) &&
          connectWallet == other.connectWallet;
  @override
  get hashCode => (
    plan,
    _uniffiDeepHash(planBy),
    _uniffiDeepHash(topUpBy),
    connectWallet,
  ).hashCode;
}

class FfiConverterCanView {
  static CanView lift(RustBuffer buf) {
    return FfiConverterCanView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<CanView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final plan_lifted = FfiConverterPlanAction.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final plan = plan_lifted.value;
    new_offset += plan_lifted.bytesRead;
    final planBy_lifted = FfiConverterSequencePayMethod.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final planBy = planBy_lifted.value;
    new_offset += planBy_lifted.bytesRead;
    final topUpBy_lifted = FfiConverterSequencePayMethod.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final topUpBy = topUpBy_lifted.value;
    new_offset += topUpBy_lifted.bytesRead;
    final connectWallet_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final connectWallet = connectWallet_lifted.value;
    new_offset += connectWallet_lifted.bytesRead;
    return LiftRetVal(
      CanView(
        plan: plan,
        planBy: planBy,
        topUpBy: topUpBy,
        connectWallet: connectWallet,
      ),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(CanView value) {
    final total_length =
        FfiConverterPlanAction.allocationSize(value.plan) +
        FfiConverterSequencePayMethod.allocationSize(value.planBy) +
        FfiConverterSequencePayMethod.allocationSize(value.topUpBy) +
        FfiConverterBool.allocationSize(value.connectWallet) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(CanView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterPlanAction.write(
      value.plan,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequencePayMethod.write(
      value.planBy,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequencePayMethod.write(
      value.topUpBy,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.connectWallet,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(CanView value) {
    return FfiConverterPlanAction.allocationSize(value.plan) +
        FfiConverterSequencePayMethod.allocationSize(value.planBy) +
        FfiConverterSequencePayMethod.allocationSize(value.topUpBy) +
        FfiConverterBool.allocationSize(value.connectWallet) +
        0;
  }
}

class ChangeView {
  final ChangeAuthor by;
  final int at;
  const ChangeView({required this.by, required this.at});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ChangeView && by == other.by && at == other.at;
  @override
  get hashCode => (by, at).hashCode;
}

class FfiConverterChangeView {
  static ChangeView lift(RustBuffer buf) {
    return FfiConverterChangeView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ChangeView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final by_lifted = FfiConverterChangeAuthor.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final by = by_lifted.value;
    new_offset += by_lifted.bytesRead;
    final at_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final at = at_lifted.value;
    new_offset += at_lifted.bytesRead;
    return LiftRetVal(
      ChangeView(by: by, at: at),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(ChangeView value) {
    final total_length =
        FfiConverterChangeAuthor.allocationSize(value.by) +
        FfiConverterUInt64.allocationSize(value.at) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(ChangeView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterChangeAuthor.write(
      value.by,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt64.write(
      value.at,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(ChangeView value) {
    return FfiConverterChangeAuthor.allocationSize(value.by) +
        FfiConverterUInt64.allocationSize(value.at) +
        0;
  }
}

class ChatSummary {
  final String id;
  final String home;
  final String title;
  final int updatedAt;
  final RunView run;
  final bool pending;
  final bool held;
  const ChatSummary({
    required this.id,
    required this.home,
    required this.title,
    required this.updatedAt,
    required this.run,
    required this.pending,
    required this.held,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ChatSummary &&
          id == other.id &&
          home == other.home &&
          title == other.title &&
          updatedAt == other.updatedAt &&
          run == other.run &&
          pending == other.pending &&
          held == other.held;
  @override
  get hashCode => (id, home, title, updatedAt, run, pending, held).hashCode;
}

class FfiConverterChatSummary {
  static ChatSummary lift(RustBuffer buf) {
    return FfiConverterChatSummary.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ChatSummary> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final id_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final id = id_lifted.value;
    new_offset += id_lifted.bytesRead;
    final home_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final home = home_lifted.value;
    new_offset += home_lifted.bytesRead;
    final title_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final title = title_lifted.value;
    new_offset += title_lifted.bytesRead;
    final updatedAt_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final updatedAt = updatedAt_lifted.value;
    new_offset += updatedAt_lifted.bytesRead;
    final run_lifted = FfiConverterRunView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final run = run_lifted.value;
    new_offset += run_lifted.bytesRead;
    final pending_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final pending = pending_lifted.value;
    new_offset += pending_lifted.bytesRead;
    final held_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final held = held_lifted.value;
    new_offset += held_lifted.bytesRead;
    return LiftRetVal(
      ChatSummary(
        id: id,
        home: home,
        title: title,
        updatedAt: updatedAt,
        run: run,
        pending: pending,
        held: held,
      ),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(ChatSummary value) {
    final total_length =
        FfiConverterString.allocationSize(value.id) +
        FfiConverterString.allocationSize(value.home) +
        FfiConverterString.allocationSize(value.title) +
        FfiConverterUInt64.allocationSize(value.updatedAt) +
        FfiConverterRunView.allocationSize(value.run) +
        FfiConverterBool.allocationSize(value.pending) +
        FfiConverterBool.allocationSize(value.held) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(ChatSummary value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.id,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.home,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.title,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt64.write(
      value.updatedAt,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterRunView.write(
      value.run,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.pending,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.held,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(ChatSummary value) {
    return FfiConverterString.allocationSize(value.id) +
        FfiConverterString.allocationSize(value.home) +
        FfiConverterString.allocationSize(value.title) +
        FfiConverterUInt64.allocationSize(value.updatedAt) +
        FfiConverterRunView.allocationSize(value.run) +
        FfiConverterBool.allocationSize(value.pending) +
        FfiConverterBool.allocationSize(value.held) +
        0;
  }
}

class ChatView {
  final String id;
  final String home;
  final String title;
  final String? model;
  final RunView run;
  final int? waitingSince;
  final bool modelQuiet;
  final bool pending;
  final bool held;
  final bool browser;
  const ChatView({
    required this.id,
    required this.home,
    required this.title,
    this.model,
    required this.run,
    this.waitingSince,
    required this.modelQuiet,
    required this.pending,
    required this.held,
    required this.browser,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ChatView &&
          id == other.id &&
          home == other.home &&
          title == other.title &&
          model == other.model &&
          run == other.run &&
          waitingSince == other.waitingSince &&
          modelQuiet == other.modelQuiet &&
          pending == other.pending &&
          held == other.held &&
          browser == other.browser;
  @override
  get hashCode => (
    id,
    home,
    title,
    model,
    run,
    waitingSince,
    modelQuiet,
    pending,
    held,
    browser,
  ).hashCode;
}

class FfiConverterChatView {
  static ChatView lift(RustBuffer buf) {
    return FfiConverterChatView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ChatView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final id_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final id = id_lifted.value;
    new_offset += id_lifted.bytesRead;
    final home_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final home = home_lifted.value;
    new_offset += home_lifted.bytesRead;
    final title_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final title = title_lifted.value;
    new_offset += title_lifted.bytesRead;
    final model_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final model = model_lifted.value;
    new_offset += model_lifted.bytesRead;
    final run_lifted = FfiConverterRunView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final run = run_lifted.value;
    new_offset += run_lifted.bytesRead;
    final waitingSince_lifted = FfiConverterOptionalUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final waitingSince = waitingSince_lifted.value;
    new_offset += waitingSince_lifted.bytesRead;
    final modelQuiet_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final modelQuiet = modelQuiet_lifted.value;
    new_offset += modelQuiet_lifted.bytesRead;
    final pending_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final pending = pending_lifted.value;
    new_offset += pending_lifted.bytesRead;
    final held_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final held = held_lifted.value;
    new_offset += held_lifted.bytesRead;
    final browser_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final browser = browser_lifted.value;
    new_offset += browser_lifted.bytesRead;
    return LiftRetVal(
      ChatView(
        id: id,
        home: home,
        title: title,
        model: model,
        run: run,
        waitingSince: waitingSince,
        modelQuiet: modelQuiet,
        pending: pending,
        held: held,
        browser: browser,
      ),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(ChatView value) {
    final total_length =
        FfiConverterString.allocationSize(value.id) +
        FfiConverterString.allocationSize(value.home) +
        FfiConverterString.allocationSize(value.title) +
        FfiConverterOptionalString.allocationSize(value.model) +
        FfiConverterRunView.allocationSize(value.run) +
        FfiConverterOptionalUInt64.allocationSize(value.waitingSince) +
        FfiConverterBool.allocationSize(value.modelQuiet) +
        FfiConverterBool.allocationSize(value.pending) +
        FfiConverterBool.allocationSize(value.held) +
        FfiConverterBool.allocationSize(value.browser) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(ChatView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.id,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.home,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.title,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.model,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterRunView.write(
      value.run,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalUInt64.write(
      value.waitingSince,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.modelQuiet,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.pending,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.held,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.browser,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(ChatView value) {
    return FfiConverterString.allocationSize(value.id) +
        FfiConverterString.allocationSize(value.home) +
        FfiConverterString.allocationSize(value.title) +
        FfiConverterOptionalString.allocationSize(value.model) +
        FfiConverterRunView.allocationSize(value.run) +
        FfiConverterOptionalUInt64.allocationSize(value.waitingSince) +
        FfiConverterBool.allocationSize(value.modelQuiet) +
        FfiConverterBool.allocationSize(value.pending) +
        FfiConverterBool.allocationSize(value.held) +
        FfiConverterBool.allocationSize(value.browser) +
        0;
  }
}

class ComebackView {
  final int months;
  final String price;
  final int paidUntil;
  final int breaksAt;
  const ComebackView({
    required this.months,
    required this.price,
    required this.paidUntil,
    required this.breaksAt,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ComebackView &&
          months == other.months &&
          price == other.price &&
          paidUntil == other.paidUntil &&
          breaksAt == other.breaksAt;
  @override
  get hashCode => (months, price, paidUntil, breaksAt).hashCode;
}

class FfiConverterComebackView {
  static ComebackView lift(RustBuffer buf) {
    return FfiConverterComebackView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ComebackView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final months_lifted = FfiConverterUInt32.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final months = months_lifted.value;
    new_offset += months_lifted.bytesRead;
    final price_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final price = price_lifted.value;
    new_offset += price_lifted.bytesRead;
    final paidUntil_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final paidUntil = paidUntil_lifted.value;
    new_offset += paidUntil_lifted.bytesRead;
    final breaksAt_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final breaksAt = breaksAt_lifted.value;
    new_offset += breaksAt_lifted.bytesRead;
    return LiftRetVal(
      ComebackView(
        months: months,
        price: price,
        paidUntil: paidUntil,
        breaksAt: breaksAt,
      ),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(ComebackView value) {
    final total_length =
        FfiConverterUInt32.allocationSize(value.months) +
        FfiConverterString.allocationSize(value.price) +
        FfiConverterUInt64.allocationSize(value.paidUntil) +
        FfiConverterUInt64.allocationSize(value.breaksAt) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(ComebackView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterUInt32.write(
      value.months,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.price,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt64.write(
      value.paidUntil,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt64.write(
      value.breaksAt,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(ComebackView value) {
    return FfiConverterUInt32.allocationSize(value.months) +
        FfiConverterString.allocationSize(value.price) +
        FfiConverterUInt64.allocationSize(value.paidUntil) +
        FfiConverterUInt64.allocationSize(value.breaksAt) +
        0;
  }
}

class ConfirmView {
  final String title;
  final String body;
  final String action;
  const ConfirmView({
    required this.title,
    required this.body,
    required this.action,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ConfirmView &&
          title == other.title &&
          body == other.body &&
          action == other.action;
  @override
  get hashCode => (title, body, action).hashCode;
}

class FfiConverterConfirmView {
  static ConfirmView lift(RustBuffer buf) {
    return FfiConverterConfirmView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ConfirmView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final title_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final title = title_lifted.value;
    new_offset += title_lifted.bytesRead;
    final body_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final body = body_lifted.value;
    new_offset += body_lifted.bytesRead;
    final action_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final action = action_lifted.value;
    new_offset += action_lifted.bytesRead;
    return LiftRetVal(
      ConfirmView(title: title, body: body, action: action),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(ConfirmView value) {
    final total_length =
        FfiConverterString.allocationSize(value.title) +
        FfiConverterString.allocationSize(value.body) +
        FfiConverterString.allocationSize(value.action) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(ConfirmView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.title,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.body,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.action,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(ConfirmView value) {
    return FfiConverterString.allocationSize(value.title) +
        FfiConverterString.allocationSize(value.body) +
        FfiConverterString.allocationSize(value.action) +
        0;
  }
}

class ConnectFlowView {
  final ConnectionProvider provider;
  final List<Grant> grants;
  final ConnectState state;
  const ConnectFlowView({
    required this.provider,
    required this.grants,
    required this.state,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ConnectFlowView &&
          provider == other.provider &&
          _uniffiDeepEquals(grants, other.grants) &&
          state == other.state;
  @override
  get hashCode => (provider, _uniffiDeepHash(grants), state).hashCode;
}

class FfiConverterConnectFlowView {
  static ConnectFlowView lift(RustBuffer buf) {
    return FfiConverterConnectFlowView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ConnectFlowView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final provider_lifted = FfiConverterConnectionProvider.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final provider = provider_lifted.value;
    new_offset += provider_lifted.bytesRead;
    final grants_lifted = FfiConverterSequenceGrant.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final grants = grants_lifted.value;
    new_offset += grants_lifted.bytesRead;
    final state_lifted = FfiConverterConnectState.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final state = state_lifted.value;
    new_offset += state_lifted.bytesRead;
    return LiftRetVal(
      ConnectFlowView(provider: provider, grants: grants, state: state),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(ConnectFlowView value) {
    final total_length =
        FfiConverterConnectionProvider.allocationSize(value.provider) +
        FfiConverterSequenceGrant.allocationSize(value.grants) +
        FfiConverterConnectState.allocationSize(value.state) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(ConnectFlowView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterConnectionProvider.write(
      value.provider,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceGrant.write(
      value.grants,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterConnectState.write(
      value.state,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(ConnectFlowView value) {
    return FfiConverterConnectionProvider.allocationSize(value.provider) +
        FfiConverterSequenceGrant.allocationSize(value.grants) +
        FfiConverterConnectState.allocationSize(value.state) +
        0;
  }
}

class ConnectView {
  final ConnectBy by;
  final ConnectState state;
  const ConnectView({required this.by, required this.state});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ConnectView && by == other.by && state == other.state;
  @override
  get hashCode => (by, state).hashCode;
}

class FfiConverterConnectView {
  static ConnectView lift(RustBuffer buf) {
    return FfiConverterConnectView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ConnectView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final by_lifted = FfiConverterConnectBy.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final by = by_lifted.value;
    new_offset += by_lifted.bytesRead;
    final state_lifted = FfiConverterConnectState.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final state = state_lifted.value;
    new_offset += state_lifted.bytesRead;
    return LiftRetVal(
      ConnectView(by: by, state: state),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(ConnectView value) {
    final total_length =
        FfiConverterConnectBy.allocationSize(value.by) +
        FfiConverterConnectState.allocationSize(value.state) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(ConnectView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterConnectBy.write(
      value.by,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterConnectState.write(
      value.state,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(ConnectView value) {
    return FfiConverterConnectBy.allocationSize(value.by) +
        FfiConverterConnectState.allocationSize(value.state) +
        0;
  }
}

class ConnectableProvider {
  final ConnectionProvider provider;
  final List<Grant> grants;
  const ConnectableProvider({required this.provider, required this.grants});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ConnectableProvider &&
          provider == other.provider &&
          _uniffiDeepEquals(grants, other.grants);
  @override
  get hashCode => (provider, _uniffiDeepHash(grants)).hashCode;
}

class FfiConverterConnectableProvider {
  static ConnectableProvider lift(RustBuffer buf) {
    return FfiConverterConnectableProvider.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ConnectableProvider> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final provider_lifted = FfiConverterConnectionProvider.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final provider = provider_lifted.value;
    new_offset += provider_lifted.bytesRead;
    final grants_lifted = FfiConverterSequenceGrant.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final grants = grants_lifted.value;
    new_offset += grants_lifted.bytesRead;
    return LiftRetVal(
      ConnectableProvider(provider: provider, grants: grants),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(ConnectableProvider value) {
    final total_length =
        FfiConverterConnectionProvider.allocationSize(value.provider) +
        FfiConverterSequenceGrant.allocationSize(value.grants) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(ConnectableProvider value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterConnectionProvider.write(
      value.provider,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceGrant.write(
      value.grants,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(ConnectableProvider value) {
    return FfiConverterConnectionProvider.allocationSize(value.provider) +
        FfiConverterSequenceGrant.allocationSize(value.grants) +
        0;
  }
}

class ConnectionView {
  final String id;
  final ConnectionProvider provider;
  final String address;
  final List<Grant> grants;
  final ConnectionState state;
  final List<String> alsoOn;
  final String? revokeAt;
  const ConnectionView({
    required this.id,
    required this.provider,
    required this.address,
    required this.grants,
    required this.state,
    required this.alsoOn,
    this.revokeAt,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ConnectionView &&
          id == other.id &&
          provider == other.provider &&
          address == other.address &&
          _uniffiDeepEquals(grants, other.grants) &&
          state == other.state &&
          _uniffiDeepEquals(alsoOn, other.alsoOn) &&
          revokeAt == other.revokeAt;
  @override
  get hashCode => (
    id,
    provider,
    address,
    _uniffiDeepHash(grants),
    state,
    _uniffiDeepHash(alsoOn),
    revokeAt,
  ).hashCode;
}

class FfiConverterConnectionView {
  static ConnectionView lift(RustBuffer buf) {
    return FfiConverterConnectionView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ConnectionView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final id_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final id = id_lifted.value;
    new_offset += id_lifted.bytesRead;
    final provider_lifted = FfiConverterConnectionProvider.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final provider = provider_lifted.value;
    new_offset += provider_lifted.bytesRead;
    final address_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final address = address_lifted.value;
    new_offset += address_lifted.bytesRead;
    final grants_lifted = FfiConverterSequenceGrant.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final grants = grants_lifted.value;
    new_offset += grants_lifted.bytesRead;
    final state_lifted = FfiConverterConnectionState.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final state = state_lifted.value;
    new_offset += state_lifted.bytesRead;
    final alsoOn_lifted = FfiConverterSequenceString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final alsoOn = alsoOn_lifted.value;
    new_offset += alsoOn_lifted.bytesRead;
    final revokeAt_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final revokeAt = revokeAt_lifted.value;
    new_offset += revokeAt_lifted.bytesRead;
    return LiftRetVal(
      ConnectionView(
        id: id,
        provider: provider,
        address: address,
        grants: grants,
        state: state,
        alsoOn: alsoOn,
        revokeAt: revokeAt,
      ),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(ConnectionView value) {
    final total_length =
        FfiConverterString.allocationSize(value.id) +
        FfiConverterConnectionProvider.allocationSize(value.provider) +
        FfiConverterString.allocationSize(value.address) +
        FfiConverterSequenceGrant.allocationSize(value.grants) +
        FfiConverterConnectionState.allocationSize(value.state) +
        FfiConverterSequenceString.allocationSize(value.alsoOn) +
        FfiConverterOptionalString.allocationSize(value.revokeAt) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(ConnectionView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.id,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterConnectionProvider.write(
      value.provider,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.address,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceGrant.write(
      value.grants,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterConnectionState.write(
      value.state,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceString.write(
      value.alsoOn,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.revokeAt,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(ConnectionView value) {
    return FfiConverterString.allocationSize(value.id) +
        FfiConverterConnectionProvider.allocationSize(value.provider) +
        FfiConverterString.allocationSize(value.address) +
        FfiConverterSequenceGrant.allocationSize(value.grants) +
        FfiConverterConnectionState.allocationSize(value.state) +
        FfiConverterSequenceString.allocationSize(value.alsoOn) +
        FfiConverterOptionalString.allocationSize(value.revokeAt) +
        0;
  }
}

class CreditEntryView {
  final CreditKind kind;
  final int at;
  final bool day;
  final int micro;
  final String? amount;
  final String? paid;
  final PeriodView? period;
  final DrawnFrom? from;
  final String? owed;
  final String? note;
  const CreditEntryView({
    required this.kind,
    required this.at,
    required this.day,
    required this.micro,
    this.amount,
    this.paid,
    this.period,
    this.from,
    this.owed,
    this.note,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is CreditEntryView &&
          kind == other.kind &&
          at == other.at &&
          day == other.day &&
          micro == other.micro &&
          amount == other.amount &&
          paid == other.paid &&
          period == other.period &&
          from == other.from &&
          owed == other.owed &&
          note == other.note;
  @override
  get hashCode =>
      (kind, at, day, micro, amount, paid, period, from, owed, note).hashCode;
}

class FfiConverterCreditEntryView {
  static CreditEntryView lift(RustBuffer buf) {
    return FfiConverterCreditEntryView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<CreditEntryView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final kind_lifted = FfiConverterCreditKind.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final kind = kind_lifted.value;
    new_offset += kind_lifted.bytesRead;
    final at_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final at = at_lifted.value;
    new_offset += at_lifted.bytesRead;
    final day_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final day = day_lifted.value;
    new_offset += day_lifted.bytesRead;
    final micro_lifted = FfiConverterInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final micro = micro_lifted.value;
    new_offset += micro_lifted.bytesRead;
    final amount_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final amount = amount_lifted.value;
    new_offset += amount_lifted.bytesRead;
    final paid_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final paid = paid_lifted.value;
    new_offset += paid_lifted.bytesRead;
    final period_lifted = FfiConverterOptionalPeriodView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final period = period_lifted.value;
    new_offset += period_lifted.bytesRead;
    final from_lifted = FfiConverterOptionalDrawnFrom.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final from = from_lifted.value;
    new_offset += from_lifted.bytesRead;
    final owed_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final owed = owed_lifted.value;
    new_offset += owed_lifted.bytesRead;
    final note_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final note = note_lifted.value;
    new_offset += note_lifted.bytesRead;
    return LiftRetVal(
      CreditEntryView(
        kind: kind,
        at: at,
        day: day,
        micro: micro,
        amount: amount,
        paid: paid,
        period: period,
        from: from,
        owed: owed,
        note: note,
      ),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(CreditEntryView value) {
    final total_length =
        FfiConverterCreditKind.allocationSize(value.kind) +
        FfiConverterUInt64.allocationSize(value.at) +
        FfiConverterBool.allocationSize(value.day) +
        FfiConverterInt64.allocationSize(value.micro) +
        FfiConverterOptionalString.allocationSize(value.amount) +
        FfiConverterOptionalString.allocationSize(value.paid) +
        FfiConverterOptionalPeriodView.allocationSize(value.period) +
        FfiConverterOptionalDrawnFrom.allocationSize(value.from) +
        FfiConverterOptionalString.allocationSize(value.owed) +
        FfiConverterOptionalString.allocationSize(value.note) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(CreditEntryView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterCreditKind.write(
      value.kind,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt64.write(
      value.at,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.day,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterInt64.write(
      value.micro,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.amount,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.paid,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalPeriodView.write(
      value.period,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalDrawnFrom.write(
      value.from,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.owed,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.note,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(CreditEntryView value) {
    return FfiConverterCreditKind.allocationSize(value.kind) +
        FfiConverterUInt64.allocationSize(value.at) +
        FfiConverterBool.allocationSize(value.day) +
        FfiConverterInt64.allocationSize(value.micro) +
        FfiConverterOptionalString.allocationSize(value.amount) +
        FfiConverterOptionalString.allocationSize(value.paid) +
        FfiConverterOptionalPeriodView.allocationSize(value.period) +
        FfiConverterOptionalDrawnFrom.allocationSize(value.from) +
        FfiConverterOptionalString.allocationSize(value.owed) +
        FfiConverterOptionalString.allocationSize(value.note) +
        0;
  }
}

class CreditHistoryView {
  final CreditsView? credits;
  final List<CreditEntryView> entries;
  final bool more;
  final bool loading;
  final ErrorView? error;
  const CreditHistoryView({
    this.credits,
    required this.entries,
    required this.more,
    required this.loading,
    this.error,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is CreditHistoryView &&
          credits == other.credits &&
          _uniffiDeepEquals(entries, other.entries) &&
          more == other.more &&
          loading == other.loading &&
          error == other.error;
  @override
  get hashCode =>
      (credits, _uniffiDeepHash(entries), more, loading, error).hashCode;
}

class FfiConverterCreditHistoryView {
  static CreditHistoryView lift(RustBuffer buf) {
    return FfiConverterCreditHistoryView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<CreditHistoryView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final credits_lifted = FfiConverterOptionalCreditsView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final credits = credits_lifted.value;
    new_offset += credits_lifted.bytesRead;
    final entries_lifted = FfiConverterSequenceCreditEntryView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final entries = entries_lifted.value;
    new_offset += entries_lifted.bytesRead;
    final more_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final more = more_lifted.value;
    new_offset += more_lifted.bytesRead;
    final loading_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final loading = loading_lifted.value;
    new_offset += loading_lifted.bytesRead;
    final error_lifted = FfiConverterOptionalErrorView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final error = error_lifted.value;
    new_offset += error_lifted.bytesRead;
    return LiftRetVal(
      CreditHistoryView(
        credits: credits,
        entries: entries,
        more: more,
        loading: loading,
        error: error,
      ),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(CreditHistoryView value) {
    final total_length =
        FfiConverterOptionalCreditsView.allocationSize(value.credits) +
        FfiConverterSequenceCreditEntryView.allocationSize(value.entries) +
        FfiConverterBool.allocationSize(value.more) +
        FfiConverterBool.allocationSize(value.loading) +
        FfiConverterOptionalErrorView.allocationSize(value.error) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(CreditHistoryView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterOptionalCreditsView.write(
      value.credits,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceCreditEntryView.write(
      value.entries,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.more,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.loading,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalErrorView.write(
      value.error,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(CreditHistoryView value) {
    return FfiConverterOptionalCreditsView.allocationSize(value.credits) +
        FfiConverterSequenceCreditEntryView.allocationSize(value.entries) +
        FfiConverterBool.allocationSize(value.more) +
        FfiConverterBool.allocationSize(value.loading) +
        FfiConverterOptionalErrorView.allocationSize(value.error) +
        0;
  }
}

class CreditsView {
  final int balanceMicro;
  final String balance;
  final String spendable;
  final String? spendableFrom;
  final bool outOfCredit;
  final WhyOut? whyOut;
  final String? whyOutMessage;
  final PlanView? plan;
  final WalletView? wallet;
  final ConnectView? connect;
  final CanView can;
  final OfferView offer;
  final PaymentView? payment;
  final PortalView? portal;
  const CreditsView({
    required this.balanceMicro,
    required this.balance,
    required this.spendable,
    this.spendableFrom,
    required this.outOfCredit,
    this.whyOut,
    this.whyOutMessage,
    this.plan,
    this.wallet,
    this.connect,
    required this.can,
    required this.offer,
    this.payment,
    this.portal,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is CreditsView &&
          balanceMicro == other.balanceMicro &&
          balance == other.balance &&
          spendable == other.spendable &&
          spendableFrom == other.spendableFrom &&
          outOfCredit == other.outOfCredit &&
          whyOut == other.whyOut &&
          whyOutMessage == other.whyOutMessage &&
          plan == other.plan &&
          wallet == other.wallet &&
          connect == other.connect &&
          can == other.can &&
          offer == other.offer &&
          payment == other.payment &&
          portal == other.portal;
  @override
  get hashCode => (
    balanceMicro,
    balance,
    spendable,
    spendableFrom,
    outOfCredit,
    whyOut,
    whyOutMessage,
    plan,
    wallet,
    connect,
    can,
    offer,
    payment,
    portal,
  ).hashCode;
}

class FfiConverterCreditsView {
  static CreditsView lift(RustBuffer buf) {
    return FfiConverterCreditsView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<CreditsView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final balanceMicro_lifted = FfiConverterInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final balanceMicro = balanceMicro_lifted.value;
    new_offset += balanceMicro_lifted.bytesRead;
    final balance_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final balance = balance_lifted.value;
    new_offset += balance_lifted.bytesRead;
    final spendable_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final spendable = spendable_lifted.value;
    new_offset += spendable_lifted.bytesRead;
    final spendableFrom_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final spendableFrom = spendableFrom_lifted.value;
    new_offset += spendableFrom_lifted.bytesRead;
    final outOfCredit_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final outOfCredit = outOfCredit_lifted.value;
    new_offset += outOfCredit_lifted.bytesRead;
    final whyOut_lifted = FfiConverterOptionalWhyOut.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final whyOut = whyOut_lifted.value;
    new_offset += whyOut_lifted.bytesRead;
    final whyOutMessage_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final whyOutMessage = whyOutMessage_lifted.value;
    new_offset += whyOutMessage_lifted.bytesRead;
    final plan_lifted = FfiConverterOptionalPlanView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final plan = plan_lifted.value;
    new_offset += plan_lifted.bytesRead;
    final wallet_lifted = FfiConverterOptionalWalletView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final wallet = wallet_lifted.value;
    new_offset += wallet_lifted.bytesRead;
    final connect_lifted = FfiConverterOptionalConnectView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final connect = connect_lifted.value;
    new_offset += connect_lifted.bytesRead;
    final can_lifted = FfiConverterCanView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final can = can_lifted.value;
    new_offset += can_lifted.bytesRead;
    final offer_lifted = FfiConverterOfferView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final offer = offer_lifted.value;
    new_offset += offer_lifted.bytesRead;
    final payment_lifted = FfiConverterOptionalPaymentView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final payment = payment_lifted.value;
    new_offset += payment_lifted.bytesRead;
    final portal_lifted = FfiConverterOptionalPortalView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final portal = portal_lifted.value;
    new_offset += portal_lifted.bytesRead;
    return LiftRetVal(
      CreditsView(
        balanceMicro: balanceMicro,
        balance: balance,
        spendable: spendable,
        spendableFrom: spendableFrom,
        outOfCredit: outOfCredit,
        whyOut: whyOut,
        whyOutMessage: whyOutMessage,
        plan: plan,
        wallet: wallet,
        connect: connect,
        can: can,
        offer: offer,
        payment: payment,
        portal: portal,
      ),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(CreditsView value) {
    final total_length =
        FfiConverterInt64.allocationSize(value.balanceMicro) +
        FfiConverterString.allocationSize(value.balance) +
        FfiConverterString.allocationSize(value.spendable) +
        FfiConverterOptionalString.allocationSize(value.spendableFrom) +
        FfiConverterBool.allocationSize(value.outOfCredit) +
        FfiConverterOptionalWhyOut.allocationSize(value.whyOut) +
        FfiConverterOptionalString.allocationSize(value.whyOutMessage) +
        FfiConverterOptionalPlanView.allocationSize(value.plan) +
        FfiConverterOptionalWalletView.allocationSize(value.wallet) +
        FfiConverterOptionalConnectView.allocationSize(value.connect) +
        FfiConverterCanView.allocationSize(value.can) +
        FfiConverterOfferView.allocationSize(value.offer) +
        FfiConverterOptionalPaymentView.allocationSize(value.payment) +
        FfiConverterOptionalPortalView.allocationSize(value.portal) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(CreditsView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterInt64.write(
      value.balanceMicro,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.balance,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.spendable,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.spendableFrom,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.outOfCredit,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalWhyOut.write(
      value.whyOut,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.whyOutMessage,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalPlanView.write(
      value.plan,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalWalletView.write(
      value.wallet,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalConnectView.write(
      value.connect,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterCanView.write(
      value.can,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOfferView.write(
      value.offer,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalPaymentView.write(
      value.payment,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalPortalView.write(
      value.portal,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(CreditsView value) {
    return FfiConverterInt64.allocationSize(value.balanceMicro) +
        FfiConverterString.allocationSize(value.balance) +
        FfiConverterString.allocationSize(value.spendable) +
        FfiConverterOptionalString.allocationSize(value.spendableFrom) +
        FfiConverterBool.allocationSize(value.outOfCredit) +
        FfiConverterOptionalWhyOut.allocationSize(value.whyOut) +
        FfiConverterOptionalString.allocationSize(value.whyOutMessage) +
        FfiConverterOptionalPlanView.allocationSize(value.plan) +
        FfiConverterOptionalWalletView.allocationSize(value.wallet) +
        FfiConverterOptionalConnectView.allocationSize(value.connect) +
        FfiConverterCanView.allocationSize(value.can) +
        FfiConverterOfferView.allocationSize(value.offer) +
        FfiConverterOptionalPaymentView.allocationSize(value.payment) +
        FfiConverterOptionalPortalView.allocationSize(value.portal) +
        0;
  }
}

class DeletionView {
  final String warning;
  final DeletionState? state;
  const DeletionView({required this.warning, this.state});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is DeletionView && warning == other.warning && state == other.state;
  @override
  get hashCode => (warning, state).hashCode;
}

class FfiConverterDeletionView {
  static DeletionView lift(RustBuffer buf) {
    return FfiConverterDeletionView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<DeletionView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final warning_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final warning = warning_lifted.value;
    new_offset += warning_lifted.bytesRead;
    final state_lifted = FfiConverterOptionalDeletionState.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final state = state_lifted.value;
    new_offset += state_lifted.bytesRead;
    return LiftRetVal(
      DeletionView(warning: warning, state: state),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(DeletionView value) {
    final total_length =
        FfiConverterString.allocationSize(value.warning) +
        FfiConverterOptionalDeletionState.allocationSize(value.state) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(DeletionView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.warning,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalDeletionState.write(
      value.state,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(DeletionView value) {
    return FfiConverterString.allocationSize(value.warning) +
        FfiConverterOptionalDeletionState.allocationSize(value.state) +
        0;
  }
}

class DiskView {
  final String label;
  final String usage;
  final String used;
  final String total;
  final int usedBytes;
  final int totalBytes;
  final double fraction;
  final DiskWarningView? warning;
  const DiskView({
    required this.label,
    required this.usage,
    required this.used,
    required this.total,
    required this.usedBytes,
    required this.totalBytes,
    required this.fraction,
    this.warning,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is DiskView &&
          label == other.label &&
          usage == other.usage &&
          used == other.used &&
          total == other.total &&
          usedBytes == other.usedBytes &&
          totalBytes == other.totalBytes &&
          fraction == other.fraction &&
          warning == other.warning;
  @override
  get hashCode => (
    label,
    usage,
    used,
    total,
    usedBytes,
    totalBytes,
    fraction,
    warning,
  ).hashCode;
}

class FfiConverterDiskView {
  static DiskView lift(RustBuffer buf) {
    return FfiConverterDiskView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<DiskView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final label_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final label = label_lifted.value;
    new_offset += label_lifted.bytesRead;
    final usage_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final usage = usage_lifted.value;
    new_offset += usage_lifted.bytesRead;
    final used_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final used = used_lifted.value;
    new_offset += used_lifted.bytesRead;
    final total_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final total = total_lifted.value;
    new_offset += total_lifted.bytesRead;
    final usedBytes_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final usedBytes = usedBytes_lifted.value;
    new_offset += usedBytes_lifted.bytesRead;
    final totalBytes_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final totalBytes = totalBytes_lifted.value;
    new_offset += totalBytes_lifted.bytesRead;
    final fraction_lifted = FfiConverterDouble64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final fraction = fraction_lifted.value;
    new_offset += fraction_lifted.bytesRead;
    final warning_lifted = FfiConverterOptionalDiskWarningView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final warning = warning_lifted.value;
    new_offset += warning_lifted.bytesRead;
    return LiftRetVal(
      DiskView(
        label: label,
        usage: usage,
        used: used,
        total: total,
        usedBytes: usedBytes,
        totalBytes: totalBytes,
        fraction: fraction,
        warning: warning,
      ),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(DiskView value) {
    final total_length =
        FfiConverterString.allocationSize(value.label) +
        FfiConverterString.allocationSize(value.usage) +
        FfiConverterString.allocationSize(value.used) +
        FfiConverterString.allocationSize(value.total) +
        FfiConverterUInt64.allocationSize(value.usedBytes) +
        FfiConverterUInt64.allocationSize(value.totalBytes) +
        FfiConverterDouble64.allocationSize(value.fraction) +
        FfiConverterOptionalDiskWarningView.allocationSize(value.warning) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(DiskView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.label,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.usage,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.used,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.total,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt64.write(
      value.usedBytes,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt64.write(
      value.totalBytes,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterDouble64.write(
      value.fraction,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalDiskWarningView.write(
      value.warning,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(DiskView value) {
    return FfiConverterString.allocationSize(value.label) +
        FfiConverterString.allocationSize(value.usage) +
        FfiConverterString.allocationSize(value.used) +
        FfiConverterString.allocationSize(value.total) +
        FfiConverterUInt64.allocationSize(value.usedBytes) +
        FfiConverterUInt64.allocationSize(value.totalBytes) +
        FfiConverterDouble64.allocationSize(value.fraction) +
        FfiConverterOptionalDiskWarningView.allocationSize(value.warning) +
        0;
  }
}

class DiskWarningView {
  final String title;
  final String body;
  const DiskWarningView({required this.title, required this.body});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is DiskWarningView && title == other.title && body == other.body;
  @override
  get hashCode => (title, body).hashCode;
}

class FfiConverterDiskWarningView {
  static DiskWarningView lift(RustBuffer buf) {
    return FfiConverterDiskWarningView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<DiskWarningView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final title_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final title = title_lifted.value;
    new_offset += title_lifted.bytesRead;
    final body_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final body = body_lifted.value;
    new_offset += body_lifted.bytesRead;
    return LiftRetVal(
      DiskWarningView(title: title, body: body),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(DiskWarningView value) {
    final total_length =
        FfiConverterString.allocationSize(value.title) +
        FfiConverterString.allocationSize(value.body) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(DiskWarningView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.title,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.body,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(DiskWarningView value) {
    return FfiConverterString.allocationSize(value.title) +
        FfiConverterString.allocationSize(value.body) +
        0;
  }
}

class EarlierDepositView {
  final int expiresAt;
  const EarlierDepositView({required this.expiresAt});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is EarlierDepositView && expiresAt == other.expiresAt;
  @override
  get hashCode => expiresAt.hashCode;
}

class FfiConverterEarlierDepositView {
  static EarlierDepositView lift(RustBuffer buf) {
    return FfiConverterEarlierDepositView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<EarlierDepositView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final expiresAt_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final expiresAt = expiresAt_lifted.value;
    new_offset += expiresAt_lifted.bytesRead;
    return LiftRetVal(
      EarlierDepositView(expiresAt: expiresAt),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(EarlierDepositView value) {
    final total_length = FfiConverterUInt64.allocationSize(value.expiresAt) + 0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(EarlierDepositView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterUInt64.write(
      value.expiresAt,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(EarlierDepositView value) {
    return FfiConverterUInt64.allocationSize(value.expiresAt) + 0;
  }
}

class ErrorView {
  final ErrorKind kind;
  final String message;
  const ErrorView({required this.kind, required this.message});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ErrorView && kind == other.kind && message == other.message;
  @override
  get hashCode => (kind, message).hashCode;
}

class FfiConverterErrorView {
  static ErrorView lift(RustBuffer buf) {
    return FfiConverterErrorView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ErrorView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final kind_lifted = FfiConverterErrorKind.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final kind = kind_lifted.value;
    new_offset += kind_lifted.bytesRead;
    final message_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final message = message_lifted.value;
    new_offset += message_lifted.bytesRead;
    return LiftRetVal(
      ErrorView(kind: kind, message: message),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(ErrorView value) {
    final total_length =
        FfiConverterErrorKind.allocationSize(value.kind) +
        FfiConverterString.allocationSize(value.message) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(ErrorView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterErrorKind.write(
      value.kind,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.message,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(ErrorView value) {
    return FfiConverterErrorKind.allocationSize(value.kind) +
        FfiConverterString.allocationSize(value.message) +
        0;
  }
}

class ExcerptSpan {
  final String text;
  final bool mark;
  const ExcerptSpan({required this.text, required this.mark});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ExcerptSpan && text == other.text && mark == other.mark;
  @override
  get hashCode => (text, mark).hashCode;
}

class FfiConverterExcerptSpan {
  static ExcerptSpan lift(RustBuffer buf) {
    return FfiConverterExcerptSpan.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ExcerptSpan> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final text_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final text = text_lifted.value;
    new_offset += text_lifted.bytesRead;
    final mark_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final mark = mark_lifted.value;
    new_offset += mark_lifted.bytesRead;
    return LiftRetVal(
      ExcerptSpan(text: text, mark: mark),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(ExcerptSpan value) {
    final total_length =
        FfiConverterString.allocationSize(value.text) +
        FfiConverterBool.allocationSize(value.mark) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(ExcerptSpan value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.text,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.mark,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(ExcerptSpan value) {
    return FfiConverterString.allocationSize(value.text) +
        FfiConverterBool.allocationSize(value.mark) +
        0;
  }
}

class HaltView {
  final String title;
  final String body;
  final String action;
  final String confirm;
  const HaltView({
    required this.title,
    required this.body,
    required this.action,
    required this.confirm,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is HaltView &&
          title == other.title &&
          body == other.body &&
          action == other.action &&
          confirm == other.confirm;
  @override
  get hashCode => (title, body, action, confirm).hashCode;
}

class FfiConverterHaltView {
  static HaltView lift(RustBuffer buf) {
    return FfiConverterHaltView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<HaltView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final title_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final title = title_lifted.value;
    new_offset += title_lifted.bytesRead;
    final body_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final body = body_lifted.value;
    new_offset += body_lifted.bytesRead;
    final action_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final action = action_lifted.value;
    new_offset += action_lifted.bytesRead;
    final confirm_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final confirm = confirm_lifted.value;
    new_offset += confirm_lifted.bytesRead;
    return LiftRetVal(
      HaltView(title: title, body: body, action: action, confirm: confirm),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(HaltView value) {
    final total_length =
        FfiConverterString.allocationSize(value.title) +
        FfiConverterString.allocationSize(value.body) +
        FfiConverterString.allocationSize(value.action) +
        FfiConverterString.allocationSize(value.confirm) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(HaltView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.title,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.body,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.action,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.confirm,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(HaltView value) {
    return FfiConverterString.allocationSize(value.title) +
        FfiConverterString.allocationSize(value.body) +
        FfiConverterString.allocationSize(value.action) +
        FfiConverterString.allocationSize(value.confirm) +
        0;
  }
}

class HomeConnectView {
  final ConnectableView? can;
  final ConnectFlowView? flow;
  const HomeConnectView({this.can, this.flow});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is HomeConnectView && can == other.can && flow == other.flow;
  @override
  get hashCode => (can, flow).hashCode;
}

class FfiConverterHomeConnectView {
  static HomeConnectView lift(RustBuffer buf) {
    return FfiConverterHomeConnectView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<HomeConnectView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final can_lifted = FfiConverterOptionalConnectableView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final can = can_lifted.value;
    new_offset += can_lifted.bytesRead;
    final flow_lifted = FfiConverterOptionalConnectFlowView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final flow = flow_lifted.value;
    new_offset += flow_lifted.bytesRead;
    return LiftRetVal(
      HomeConnectView(can: can, flow: flow),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(HomeConnectView value) {
    final total_length =
        FfiConverterOptionalConnectableView.allocationSize(value.can) +
        FfiConverterOptionalConnectFlowView.allocationSize(value.flow) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(HomeConnectView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterOptionalConnectableView.write(
      value.can,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalConnectFlowView.write(
      value.flow,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(HomeConnectView value) {
    return FfiConverterOptionalConnectableView.allocationSize(value.can) +
        FfiConverterOptionalConnectFlowView.allocationSize(value.flow) +
        0;
  }
}

class HomeUpdate {
  final String release;
  final bool restarting;
  const HomeUpdate({required this.release, required this.restarting});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is HomeUpdate &&
          release == other.release &&
          restarting == other.restarting;
  @override
  get hashCode => (release, restarting).hashCode;
}

class FfiConverterHomeUpdate {
  static HomeUpdate lift(RustBuffer buf) {
    return FfiConverterHomeUpdate.read(buf.asUint8List()).value;
  }

  static LiftRetVal<HomeUpdate> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final release_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final release = release_lifted.value;
    new_offset += release_lifted.bytesRead;
    final restarting_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final restarting = restarting_lifted.value;
    new_offset += restarting_lifted.bytesRead;
    return LiftRetVal(
      HomeUpdate(release: release, restarting: restarting),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(HomeUpdate value) {
    final total_length =
        FfiConverterString.allocationSize(value.release) +
        FfiConverterBool.allocationSize(value.restarting) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(HomeUpdate value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.release,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.restarting,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(HomeUpdate value) {
    return FfiConverterString.allocationSize(value.release) +
        FfiConverterBool.allocationSize(value.restarting) +
        0;
  }
}

class HomeView {
  final String id;
  final HomeKind kind;
  final String name;
  final bool selected;
  final HomeState state;
  final DiskView? disk;
  final DeletionView? deletion;
  final SandboxView? sandbox;
  final HomeUpdate? update;
  final int? filesGoneBefore;
  final List<ConnectionView> connections;
  final HomeConnectView connect;
  final HomeFilesView files;
  final MemoryView memory;
  final HomeSecretsView secrets;
  const HomeView({
    required this.id,
    required this.kind,
    required this.name,
    required this.selected,
    required this.state,
    this.disk,
    this.deletion,
    this.sandbox,
    this.update,
    this.filesGoneBefore,
    required this.connections,
    required this.connect,
    required this.files,
    required this.memory,
    required this.secrets,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is HomeView &&
          id == other.id &&
          kind == other.kind &&
          name == other.name &&
          selected == other.selected &&
          state == other.state &&
          disk == other.disk &&
          deletion == other.deletion &&
          sandbox == other.sandbox &&
          update == other.update &&
          filesGoneBefore == other.filesGoneBefore &&
          _uniffiDeepEquals(connections, other.connections) &&
          connect == other.connect &&
          files == other.files &&
          memory == other.memory &&
          secrets == other.secrets;
  @override
  get hashCode => (
    id,
    kind,
    name,
    selected,
    state,
    disk,
    deletion,
    sandbox,
    update,
    filesGoneBefore,
    _uniffiDeepHash(connections),
    connect,
    files,
    memory,
    secrets,
  ).hashCode;
}

class FfiConverterHomeView {
  static HomeView lift(RustBuffer buf) {
    return FfiConverterHomeView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<HomeView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final id_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final id = id_lifted.value;
    new_offset += id_lifted.bytesRead;
    final kind_lifted = FfiConverterHomeKind.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final kind = kind_lifted.value;
    new_offset += kind_lifted.bytesRead;
    final name_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    final selected_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final selected = selected_lifted.value;
    new_offset += selected_lifted.bytesRead;
    final state_lifted = FfiConverterHomeState.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final state = state_lifted.value;
    new_offset += state_lifted.bytesRead;
    final disk_lifted = FfiConverterOptionalDiskView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final disk = disk_lifted.value;
    new_offset += disk_lifted.bytesRead;
    final deletion_lifted = FfiConverterOptionalDeletionView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final deletion = deletion_lifted.value;
    new_offset += deletion_lifted.bytesRead;
    final sandbox_lifted = FfiConverterOptionalSandboxView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final sandbox = sandbox_lifted.value;
    new_offset += sandbox_lifted.bytesRead;
    final update_lifted = FfiConverterOptionalHomeUpdate.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final update = update_lifted.value;
    new_offset += update_lifted.bytesRead;
    final filesGoneBefore_lifted = FfiConverterOptionalUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final filesGoneBefore = filesGoneBefore_lifted.value;
    new_offset += filesGoneBefore_lifted.bytesRead;
    final connections_lifted = FfiConverterSequenceConnectionView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final connections = connections_lifted.value;
    new_offset += connections_lifted.bytesRead;
    final connect_lifted = FfiConverterHomeConnectView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final connect = connect_lifted.value;
    new_offset += connect_lifted.bytesRead;
    final files_lifted = FfiConverterHomeFilesView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final files = files_lifted.value;
    new_offset += files_lifted.bytesRead;
    final memory_lifted = FfiConverterMemoryView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final memory = memory_lifted.value;
    new_offset += memory_lifted.bytesRead;
    final secrets_lifted = FfiConverterHomeSecretsView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final secrets = secrets_lifted.value;
    new_offset += secrets_lifted.bytesRead;
    return LiftRetVal(
      HomeView(
        id: id,
        kind: kind,
        name: name,
        selected: selected,
        state: state,
        disk: disk,
        deletion: deletion,
        sandbox: sandbox,
        update: update,
        filesGoneBefore: filesGoneBefore,
        connections: connections,
        connect: connect,
        files: files,
        memory: memory,
        secrets: secrets,
      ),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(HomeView value) {
    final total_length =
        FfiConverterString.allocationSize(value.id) +
        FfiConverterHomeKind.allocationSize(value.kind) +
        FfiConverterString.allocationSize(value.name) +
        FfiConverterBool.allocationSize(value.selected) +
        FfiConverterHomeState.allocationSize(value.state) +
        FfiConverterOptionalDiskView.allocationSize(value.disk) +
        FfiConverterOptionalDeletionView.allocationSize(value.deletion) +
        FfiConverterOptionalSandboxView.allocationSize(value.sandbox) +
        FfiConverterOptionalHomeUpdate.allocationSize(value.update) +
        FfiConverterOptionalUInt64.allocationSize(value.filesGoneBefore) +
        FfiConverterSequenceConnectionView.allocationSize(value.connections) +
        FfiConverterHomeConnectView.allocationSize(value.connect) +
        FfiConverterHomeFilesView.allocationSize(value.files) +
        FfiConverterMemoryView.allocationSize(value.memory) +
        FfiConverterHomeSecretsView.allocationSize(value.secrets) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(HomeView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.id,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterHomeKind.write(
      value.kind,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.name,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.selected,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterHomeState.write(
      value.state,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalDiskView.write(
      value.disk,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalDeletionView.write(
      value.deletion,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalSandboxView.write(
      value.sandbox,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalHomeUpdate.write(
      value.update,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalUInt64.write(
      value.filesGoneBefore,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceConnectionView.write(
      value.connections,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterHomeConnectView.write(
      value.connect,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterHomeFilesView.write(
      value.files,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterMemoryView.write(
      value.memory,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterHomeSecretsView.write(
      value.secrets,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(HomeView value) {
    return FfiConverterString.allocationSize(value.id) +
        FfiConverterHomeKind.allocationSize(value.kind) +
        FfiConverterString.allocationSize(value.name) +
        FfiConverterBool.allocationSize(value.selected) +
        FfiConverterHomeState.allocationSize(value.state) +
        FfiConverterOptionalDiskView.allocationSize(value.disk) +
        FfiConverterOptionalDeletionView.allocationSize(value.deletion) +
        FfiConverterOptionalSandboxView.allocationSize(value.sandbox) +
        FfiConverterOptionalHomeUpdate.allocationSize(value.update) +
        FfiConverterOptionalUInt64.allocationSize(value.filesGoneBefore) +
        FfiConverterSequenceConnectionView.allocationSize(value.connections) +
        FfiConverterHomeConnectView.allocationSize(value.connect) +
        FfiConverterHomeFilesView.allocationSize(value.files) +
        FfiConverterMemoryView.allocationSize(value.memory) +
        FfiConverterHomeSecretsView.allocationSize(value.secrets) +
        0;
  }
}

class MemoryView {
  final String text;
  final int maxLen;
  final ChangeView? changed;
  const MemoryView({required this.text, required this.maxLen, this.changed});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is MemoryView &&
          text == other.text &&
          maxLen == other.maxLen &&
          changed == other.changed;
  @override
  get hashCode => (text, maxLen, changed).hashCode;
}

class FfiConverterMemoryView {
  static MemoryView lift(RustBuffer buf) {
    return FfiConverterMemoryView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<MemoryView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final text_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final text = text_lifted.value;
    new_offset += text_lifted.bytesRead;
    final maxLen_lifted = FfiConverterUInt32.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final maxLen = maxLen_lifted.value;
    new_offset += maxLen_lifted.bytesRead;
    final changed_lifted = FfiConverterOptionalChangeView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final changed = changed_lifted.value;
    new_offset += changed_lifted.bytesRead;
    return LiftRetVal(
      MemoryView(text: text, maxLen: maxLen, changed: changed),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(MemoryView value) {
    final total_length =
        FfiConverterString.allocationSize(value.text) +
        FfiConverterUInt32.allocationSize(value.maxLen) +
        FfiConverterOptionalChangeView.allocationSize(value.changed) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(MemoryView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.text,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt32.write(
      value.maxLen,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalChangeView.write(
      value.changed,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(MemoryView value) {
    return FfiConverterString.allocationSize(value.text) +
        FfiConverterUInt32.allocationSize(value.maxLen) +
        FfiConverterOptionalChangeView.allocationSize(value.changed) +
        0;
  }
}

class ModelPriceView {
  final PriceView reads;
  final PriceView recent;
  final PriceView writes;
  const ModelPriceView({
    required this.reads,
    required this.recent,
    required this.writes,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ModelPriceView &&
          reads == other.reads &&
          recent == other.recent &&
          writes == other.writes;
  @override
  get hashCode => (reads, recent, writes).hashCode;
}

class FfiConverterModelPriceView {
  static ModelPriceView lift(RustBuffer buf) {
    return FfiConverterModelPriceView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ModelPriceView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final reads_lifted = FfiConverterPriceView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final reads = reads_lifted.value;
    new_offset += reads_lifted.bytesRead;
    final recent_lifted = FfiConverterPriceView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final recent = recent_lifted.value;
    new_offset += recent_lifted.bytesRead;
    final writes_lifted = FfiConverterPriceView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final writes = writes_lifted.value;
    new_offset += writes_lifted.bytesRead;
    return LiftRetVal(
      ModelPriceView(reads: reads, recent: recent, writes: writes),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(ModelPriceView value) {
    final total_length =
        FfiConverterPriceView.allocationSize(value.reads) +
        FfiConverterPriceView.allocationSize(value.recent) +
        FfiConverterPriceView.allocationSize(value.writes) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(ModelPriceView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterPriceView.write(
      value.reads,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterPriceView.write(
      value.recent,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterPriceView.write(
      value.writes,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(ModelPriceView value) {
    return FfiConverterPriceView.allocationSize(value.reads) +
        FfiConverterPriceView.allocationSize(value.recent) +
        FfiConverterPriceView.allocationSize(value.writes) +
        0;
  }
}

class ModelView {
  final String id;
  final String name;
  final bool default_;
  final double? relativeCost;
  final ModelPriceView? price;
  final bool seesImages;
  const ModelView({
    required this.id,
    required this.name,
    required this.default_,
    this.relativeCost,
    this.price,
    required this.seesImages,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ModelView &&
          id == other.id &&
          name == other.name &&
          default_ == other.default_ &&
          relativeCost == other.relativeCost &&
          price == other.price &&
          seesImages == other.seesImages;
  @override
  get hashCode =>
      (id, name, default_, relativeCost, price, seesImages).hashCode;
}

class FfiConverterModelView {
  static ModelView lift(RustBuffer buf) {
    return FfiConverterModelView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ModelView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final id_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final id = id_lifted.value;
    new_offset += id_lifted.bytesRead;
    final name_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    final default__lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final default_ = default__lifted.value;
    new_offset += default__lifted.bytesRead;
    final relativeCost_lifted = FfiConverterOptionalDouble64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final relativeCost = relativeCost_lifted.value;
    new_offset += relativeCost_lifted.bytesRead;
    final price_lifted = FfiConverterOptionalModelPriceView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final price = price_lifted.value;
    new_offset += price_lifted.bytesRead;
    final seesImages_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final seesImages = seesImages_lifted.value;
    new_offset += seesImages_lifted.bytesRead;
    return LiftRetVal(
      ModelView(
        id: id,
        name: name,
        default_: default_,
        relativeCost: relativeCost,
        price: price,
        seesImages: seesImages,
      ),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(ModelView value) {
    final total_length =
        FfiConverterString.allocationSize(value.id) +
        FfiConverterString.allocationSize(value.name) +
        FfiConverterBool.allocationSize(value.default_) +
        FfiConverterOptionalDouble64.allocationSize(value.relativeCost) +
        FfiConverterOptionalModelPriceView.allocationSize(value.price) +
        FfiConverterBool.allocationSize(value.seesImages) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(ModelView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.id,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.name,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.default_,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalDouble64.write(
      value.relativeCost,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalModelPriceView.write(
      value.price,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.seesImages,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(ModelView value) {
    return FfiConverterString.allocationSize(value.id) +
        FfiConverterString.allocationSize(value.name) +
        FfiConverterBool.allocationSize(value.default_) +
        FfiConverterOptionalDouble64.allocationSize(value.relativeCost) +
        FfiConverterOptionalModelPriceView.allocationSize(value.price) +
        FfiConverterBool.allocationSize(value.seesImages) +
        0;
  }
}

class OfferView {
  final String planPrice;
  final String allowance;
  final int topUpMinCents;
  final String topUpMin;
  final int topUpDefaultCents;
  final String topUpDefault;
  final int topUpMaxCents;
  final String topUpMax;
  final bool lexeReadOnly;
  final int planFreeMonths;
  final String? searchPrice;
  const OfferView({
    required this.planPrice,
    required this.allowance,
    required this.topUpMinCents,
    required this.topUpMin,
    required this.topUpDefaultCents,
    required this.topUpDefault,
    required this.topUpMaxCents,
    required this.topUpMax,
    required this.lexeReadOnly,
    required this.planFreeMonths,
    this.searchPrice,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is OfferView &&
          planPrice == other.planPrice &&
          allowance == other.allowance &&
          topUpMinCents == other.topUpMinCents &&
          topUpMin == other.topUpMin &&
          topUpDefaultCents == other.topUpDefaultCents &&
          topUpDefault == other.topUpDefault &&
          topUpMaxCents == other.topUpMaxCents &&
          topUpMax == other.topUpMax &&
          lexeReadOnly == other.lexeReadOnly &&
          planFreeMonths == other.planFreeMonths &&
          searchPrice == other.searchPrice;
  @override
  get hashCode => (
    planPrice,
    allowance,
    topUpMinCents,
    topUpMin,
    topUpDefaultCents,
    topUpDefault,
    topUpMaxCents,
    topUpMax,
    lexeReadOnly,
    planFreeMonths,
    searchPrice,
  ).hashCode;
}

class FfiConverterOfferView {
  static OfferView lift(RustBuffer buf) {
    return FfiConverterOfferView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<OfferView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final planPrice_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final planPrice = planPrice_lifted.value;
    new_offset += planPrice_lifted.bytesRead;
    final allowance_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final allowance = allowance_lifted.value;
    new_offset += allowance_lifted.bytesRead;
    final topUpMinCents_lifted = FfiConverterInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final topUpMinCents = topUpMinCents_lifted.value;
    new_offset += topUpMinCents_lifted.bytesRead;
    final topUpMin_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final topUpMin = topUpMin_lifted.value;
    new_offset += topUpMin_lifted.bytesRead;
    final topUpDefaultCents_lifted = FfiConverterInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final topUpDefaultCents = topUpDefaultCents_lifted.value;
    new_offset += topUpDefaultCents_lifted.bytesRead;
    final topUpDefault_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final topUpDefault = topUpDefault_lifted.value;
    new_offset += topUpDefault_lifted.bytesRead;
    final topUpMaxCents_lifted = FfiConverterInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final topUpMaxCents = topUpMaxCents_lifted.value;
    new_offset += topUpMaxCents_lifted.bytesRead;
    final topUpMax_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final topUpMax = topUpMax_lifted.value;
    new_offset += topUpMax_lifted.bytesRead;
    final lexeReadOnly_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final lexeReadOnly = lexeReadOnly_lifted.value;
    new_offset += lexeReadOnly_lifted.bytesRead;
    final planFreeMonths_lifted = FfiConverterUInt32.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final planFreeMonths = planFreeMonths_lifted.value;
    new_offset += planFreeMonths_lifted.bytesRead;
    final searchPrice_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final searchPrice = searchPrice_lifted.value;
    new_offset += searchPrice_lifted.bytesRead;
    return LiftRetVal(
      OfferView(
        planPrice: planPrice,
        allowance: allowance,
        topUpMinCents: topUpMinCents,
        topUpMin: topUpMin,
        topUpDefaultCents: topUpDefaultCents,
        topUpDefault: topUpDefault,
        topUpMaxCents: topUpMaxCents,
        topUpMax: topUpMax,
        lexeReadOnly: lexeReadOnly,
        planFreeMonths: planFreeMonths,
        searchPrice: searchPrice,
      ),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(OfferView value) {
    final total_length =
        FfiConverterString.allocationSize(value.planPrice) +
        FfiConverterString.allocationSize(value.allowance) +
        FfiConverterInt64.allocationSize(value.topUpMinCents) +
        FfiConverterString.allocationSize(value.topUpMin) +
        FfiConverterInt64.allocationSize(value.topUpDefaultCents) +
        FfiConverterString.allocationSize(value.topUpDefault) +
        FfiConverterInt64.allocationSize(value.topUpMaxCents) +
        FfiConverterString.allocationSize(value.topUpMax) +
        FfiConverterBool.allocationSize(value.lexeReadOnly) +
        FfiConverterUInt32.allocationSize(value.planFreeMonths) +
        FfiConverterOptionalString.allocationSize(value.searchPrice) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(OfferView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.planPrice,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.allowance,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterInt64.write(
      value.topUpMinCents,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.topUpMin,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterInt64.write(
      value.topUpDefaultCents,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.topUpDefault,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterInt64.write(
      value.topUpMaxCents,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.topUpMax,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.lexeReadOnly,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt32.write(
      value.planFreeMonths,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.searchPrice,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(OfferView value) {
    return FfiConverterString.allocationSize(value.planPrice) +
        FfiConverterString.allocationSize(value.allowance) +
        FfiConverterInt64.allocationSize(value.topUpMinCents) +
        FfiConverterString.allocationSize(value.topUpMin) +
        FfiConverterInt64.allocationSize(value.topUpDefaultCents) +
        FfiConverterString.allocationSize(value.topUpDefault) +
        FfiConverterInt64.allocationSize(value.topUpMaxCents) +
        FfiConverterString.allocationSize(value.topUpMax) +
        FfiConverterBool.allocationSize(value.lexeReadOnly) +
        FfiConverterUInt32.allocationSize(value.planFreeMonths) +
        FfiConverterOptionalString.allocationSize(value.searchPrice) +
        0;
  }
}

class OrderView {
  final String shop;
  final OrderStage stage;
  final List<String> items;
  final String? number;
  final String? total;
  final String? placed;
  final String? carrier;
  final String? tracking;
  final String? arrives;
  final String? link;
  const OrderView({
    required this.shop,
    required this.stage,
    required this.items,
    this.number,
    this.total,
    this.placed,
    this.carrier,
    this.tracking,
    this.arrives,
    this.link,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is OrderView &&
          shop == other.shop &&
          stage == other.stage &&
          _uniffiDeepEquals(items, other.items) &&
          number == other.number &&
          total == other.total &&
          placed == other.placed &&
          carrier == other.carrier &&
          tracking == other.tracking &&
          arrives == other.arrives &&
          link == other.link;
  @override
  get hashCode => (
    shop,
    stage,
    _uniffiDeepHash(items),
    number,
    total,
    placed,
    carrier,
    tracking,
    arrives,
    link,
  ).hashCode;
}

class FfiConverterOrderView {
  static OrderView lift(RustBuffer buf) {
    return FfiConverterOrderView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<OrderView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final shop_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final shop = shop_lifted.value;
    new_offset += shop_lifted.bytesRead;
    final stage_lifted = FfiConverterOrderStage.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final stage = stage_lifted.value;
    new_offset += stage_lifted.bytesRead;
    final items_lifted = FfiConverterSequenceString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final items = items_lifted.value;
    new_offset += items_lifted.bytesRead;
    final number_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final number = number_lifted.value;
    new_offset += number_lifted.bytesRead;
    final total_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final total = total_lifted.value;
    new_offset += total_lifted.bytesRead;
    final placed_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final placed = placed_lifted.value;
    new_offset += placed_lifted.bytesRead;
    final carrier_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final carrier = carrier_lifted.value;
    new_offset += carrier_lifted.bytesRead;
    final tracking_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final tracking = tracking_lifted.value;
    new_offset += tracking_lifted.bytesRead;
    final arrives_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final arrives = arrives_lifted.value;
    new_offset += arrives_lifted.bytesRead;
    final link_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final link = link_lifted.value;
    new_offset += link_lifted.bytesRead;
    return LiftRetVal(
      OrderView(
        shop: shop,
        stage: stage,
        items: items,
        number: number,
        total: total,
        placed: placed,
        carrier: carrier,
        tracking: tracking,
        arrives: arrives,
        link: link,
      ),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(OrderView value) {
    final total_length =
        FfiConverterString.allocationSize(value.shop) +
        FfiConverterOrderStage.allocationSize(value.stage) +
        FfiConverterSequenceString.allocationSize(value.items) +
        FfiConverterOptionalString.allocationSize(value.number) +
        FfiConverterOptionalString.allocationSize(value.total) +
        FfiConverterOptionalString.allocationSize(value.placed) +
        FfiConverterOptionalString.allocationSize(value.carrier) +
        FfiConverterOptionalString.allocationSize(value.tracking) +
        FfiConverterOptionalString.allocationSize(value.arrives) +
        FfiConverterOptionalString.allocationSize(value.link) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(OrderView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.shop,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOrderStage.write(
      value.stage,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceString.write(
      value.items,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.number,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.total,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.placed,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.carrier,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.tracking,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.arrives,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.link,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(OrderView value) {
    return FfiConverterString.allocationSize(value.shop) +
        FfiConverterOrderStage.allocationSize(value.stage) +
        FfiConverterSequenceString.allocationSize(value.items) +
        FfiConverterOptionalString.allocationSize(value.number) +
        FfiConverterOptionalString.allocationSize(value.total) +
        FfiConverterOptionalString.allocationSize(value.placed) +
        FfiConverterOptionalString.allocationSize(value.carrier) +
        FfiConverterOptionalString.allocationSize(value.tracking) +
        FfiConverterOptionalString.allocationSize(value.arrives) +
        FfiConverterOptionalString.allocationSize(value.link) +
        0;
  }
}

class PaymentView {
  final PaymentPurpose purpose;
  final PayMethod method;
  final String? price;
  final int? months;
  final String? buys;
  final int? sats;
  final PaymentState state;
  const PaymentView({
    required this.purpose,
    required this.method,
    this.price,
    this.months,
    this.buys,
    this.sats,
    required this.state,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is PaymentView &&
          purpose == other.purpose &&
          method == other.method &&
          price == other.price &&
          months == other.months &&
          buys == other.buys &&
          sats == other.sats &&
          state == other.state;
  @override
  get hashCode => (purpose, method, price, months, buys, sats, state).hashCode;
}

class FfiConverterPaymentView {
  static PaymentView lift(RustBuffer buf) {
    return FfiConverterPaymentView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<PaymentView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final purpose_lifted = FfiConverterPaymentPurpose.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final purpose = purpose_lifted.value;
    new_offset += purpose_lifted.bytesRead;
    final method_lifted = FfiConverterPayMethod.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final method = method_lifted.value;
    new_offset += method_lifted.bytesRead;
    final price_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final price = price_lifted.value;
    new_offset += price_lifted.bytesRead;
    final months_lifted = FfiConverterOptionalUInt32.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final months = months_lifted.value;
    new_offset += months_lifted.bytesRead;
    final buys_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final buys = buys_lifted.value;
    new_offset += buys_lifted.bytesRead;
    final sats_lifted = FfiConverterOptionalUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final sats = sats_lifted.value;
    new_offset += sats_lifted.bytesRead;
    final state_lifted = FfiConverterPaymentState.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final state = state_lifted.value;
    new_offset += state_lifted.bytesRead;
    return LiftRetVal(
      PaymentView(
        purpose: purpose,
        method: method,
        price: price,
        months: months,
        buys: buys,
        sats: sats,
        state: state,
      ),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(PaymentView value) {
    final total_length =
        FfiConverterPaymentPurpose.allocationSize(value.purpose) +
        FfiConverterPayMethod.allocationSize(value.method) +
        FfiConverterOptionalString.allocationSize(value.price) +
        FfiConverterOptionalUInt32.allocationSize(value.months) +
        FfiConverterOptionalString.allocationSize(value.buys) +
        FfiConverterOptionalUInt64.allocationSize(value.sats) +
        FfiConverterPaymentState.allocationSize(value.state) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(PaymentView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterPaymentPurpose.write(
      value.purpose,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterPayMethod.write(
      value.method,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.price,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalUInt32.write(
      value.months,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.buys,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalUInt64.write(
      value.sats,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterPaymentState.write(
      value.state,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(PaymentView value) {
    return FfiConverterPaymentPurpose.allocationSize(value.purpose) +
        FfiConverterPayMethod.allocationSize(value.method) +
        FfiConverterOptionalString.allocationSize(value.price) +
        FfiConverterOptionalUInt32.allocationSize(value.months) +
        FfiConverterOptionalString.allocationSize(value.buys) +
        FfiConverterOptionalUInt64.allocationSize(value.sats) +
        FfiConverterPaymentState.allocationSize(value.state) +
        0;
  }
}

class PeriodView {
  final int from;
  final int to;
  const PeriodView({required this.from, required this.to});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is PeriodView && from == other.from && to == other.to;
  @override
  get hashCode => (from, to).hashCode;
}

class FfiConverterPeriodView {
  static PeriodView lift(RustBuffer buf) {
    return FfiConverterPeriodView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<PeriodView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final from_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final from = from_lifted.value;
    new_offset += from_lifted.bytesRead;
    final to_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final to = to_lifted.value;
    new_offset += to_lifted.bytesRead;
    return LiftRetVal(
      PeriodView(from: from, to: to),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(PeriodView value) {
    final total_length =
        FfiConverterUInt64.allocationSize(value.from) +
        FfiConverterUInt64.allocationSize(value.to) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(PeriodView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterUInt64.write(
      value.from,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt64.write(
      value.to,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(PeriodView value) {
    return FfiConverterUInt64.allocationSize(value.from) +
        FfiConverterUInt64.allocationSize(value.to) +
        0;
  }
}

class PictureView {
  final AttachmentView file;
  final String? caption;
  final String? link;
  const PictureView({required this.file, this.caption, this.link});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is PictureView &&
          file == other.file &&
          caption == other.caption &&
          link == other.link;
  @override
  get hashCode => (file, caption, link).hashCode;
}

class FfiConverterPictureView {
  static PictureView lift(RustBuffer buf) {
    return FfiConverterPictureView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<PictureView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final file_lifted = FfiConverterAttachmentView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final file = file_lifted.value;
    new_offset += file_lifted.bytesRead;
    final caption_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final caption = caption_lifted.value;
    new_offset += caption_lifted.bytesRead;
    final link_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final link = link_lifted.value;
    new_offset += link_lifted.bytesRead;
    return LiftRetVal(
      PictureView(file: file, caption: caption, link: link),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(PictureView value) {
    final total_length =
        FfiConverterAttachmentView.allocationSize(value.file) +
        FfiConverterOptionalString.allocationSize(value.caption) +
        FfiConverterOptionalString.allocationSize(value.link) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(PictureView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterAttachmentView.write(
      value.file,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.caption,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.link,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(PictureView value) {
    return FfiConverterAttachmentView.allocationSize(value.file) +
        FfiConverterOptionalString.allocationSize(value.caption) +
        FfiConverterOptionalString.allocationSize(value.link) +
        0;
  }
}

class PlanView {
  final String name;
  final PlanState state;
  final int paidUntil;
  final RenewsBy? renewsBy;
  final PlanRenewal? renewal;
  final PayMethod method;
  final AllowanceView? allowance;
  final ComebackView? comeback;
  const PlanView({
    required this.name,
    required this.state,
    required this.paidUntil,
    this.renewsBy,
    this.renewal,
    required this.method,
    this.allowance,
    this.comeback,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is PlanView &&
          name == other.name &&
          state == other.state &&
          paidUntil == other.paidUntil &&
          renewsBy == other.renewsBy &&
          renewal == other.renewal &&
          method == other.method &&
          allowance == other.allowance &&
          comeback == other.comeback;
  @override
  get hashCode => (
    name,
    state,
    paidUntil,
    renewsBy,
    renewal,
    method,
    allowance,
    comeback,
  ).hashCode;
}

class FfiConverterPlanView {
  static PlanView lift(RustBuffer buf) {
    return FfiConverterPlanView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<PlanView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final name_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    final state_lifted = FfiConverterPlanState.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final state = state_lifted.value;
    new_offset += state_lifted.bytesRead;
    final paidUntil_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final paidUntil = paidUntil_lifted.value;
    new_offset += paidUntil_lifted.bytesRead;
    final renewsBy_lifted = FfiConverterOptionalRenewsBy.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final renewsBy = renewsBy_lifted.value;
    new_offset += renewsBy_lifted.bytesRead;
    final renewal_lifted = FfiConverterOptionalPlanRenewal.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final renewal = renewal_lifted.value;
    new_offset += renewal_lifted.bytesRead;
    final method_lifted = FfiConverterPayMethod.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final method = method_lifted.value;
    new_offset += method_lifted.bytesRead;
    final allowance_lifted = FfiConverterOptionalAllowanceView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final allowance = allowance_lifted.value;
    new_offset += allowance_lifted.bytesRead;
    final comeback_lifted = FfiConverterOptionalComebackView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final comeback = comeback_lifted.value;
    new_offset += comeback_lifted.bytesRead;
    return LiftRetVal(
      PlanView(
        name: name,
        state: state,
        paidUntil: paidUntil,
        renewsBy: renewsBy,
        renewal: renewal,
        method: method,
        allowance: allowance,
        comeback: comeback,
      ),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(PlanView value) {
    final total_length =
        FfiConverterString.allocationSize(value.name) +
        FfiConverterPlanState.allocationSize(value.state) +
        FfiConverterUInt64.allocationSize(value.paidUntil) +
        FfiConverterOptionalRenewsBy.allocationSize(value.renewsBy) +
        FfiConverterOptionalPlanRenewal.allocationSize(value.renewal) +
        FfiConverterPayMethod.allocationSize(value.method) +
        FfiConverterOptionalAllowanceView.allocationSize(value.allowance) +
        FfiConverterOptionalComebackView.allocationSize(value.comeback) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(PlanView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.name,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterPlanState.write(
      value.state,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt64.write(
      value.paidUntil,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalRenewsBy.write(
      value.renewsBy,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalPlanRenewal.write(
      value.renewal,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterPayMethod.write(
      value.method,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalAllowanceView.write(
      value.allowance,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalComebackView.write(
      value.comeback,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(PlanView value) {
    return FfiConverterString.allocationSize(value.name) +
        FfiConverterPlanState.allocationSize(value.state) +
        FfiConverterUInt64.allocationSize(value.paidUntil) +
        FfiConverterOptionalRenewsBy.allocationSize(value.renewsBy) +
        FfiConverterOptionalPlanRenewal.allocationSize(value.renewal) +
        FfiConverterPayMethod.allocationSize(value.method) +
        FfiConverterOptionalAllowanceView.allocationSize(value.allowance) +
        FfiConverterOptionalComebackView.allocationSize(value.comeback) +
        0;
  }
}

class PriceView {
  final String perWords;
  final String perTokens;
  const PriceView({required this.perWords, required this.perTokens});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is PriceView &&
          perWords == other.perWords &&
          perTokens == other.perTokens;
  @override
  get hashCode => (perWords, perTokens).hashCode;
}

class FfiConverterPriceView {
  static PriceView lift(RustBuffer buf) {
    return FfiConverterPriceView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<PriceView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final perWords_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final perWords = perWords_lifted.value;
    new_offset += perWords_lifted.bytesRead;
    final perTokens_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final perTokens = perTokens_lifted.value;
    new_offset += perTokens_lifted.bytesRead;
    return LiftRetVal(
      PriceView(perWords: perWords, perTokens: perTokens),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(PriceView value) {
    final total_length =
        FfiConverterString.allocationSize(value.perWords) +
        FfiConverterString.allocationSize(value.perTokens) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(PriceView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.perWords,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.perTokens,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(PriceView value) {
    return FfiConverterString.allocationSize(value.perWords) +
        FfiConverterString.allocationSize(value.perTokens) +
        0;
  }
}

class ProductView {
  final String name;
  final String link;
  final String? price;
  final String? shop;
  final String? note;
  final AttachmentView? picture;
  const ProductView({
    required this.name,
    required this.link,
    this.price,
    this.shop,
    this.note,
    this.picture,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ProductView &&
          name == other.name &&
          link == other.link &&
          price == other.price &&
          shop == other.shop &&
          note == other.note &&
          picture == other.picture;
  @override
  get hashCode => (name, link, price, shop, note, picture).hashCode;
}

class FfiConverterProductView {
  static ProductView lift(RustBuffer buf) {
    return FfiConverterProductView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ProductView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final name_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    final link_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final link = link_lifted.value;
    new_offset += link_lifted.bytesRead;
    final price_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final price = price_lifted.value;
    new_offset += price_lifted.bytesRead;
    final shop_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final shop = shop_lifted.value;
    new_offset += shop_lifted.bytesRead;
    final note_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final note = note_lifted.value;
    new_offset += note_lifted.bytesRead;
    final picture_lifted = FfiConverterOptionalAttachmentView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final picture = picture_lifted.value;
    new_offset += picture_lifted.bytesRead;
    return LiftRetVal(
      ProductView(
        name: name,
        link: link,
        price: price,
        shop: shop,
        note: note,
        picture: picture,
      ),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(ProductView value) {
    final total_length =
        FfiConverterString.allocationSize(value.name) +
        FfiConverterString.allocationSize(value.link) +
        FfiConverterOptionalString.allocationSize(value.price) +
        FfiConverterOptionalString.allocationSize(value.shop) +
        FfiConverterOptionalString.allocationSize(value.note) +
        FfiConverterOptionalAttachmentView.allocationSize(value.picture) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(ProductView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.name,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.link,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.price,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.shop,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.note,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalAttachmentView.write(
      value.picture,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(ProductView value) {
    return FfiConverterString.allocationSize(value.name) +
        FfiConverterString.allocationSize(value.link) +
        FfiConverterOptionalString.allocationSize(value.price) +
        FfiConverterOptionalString.allocationSize(value.shop) +
        FfiConverterOptionalString.allocationSize(value.note) +
        FfiConverterOptionalAttachmentView.allocationSize(value.picture) +
        0;
  }
}

class RoutineRef {
  final String id;
  final String? name;
  const RoutineRef({required this.id, this.name});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is RoutineRef && id == other.id && name == other.name;
  @override
  get hashCode => (id, name).hashCode;
}

class FfiConverterRoutineRef {
  static RoutineRef lift(RustBuffer buf) {
    return FfiConverterRoutineRef.read(buf.asUint8List()).value;
  }

  static LiftRetVal<RoutineRef> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final id_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final id = id_lifted.value;
    new_offset += id_lifted.bytesRead;
    final name_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    return LiftRetVal(
      RoutineRef(id: id, name: name),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(RoutineRef value) {
    final total_length =
        FfiConverterString.allocationSize(value.id) +
        FfiConverterOptionalString.allocationSize(value.name) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(RoutineRef value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.id,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.name,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(RoutineRef value) {
    return FfiConverterString.allocationSize(value.id) +
        FfiConverterOptionalString.allocationSize(value.name) +
        0;
  }
}

class RoutineView {
  final String id;
  final String home;
  final ScheduleView schedule;
  final String prompt;
  final String? name;
  final String? chat;
  final bool enabled;
  final bool done;
  final bool auto;
  final bool pending;
  final bool running;
  final int? lastRun;
  final WaitingView? waiting;
  final MissedView? missed;
  final bool waitsForDevice;
  const RoutineView({
    required this.id,
    required this.home,
    required this.schedule,
    required this.prompt,
    this.name,
    this.chat,
    required this.enabled,
    required this.done,
    required this.auto,
    required this.pending,
    required this.running,
    this.lastRun,
    this.waiting,
    this.missed,
    required this.waitsForDevice,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is RoutineView &&
          id == other.id &&
          home == other.home &&
          schedule == other.schedule &&
          prompt == other.prompt &&
          name == other.name &&
          chat == other.chat &&
          enabled == other.enabled &&
          done == other.done &&
          auto == other.auto &&
          pending == other.pending &&
          running == other.running &&
          lastRun == other.lastRun &&
          waiting == other.waiting &&
          missed == other.missed &&
          waitsForDevice == other.waitsForDevice;
  @override
  get hashCode => (
    id,
    home,
    schedule,
    prompt,
    name,
    chat,
    enabled,
    done,
    auto,
    pending,
    running,
    lastRun,
    waiting,
    missed,
    waitsForDevice,
  ).hashCode;
}

class FfiConverterRoutineView {
  static RoutineView lift(RustBuffer buf) {
    return FfiConverterRoutineView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<RoutineView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final id_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final id = id_lifted.value;
    new_offset += id_lifted.bytesRead;
    final home_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final home = home_lifted.value;
    new_offset += home_lifted.bytesRead;
    final schedule_lifted = FfiConverterScheduleView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final schedule = schedule_lifted.value;
    new_offset += schedule_lifted.bytesRead;
    final prompt_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final prompt = prompt_lifted.value;
    new_offset += prompt_lifted.bytesRead;
    final name_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    final chat_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final chat = chat_lifted.value;
    new_offset += chat_lifted.bytesRead;
    final enabled_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final enabled = enabled_lifted.value;
    new_offset += enabled_lifted.bytesRead;
    final done_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final done = done_lifted.value;
    new_offset += done_lifted.bytesRead;
    final auto_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final auto = auto_lifted.value;
    new_offset += auto_lifted.bytesRead;
    final pending_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final pending = pending_lifted.value;
    new_offset += pending_lifted.bytesRead;
    final running_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final running = running_lifted.value;
    new_offset += running_lifted.bytesRead;
    final lastRun_lifted = FfiConverterOptionalUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final lastRun = lastRun_lifted.value;
    new_offset += lastRun_lifted.bytesRead;
    final waiting_lifted = FfiConverterOptionalWaitingView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final waiting = waiting_lifted.value;
    new_offset += waiting_lifted.bytesRead;
    final missed_lifted = FfiConverterOptionalMissedView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final missed = missed_lifted.value;
    new_offset += missed_lifted.bytesRead;
    final waitsForDevice_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final waitsForDevice = waitsForDevice_lifted.value;
    new_offset += waitsForDevice_lifted.bytesRead;
    return LiftRetVal(
      RoutineView(
        id: id,
        home: home,
        schedule: schedule,
        prompt: prompt,
        name: name,
        chat: chat,
        enabled: enabled,
        done: done,
        auto: auto,
        pending: pending,
        running: running,
        lastRun: lastRun,
        waiting: waiting,
        missed: missed,
        waitsForDevice: waitsForDevice,
      ),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(RoutineView value) {
    final total_length =
        FfiConverterString.allocationSize(value.id) +
        FfiConverterString.allocationSize(value.home) +
        FfiConverterScheduleView.allocationSize(value.schedule) +
        FfiConverterString.allocationSize(value.prompt) +
        FfiConverterOptionalString.allocationSize(value.name) +
        FfiConverterOptionalString.allocationSize(value.chat) +
        FfiConverterBool.allocationSize(value.enabled) +
        FfiConverterBool.allocationSize(value.done) +
        FfiConverterBool.allocationSize(value.auto) +
        FfiConverterBool.allocationSize(value.pending) +
        FfiConverterBool.allocationSize(value.running) +
        FfiConverterOptionalUInt64.allocationSize(value.lastRun) +
        FfiConverterOptionalWaitingView.allocationSize(value.waiting) +
        FfiConverterOptionalMissedView.allocationSize(value.missed) +
        FfiConverterBool.allocationSize(value.waitsForDevice) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(RoutineView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.id,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.home,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterScheduleView.write(
      value.schedule,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.prompt,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.name,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.chat,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.enabled,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.done,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.auto,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.pending,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.running,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalUInt64.write(
      value.lastRun,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalWaitingView.write(
      value.waiting,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalMissedView.write(
      value.missed,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.waitsForDevice,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(RoutineView value) {
    return FfiConverterString.allocationSize(value.id) +
        FfiConverterString.allocationSize(value.home) +
        FfiConverterScheduleView.allocationSize(value.schedule) +
        FfiConverterString.allocationSize(value.prompt) +
        FfiConverterOptionalString.allocationSize(value.name) +
        FfiConverterOptionalString.allocationSize(value.chat) +
        FfiConverterBool.allocationSize(value.enabled) +
        FfiConverterBool.allocationSize(value.done) +
        FfiConverterBool.allocationSize(value.auto) +
        FfiConverterBool.allocationSize(value.pending) +
        FfiConverterBool.allocationSize(value.running) +
        FfiConverterOptionalUInt64.allocationSize(value.lastRun) +
        FfiConverterOptionalWaitingView.allocationSize(value.waiting) +
        FfiConverterOptionalMissedView.allocationSize(value.missed) +
        FfiConverterBool.allocationSize(value.waitsForDevice) +
        0;
  }
}

class SearchHit {
  final String chat;
  final String title;
  final String? message;
  final List<ExcerptSpan>? excerpt;
  const SearchHit({
    required this.chat,
    required this.title,
    this.message,
    this.excerpt,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is SearchHit &&
          chat == other.chat &&
          title == other.title &&
          message == other.message &&
          _uniffiDeepEquals(excerpt, other.excerpt);
  @override
  get hashCode => (chat, title, message, _uniffiDeepHash(excerpt)).hashCode;
}

class FfiConverterSearchHit {
  static SearchHit lift(RustBuffer buf) {
    return FfiConverterSearchHit.read(buf.asUint8List()).value;
  }

  static LiftRetVal<SearchHit> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final chat_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final chat = chat_lifted.value;
    new_offset += chat_lifted.bytesRead;
    final title_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final title = title_lifted.value;
    new_offset += title_lifted.bytesRead;
    final message_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final message = message_lifted.value;
    new_offset += message_lifted.bytesRead;
    final excerpt_lifted = FfiConverterOptionalSequenceExcerptSpan.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final excerpt = excerpt_lifted.value;
    new_offset += excerpt_lifted.bytesRead;
    return LiftRetVal(
      SearchHit(chat: chat, title: title, message: message, excerpt: excerpt),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(SearchHit value) {
    final total_length =
        FfiConverterString.allocationSize(value.chat) +
        FfiConverterString.allocationSize(value.title) +
        FfiConverterOptionalString.allocationSize(value.message) +
        FfiConverterOptionalSequenceExcerptSpan.allocationSize(value.excerpt) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(SearchHit value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.chat,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.title,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.message,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalSequenceExcerptSpan.write(
      value.excerpt,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(SearchHit value) {
    return FfiConverterString.allocationSize(value.chat) +
        FfiConverterString.allocationSize(value.title) +
        FfiConverterOptionalString.allocationSize(value.message) +
        FfiConverterOptionalSequenceExcerptSpan.allocationSize(value.excerpt) +
        0;
  }
}

class SendView {
  final SendMode mode;
  final String label;
  final String detail;
  final ConfirmView confirm;
  const SendView({
    required this.mode,
    required this.label,
    required this.detail,
    required this.confirm,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is SendView &&
          mode == other.mode &&
          label == other.label &&
          detail == other.detail &&
          confirm == other.confirm;
  @override
  get hashCode => (mode, label, detail, confirm).hashCode;
}

class FfiConverterSendView {
  static SendView lift(RustBuffer buf) {
    return FfiConverterSendView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<SendView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final mode_lifted = FfiConverterSendMode.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final mode = mode_lifted.value;
    new_offset += mode_lifted.bytesRead;
    final label_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final label = label_lifted.value;
    new_offset += label_lifted.bytesRead;
    final detail_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final detail = detail_lifted.value;
    new_offset += detail_lifted.bytesRead;
    final confirm_lifted = FfiConverterConfirmView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final confirm = confirm_lifted.value;
    new_offset += confirm_lifted.bytesRead;
    return LiftRetVal(
      SendView(mode: mode, label: label, detail: detail, confirm: confirm),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(SendView value) {
    final total_length =
        FfiConverterSendMode.allocationSize(value.mode) +
        FfiConverterString.allocationSize(value.label) +
        FfiConverterString.allocationSize(value.detail) +
        FfiConverterConfirmView.allocationSize(value.confirm) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(SendView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterSendMode.write(
      value.mode,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.label,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.detail,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterConfirmView.write(
      value.confirm,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(SendView value) {
    return FfiConverterSendMode.allocationSize(value.mode) +
        FfiConverterString.allocationSize(value.label) +
        FfiConverterString.allocationSize(value.detail) +
        FfiConverterConfirmView.allocationSize(value.confirm) +
        0;
  }
}

class SettingsView {
  final String? model;
  final ApprovalMode mode;
  final SendView send;
  final bool memory;
  final AboutView about;
  final DepositView deposit;
  final List<EarlierDepositView> earlierDeposits;
  final VerificationView verification;
  const SettingsView({
    this.model,
    required this.mode,
    required this.send,
    required this.memory,
    required this.about,
    required this.deposit,
    required this.earlierDeposits,
    required this.verification,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is SettingsView &&
          model == other.model &&
          mode == other.mode &&
          send == other.send &&
          memory == other.memory &&
          about == other.about &&
          deposit == other.deposit &&
          _uniffiDeepEquals(earlierDeposits, other.earlierDeposits) &&
          verification == other.verification;
  @override
  get hashCode => (
    model,
    mode,
    send,
    memory,
    about,
    deposit,
    _uniffiDeepHash(earlierDeposits),
    verification,
  ).hashCode;
}

class FfiConverterSettingsView {
  static SettingsView lift(RustBuffer buf) {
    return FfiConverterSettingsView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<SettingsView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final model_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final model = model_lifted.value;
    new_offset += model_lifted.bytesRead;
    final mode_lifted = FfiConverterApprovalMode.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final mode = mode_lifted.value;
    new_offset += mode_lifted.bytesRead;
    final send_lifted = FfiConverterSendView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final send = send_lifted.value;
    new_offset += send_lifted.bytesRead;
    final memory_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final memory = memory_lifted.value;
    new_offset += memory_lifted.bytesRead;
    final about_lifted = FfiConverterAboutView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final about = about_lifted.value;
    new_offset += about_lifted.bytesRead;
    final deposit_lifted = FfiConverterDepositView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final deposit = deposit_lifted.value;
    new_offset += deposit_lifted.bytesRead;
    final earlierDeposits_lifted = FfiConverterSequenceEarlierDepositView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final earlierDeposits = earlierDeposits_lifted.value;
    new_offset += earlierDeposits_lifted.bytesRead;
    final verification_lifted = FfiConverterVerificationView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final verification = verification_lifted.value;
    new_offset += verification_lifted.bytesRead;
    return LiftRetVal(
      SettingsView(
        model: model,
        mode: mode,
        send: send,
        memory: memory,
        about: about,
        deposit: deposit,
        earlierDeposits: earlierDeposits,
        verification: verification,
      ),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(SettingsView value) {
    final total_length =
        FfiConverterOptionalString.allocationSize(value.model) +
        FfiConverterApprovalMode.allocationSize(value.mode) +
        FfiConverterSendView.allocationSize(value.send) +
        FfiConverterBool.allocationSize(value.memory) +
        FfiConverterAboutView.allocationSize(value.about) +
        FfiConverterDepositView.allocationSize(value.deposit) +
        FfiConverterSequenceEarlierDepositView.allocationSize(
          value.earlierDeposits,
        ) +
        FfiConverterVerificationView.allocationSize(value.verification) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(SettingsView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterOptionalString.write(
      value.model,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterApprovalMode.write(
      value.mode,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSendView.write(
      value.send,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.memory,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterAboutView.write(
      value.about,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterDepositView.write(
      value.deposit,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceEarlierDepositView.write(
      value.earlierDeposits,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterVerificationView.write(
      value.verification,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(SettingsView value) {
    return FfiConverterOptionalString.allocationSize(value.model) +
        FfiConverterApprovalMode.allocationSize(value.mode) +
        FfiConverterSendView.allocationSize(value.send) +
        FfiConverterBool.allocationSize(value.memory) +
        FfiConverterAboutView.allocationSize(value.about) +
        FfiConverterDepositView.allocationSize(value.deposit) +
        FfiConverterSequenceEarlierDepositView.allocationSize(
          value.earlierDeposits,
        ) +
        FfiConverterVerificationView.allocationSize(value.verification) +
        0;
  }
}

class SyncView {
  final SyncState state;
  final bool firstSync;
  final int withheld;
  final int forged;
  const SyncView({
    required this.state,
    required this.firstSync,
    required this.withheld,
    required this.forged,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is SyncView &&
          state == other.state &&
          firstSync == other.firstSync &&
          withheld == other.withheld &&
          forged == other.forged;
  @override
  get hashCode => (state, firstSync, withheld, forged).hashCode;
}

class FfiConverterSyncView {
  static SyncView lift(RustBuffer buf) {
    return FfiConverterSyncView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<SyncView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final state_lifted = FfiConverterSyncState.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final state = state_lifted.value;
    new_offset += state_lifted.bytesRead;
    final firstSync_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final firstSync = firstSync_lifted.value;
    new_offset += firstSync_lifted.bytesRead;
    final withheld_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final withheld = withheld_lifted.value;
    new_offset += withheld_lifted.bytesRead;
    final forged_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final forged = forged_lifted.value;
    new_offset += forged_lifted.bytesRead;
    return LiftRetVal(
      SyncView(
        state: state,
        firstSync: firstSync,
        withheld: withheld,
        forged: forged,
      ),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(SyncView value) {
    final total_length =
        FfiConverterSyncState.allocationSize(value.state) +
        FfiConverterBool.allocationSize(value.firstSync) +
        FfiConverterUInt64.allocationSize(value.withheld) +
        FfiConverterUInt64.allocationSize(value.forged) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(SyncView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterSyncState.write(
      value.state,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      value.firstSync,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt64.write(
      value.withheld,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt64.write(
      value.forged,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(SyncView value) {
    return FfiConverterSyncState.allocationSize(value.state) +
        FfiConverterBool.allocationSize(value.firstSync) +
        FfiConverterUInt64.allocationSize(value.withheld) +
        FfiConverterUInt64.allocationSize(value.forged) +
        0;
  }
}

class ToolTitle {
  final String action;
  final String? detail;
  const ToolTitle({required this.action, this.detail});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ToolTitle && action == other.action && detail == other.detail;
  @override
  get hashCode => (action, detail).hashCode;
}

class FfiConverterToolTitle {
  static ToolTitle lift(RustBuffer buf) {
    return FfiConverterToolTitle.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ToolTitle> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final action_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final action = action_lifted.value;
    new_offset += action_lifted.bytesRead;
    final detail_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final detail = detail_lifted.value;
    new_offset += detail_lifted.bytesRead;
    return LiftRetVal(
      ToolTitle(action: action, detail: detail),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(ToolTitle value) {
    final total_length =
        FfiConverterString.allocationSize(value.action) +
        FfiConverterOptionalString.allocationSize(value.detail) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(ToolTitle value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.action,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      value.detail,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(ToolTitle value) {
    return FfiConverterString.allocationSize(value.action) +
        FfiConverterOptionalString.allocationSize(value.detail) +
        0;
  }
}

class WaitingView {
  final String chat;
  final int since;
  const WaitingView({required this.chat, required this.since});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is WaitingView && chat == other.chat && since == other.since;
  @override
  get hashCode => (chat, since).hashCode;
}

class FfiConverterWaitingView {
  static WaitingView lift(RustBuffer buf) {
    return FfiConverterWaitingView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<WaitingView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final chat_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final chat = chat_lifted.value;
    new_offset += chat_lifted.bytesRead;
    final since_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final since = since_lifted.value;
    new_offset += since_lifted.bytesRead;
    return LiftRetVal(
      WaitingView(chat: chat, since: since),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(WaitingView value) {
    final total_length =
        FfiConverterString.allocationSize(value.chat) +
        FfiConverterUInt64.allocationSize(value.since) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(WaitingView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.chat,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt64.write(
      value.since,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(WaitingView value) {
    return FfiConverterString.allocationSize(value.chat) +
        FfiConverterUInt64.allocationSize(value.since) +
        0;
  }
}

class WalletView {
  final WalletKind kind;
  final String name;
  final int connectedAt;
  final int? expiresAt;
  final WalletStanding standing;
  const WalletView({
    required this.kind,
    required this.name,
    required this.connectedAt,
    this.expiresAt,
    required this.standing,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is WalletView &&
          kind == other.kind &&
          name == other.name &&
          connectedAt == other.connectedAt &&
          expiresAt == other.expiresAt &&
          standing == other.standing;
  @override
  get hashCode => (kind, name, connectedAt, expiresAt, standing).hashCode;
}

class FfiConverterWalletView {
  static WalletView lift(RustBuffer buf) {
    return FfiConverterWalletView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<WalletView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final kind_lifted = FfiConverterWalletKind.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final kind = kind_lifted.value;
    new_offset += kind_lifted.bytesRead;
    final name_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    final connectedAt_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final connectedAt = connectedAt_lifted.value;
    new_offset += connectedAt_lifted.bytesRead;
    final expiresAt_lifted = FfiConverterOptionalUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final expiresAt = expiresAt_lifted.value;
    new_offset += expiresAt_lifted.bytesRead;
    final standing_lifted = FfiConverterWalletStanding.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final standing = standing_lifted.value;
    new_offset += standing_lifted.bytesRead;
    return LiftRetVal(
      WalletView(
        kind: kind,
        name: name,
        connectedAt: connectedAt,
        expiresAt: expiresAt,
        standing: standing,
      ),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(WalletView value) {
    final total_length =
        FfiConverterWalletKind.allocationSize(value.kind) +
        FfiConverterString.allocationSize(value.name) +
        FfiConverterUInt64.allocationSize(value.connectedAt) +
        FfiConverterOptionalUInt64.allocationSize(value.expiresAt) +
        FfiConverterWalletStanding.allocationSize(value.standing) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(WalletView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterWalletKind.write(
      value.kind,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.name,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt64.write(
      value.connectedAt,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalUInt64.write(
      value.expiresAt,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterWalletStanding.write(
      value.standing,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(WalletView value) {
    return FfiConverterWalletKind.allocationSize(value.kind) +
        FfiConverterString.allocationSize(value.name) +
        FfiConverterUInt64.allocationSize(value.connectedAt) +
        FfiConverterOptionalUInt64.allocationSize(value.expiresAt) +
        FfiConverterWalletStanding.allocationSize(value.standing) +
        0;
  }
}

class CountryView {
  final String code;
  final String name;
  final CountryZones zones;
  const CountryView({
    required this.code,
    required this.name,
    required this.zones,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is CountryView &&
          code == other.code &&
          name == other.name &&
          zones == other.zones;
  @override
  get hashCode => (code, name, zones).hashCode;
}

class FfiConverterCountryView {
  static CountryView lift(RustBuffer buf) {
    return FfiConverterCountryView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<CountryView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final code_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final code = code_lifted.value;
    new_offset += code_lifted.bytesRead;
    final name_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    final zones_lifted = FfiConverterCountryZones.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final zones = zones_lifted.value;
    new_offset += zones_lifted.bytesRead;
    return LiftRetVal(
      CountryView(code: code, name: name, zones: zones),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(CountryView value) {
    final total_length =
        FfiConverterString.allocationSize(value.code) +
        FfiConverterString.allocationSize(value.name) +
        FfiConverterCountryZones.allocationSize(value.zones) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(CountryView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.code,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.name,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterCountryZones.write(
      value.zones,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(CountryView value) {
    return FfiConverterString.allocationSize(value.code) +
        FfiConverterString.allocationSize(value.name) +
        FfiConverterCountryZones.allocationSize(value.zones) +
        0;
  }
}

class PlaceView {
  final String name;
  final String zone;
  const PlaceView({required this.name, required this.zone});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is PlaceView && name == other.name && zone == other.zone;
  @override
  get hashCode => (name, zone).hashCode;
}

class FfiConverterPlaceView {
  static PlaceView lift(RustBuffer buf) {
    return FfiConverterPlaceView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<PlaceView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final name_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    final zone_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final zone = zone_lifted.value;
    new_offset += zone_lifted.bytesRead;
    return LiftRetVal(
      PlaceView(name: name, zone: zone),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(PlaceView value) {
    final total_length =
        FfiConverterString.allocationSize(value.name) +
        FfiConverterString.allocationSize(value.zone) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(PlaceView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.name,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.zone,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(PlaceView value) {
    return FfiConverterString.allocationSize(value.name) +
        FfiConverterString.allocationSize(value.zone) +
        0;
  }
}

class ZoneView {
  final String country;
  final String name;
  final String place;
  const ZoneView({
    required this.country,
    required this.name,
    required this.place,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ZoneView &&
          country == other.country &&
          name == other.name &&
          place == other.place;
  @override
  get hashCode => (country, name, place).hashCode;
}

class FfiConverterZoneView {
  static ZoneView lift(RustBuffer buf) {
    return FfiConverterZoneView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ZoneView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final country_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final country = country_lifted.value;
    new_offset += country_lifted.bytesRead;
    final name_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    final place_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final place = place_lifted.value;
    new_offset += place_lifted.bytesRead;
    return LiftRetVal(
      ZoneView(country: country, name: name, place: place),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(ZoneView value) {
    final total_length =
        FfiConverterString.allocationSize(value.country) +
        FfiConverterString.allocationSize(value.name) +
        FfiConverterString.allocationSize(value.place) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(ZoneView value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.country,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.name,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      value.place,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(ZoneView value) {
    return FfiConverterString.allocationSize(value.country) +
        FfiConverterString.allocationSize(value.name) +
        FfiConverterString.allocationSize(value.place) +
        0;
  }
}

enum FileKind { file, dir, other }

class FfiConverterFileKind {
  static LiftRetVal<FileKind> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(FileKind.file, 4);
      case 2:
        return LiftRetVal(FileKind.dir, 4);
      case 3:
        return LiftRetVal(FileKind.other, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static FileKind lift(RustBuffer buffer) {
    return FfiConverterFileKind.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(FileKind input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(FileKind _value) {
    return 4;
  }

  static int write(FileKind value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

sealed class FileState {
  const FileState();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterFileState {
  static FileState lift(RustBuffer buffer) {
    return FfiConverterFileState.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<FileState> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = LoadingFileState.read(subview);
        return LiftRetVal<FileState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = TextFileState.read(subview);
        return LiftRetVal<FileState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = BinaryFileState.read(subview);
        return LiftRetVal<FileState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 4:
        final lifted = TooLargeFileState.read(subview);
        return LiftRetVal<FileState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 5:
        final lifted = FailedFileState.read(subview);
        return LiftRetVal<FileState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(FileState value) {
    return value.lower();
  }

  static int allocationSize(FileState value) {
    return value.allocationSize();
  }

  static int write(FileState value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class LoadingFileState extends FileState {
  const LoadingFileState();
  LoadingFileState._();
  static LiftRetVal<LoadingFileState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(LoadingFileState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is LoadingFileState;
  @override
  get hashCode => 0;
}

class TextFileState extends FileState {
  final int size;
  final String text;
  final List<MdBlock>? markdown;
  const TextFileState({required this.size, required this.text, this.markdown});
  TextFileState._(
    int this.size,
    String this.text,
    List<MdBlock>? this.markdown,
  );
  static LiftRetVal<TextFileState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final size_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final size = size_lifted.value;
    new_offset += size_lifted.bytesRead;
    final text_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final text = text_lifted.value;
    new_offset += text_lifted.bytesRead;
    final markdown_lifted = FfiConverterOptionalSequenceMdBlock.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final markdown = markdown_lifted.value;
    new_offset += markdown_lifted.bytesRead;
    return LiftRetVal(TextFileState._(size, text, markdown), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterUInt64.allocationSize(size) +
        FfiConverterString.allocationSize(text) +
        FfiConverterOptionalSequenceMdBlock.allocationSize(markdown) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterUInt64.write(
      size,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      text,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalSequenceMdBlock.write(
      markdown,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is TextFileState &&
          size == other.size &&
          text == other.text &&
          _uniffiDeepEquals(markdown, other.markdown);
  @override
  get hashCode => (size, text, _uniffiDeepHash(markdown)).hashCode;
}

class BinaryFileState extends FileState {
  final int size;
  final Uint8List data;
  const BinaryFileState({required this.size, required this.data});
  BinaryFileState._(int this.size, Uint8List this.data);
  static LiftRetVal<BinaryFileState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final size_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final size = size_lifted.value;
    new_offset += size_lifted.bytesRead;
    final data_lifted = FfiConverterUint8List.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final data = data_lifted.value;
    new_offset += data_lifted.bytesRead;
    return LiftRetVal(BinaryFileState._(size, data), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterUInt64.allocationSize(size) +
        FfiConverterUint8List.allocationSize(data) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterUInt64.write(
      size,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUint8List.write(
      data,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is BinaryFileState &&
          size == other.size &&
          _uniffiDeepEquals(data, other.data);
  @override
  get hashCode => (size, _uniffiDeepHash(data)).hashCode;
}

class TooLargeFileState extends FileState {
  final int size;
  final int limit;
  const TooLargeFileState({required this.size, required this.limit});
  TooLargeFileState._(int this.size, int this.limit);
  static LiftRetVal<TooLargeFileState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final size_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final size = size_lifted.value;
    new_offset += size_lifted.bytesRead;
    final limit_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final limit = limit_lifted.value;
    new_offset += limit_lifted.bytesRead;
    return LiftRetVal(TooLargeFileState._(size, limit), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterUInt64.allocationSize(size) +
        FfiConverterUInt64.allocationSize(limit) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 4);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterUInt64.write(
      size,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt64.write(
      limit,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is TooLargeFileState && size == other.size && limit == other.limit;
  @override
  get hashCode => (size, limit).hashCode;
}

class FailedFileState extends FileState {
  final String why;
  const FailedFileState({required this.why});
  FailedFileState._(String this.why);
  static LiftRetVal<FailedFileState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final why_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final why = why_lifted.value;
    new_offset += why_lifted.bytesRead;
    return LiftRetVal(FailedFileState._(why), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(why) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 5);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      why,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is FailedFileState && why == other.why;
  @override
  get hashCode => why.hashCode;
}

sealed class FolderState {
  const FolderState();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterFolderState {
  static FolderState lift(RustBuffer buffer) {
    return FfiConverterFolderState.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<FolderState> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = LoadingFolderState.read(subview);
        return LiftRetVal<FolderState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = ListedFolderState.read(subview);
        return LiftRetVal<FolderState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = FailedFolderState.read(subview);
        return LiftRetVal<FolderState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(FolderState value) {
    return value.lower();
  }

  static int allocationSize(FolderState value) {
    return value.allocationSize();
  }

  static int write(FolderState value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class LoadingFolderState extends FolderState {
  const LoadingFolderState();
  LoadingFolderState._();
  static LiftRetVal<LoadingFolderState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(LoadingFolderState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is LoadingFolderState;
  @override
  get hashCode => 0;
}

class ListedFolderState extends FolderState {
  final List<FileEntryView> entries;
  final bool more;
  final bool readOnly;
  const ListedFolderState({
    required this.entries,
    required this.more,
    required this.readOnly,
  });
  ListedFolderState._(
    List<FileEntryView> this.entries,
    bool this.more,
    bool this.readOnly,
  );
  static LiftRetVal<ListedFolderState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final entries_lifted = FfiConverterSequenceFileEntryView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final entries = entries_lifted.value;
    new_offset += entries_lifted.bytesRead;
    final more_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final more = more_lifted.value;
    new_offset += more_lifted.bytesRead;
    final readOnly_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final readOnly = readOnly_lifted.value;
    new_offset += readOnly_lifted.bytesRead;
    return LiftRetVal(ListedFolderState._(entries, more, readOnly), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSequenceFileEntryView.allocationSize(entries) +
        FfiConverterBool.allocationSize(more) +
        FfiConverterBool.allocationSize(readOnly) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSequenceFileEntryView.write(
      entries,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      more,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      readOnly,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ListedFolderState &&
          _uniffiDeepEquals(entries, other.entries) &&
          more == other.more &&
          readOnly == other.readOnly;
  @override
  get hashCode => (_uniffiDeepHash(entries), more, readOnly).hashCode;
}

class FailedFolderState extends FolderState {
  final String why;
  const FailedFolderState({required this.why});
  FailedFolderState._(String this.why);
  static LiftRetVal<FailedFolderState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final why_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final why = why_lifted.value;
    new_offset += why_lifted.bytesRead;
    return LiftRetVal(FailedFolderState._(why), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(why) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      why,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is FailedFolderState && why == other.why;
  @override
  get hashCode => why.hashCode;
}

sealed class AboutField {
  const AboutField();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterAboutField {
  static AboutField lift(RustBuffer buffer) {
    return FfiConverterAboutField.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<AboutField> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = NameAboutField.read(subview);
        return LiftRetVal<AboutField>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = TzAboutField.read(subview);
        return LiftRetVal<AboutField>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(AboutField value) {
    return value.lower();
  }

  static int allocationSize(AboutField value) {
    return value.allocationSize();
  }

  static int write(AboutField value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class NameAboutField extends AboutField {
  final String name;
  const NameAboutField({required this.name});
  NameAboutField._(String this.name);
  static LiftRetVal<NameAboutField> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final name_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    return LiftRetVal(NameAboutField._(name), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(name) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      name,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is NameAboutField && name == other.name;
  @override
  get hashCode => name.hashCode;
}

class TzAboutField extends AboutField {
  final String? tz;
  const TzAboutField({this.tz});
  TzAboutField._(String? this.tz);
  static LiftRetVal<TzAboutField> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final tz_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final tz = tz_lifted.value;
    new_offset += tz_lifted.bytesRead;
    return LiftRetVal(TzAboutField._(tz), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterOptionalString.allocationSize(tz) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterOptionalString.write(
      tz,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is TzAboutField && tz == other.tz;
  @override
  get hashCode => tz.hashCode;
}

sealed class Intent {
  const Intent();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterIntent {
  static Intent lift(RustBuffer buffer) {
    return FfiConverterIntent.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<Intent> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = SignUpIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = UseHereIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = ResetDeviceIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 4:
        final lifted = DiscardSignUpIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 5:
        final lifted = SignInIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 6:
        final lifted = RecoverIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 7:
        final lifted = EnterCodeIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 8:
        final lifted = ResendCodeIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 9:
        final lifted = ResumeCodeIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 10:
        final lifted = CancelCodeIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 11:
        final lifted = RecoveryCodeSavedIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 12:
        final lifted = UnlockIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 13:
        final lifted = LockIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 14:
        final lifted = KeepUnlockedIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 15:
        final lifted = ConsentToModelsIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 16:
        final lifted = SignOutIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 17:
        final lifted = ChangePasswordIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 18:
        final lifted = ReplaceRecoveryCodeIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 19:
        final lifted = CancelRecoveryCodeIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 20:
        final lifted = DeleteAccountIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 21:
        final lifted = DismissAccountDeletionIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 22:
        final lifted = SetEmailIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 23:
        final lifted = ConfirmEmailIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 24:
        final lifted = ResendEmailCodeIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 25:
        final lifted = CancelEmailChangeIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 26:
        final lifted = RemoveEmailIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 27:
        final lifted = OpenChatIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 28:
        final lifted = SendIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 29:
        final lifted = SetTimeZoneIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 30:
        final lifted = StopIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 31:
        final lifted = RewindIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 32:
        final lifted = EditIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 33:
        final lifted = RegenerateIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 34:
        final lifted = ShowBranchIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 35:
        final lifted = ForkIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 36:
        final lifted = RenameIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 37:
        final lifted = SetModelIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 38:
        final lifted = DeleteIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 39:
        final lifted = ApproveIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 40:
        final lifted = SearchIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 41:
        final lifted = FocusIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 42:
        final lifted = TypingIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 43:
        final lifted = TapIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 44:
        final lifted = SelectHomeIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 45:
        final lifted = WakeIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 46:
        final lifted = StartOverIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 47:
        final lifted = UpdateLexebotIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 48:
        final lifted = PairIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 49:
        final lifted = DeleteHomeIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 50:
        final lifted = OpenAttachIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 51:
        final lifted = ApproveAttachIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 52:
        final lifted = CancelAttachIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 53:
        final lifted = OpenCreditsIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 54:
        final lifted = MoreCreditsIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 55:
        final lifted = RefreshCreditsIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 56:
        final lifted = PlanCheckoutIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 57:
        final lifted = TopUpIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 58:
        final lifted = OpenPortalIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 59:
        final lifted = SetRenewalIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 60:
        final lifted = CheckPaymentIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 61:
        final lifted = DismissPaymentIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 62:
        final lifted = ConnectLexeIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 63:
        final lifted = ConnectNwcIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 64:
        final lifted = PasteWalletIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 65:
        final lifted = WalletReturnedIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 66:
        final lifted = DismissConnectIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 67:
        final lifted = DisconnectWalletIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 68:
        final lifted = SetSettingsIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 69:
        final lifted = SetMemoryIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 70:
        final lifted = SetAboutIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 71:
        final lifted = SaveRoutineIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 72:
        final lifted = DeleteRoutineIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 73:
        final lifted = RunRoutineIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 74:
        final lifted = ConnectIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 75:
        final lifted = DismissConnectionIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 76:
        final lifted = DisconnectIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 77:
        final lifted = ListFilesIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 78:
        final lifted = ReadFileIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 79:
        final lifted = CloseFileIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 80:
        final lifted = PutSecretIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 81:
        final lifted = DeleteSecretIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 82:
        final lifted = DismissSecretChangeIntent.read(subview);
        return LiftRetVal<Intent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(Intent value) {
    return value.lower();
  }

  static int allocationSize(Intent value) {
    return value.allocationSize();
  }

  static int write(Intent value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class SignUpIntent extends Intent {
  final Secret password;
  final String? email;
  final String? invite;
  const SignUpIntent({required this.password, this.email, this.invite});
  SignUpIntent._(Secret this.password, String? this.email, String? this.invite);
  static LiftRetVal<SignUpIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final password_lifted = FfiConverterSecret.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final password = password_lifted.value;
    new_offset += password_lifted.bytesRead;
    final email_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final email = email_lifted.value;
    new_offset += email_lifted.bytesRead;
    final invite_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final invite = invite_lifted.value;
    new_offset += invite_lifted.bytesRead;
    return LiftRetVal(SignUpIntent._(password, email, invite), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSecret.allocationSize(password) +
        FfiConverterOptionalString.allocationSize(email) +
        FfiConverterOptionalString.allocationSize(invite) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSecret.write(
      password,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      email,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      invite,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is SignUpIntent &&
          password == other.password &&
          email == other.email &&
          invite == other.invite;
  @override
  get hashCode => (password, email, invite).hashCode;
}

class UseHereIntent extends Intent {
  const UseHereIntent();
  UseHereIntent._();
  static LiftRetVal<UseHereIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(UseHereIntent._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is UseHereIntent;
  @override
  get hashCode => 0;
}

class ResetDeviceIntent extends Intent {
  const ResetDeviceIntent();
  ResetDeviceIntent._();
  static LiftRetVal<ResetDeviceIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(ResetDeviceIntent._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is ResetDeviceIntent;
  @override
  get hashCode => 0;
}

class DiscardSignUpIntent extends Intent {
  const DiscardSignUpIntent();
  DiscardSignUpIntent._();
  static LiftRetVal<DiscardSignUpIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(DiscardSignUpIntent._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 4);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is DiscardSignUpIntent;
  @override
  get hashCode => 0;
}

class SignInIntent extends Intent {
  final String name;
  final Secret password;
  const SignInIntent({required this.name, required this.password});
  SignInIntent._(String this.name, Secret this.password);
  static LiftRetVal<SignInIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final name_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    final password_lifted = FfiConverterSecret.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final password = password_lifted.value;
    new_offset += password_lifted.bytesRead;
    return LiftRetVal(SignInIntent._(name, password), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(name) +
        FfiConverterSecret.allocationSize(password) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 5);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      name,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSecret.write(
      password,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is SignInIntent && name == other.name && password == other.password;
  @override
  get hashCode => (name, password).hashCode;
}

class RecoverIntent extends Intent {
  final Secret code;
  final Secret password;
  const RecoverIntent({required this.code, required this.password});
  RecoverIntent._(Secret this.code, Secret this.password);
  static LiftRetVal<RecoverIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final code_lifted = FfiConverterSecret.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final code = code_lifted.value;
    new_offset += code_lifted.bytesRead;
    final password_lifted = FfiConverterSecret.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final password = password_lifted.value;
    new_offset += password_lifted.bytesRead;
    return LiftRetVal(RecoverIntent._(code, password), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSecret.allocationSize(code) +
        FfiConverterSecret.allocationSize(password) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 6);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSecret.write(
      code,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSecret.write(
      password,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is RecoverIntent &&
          code == other.code &&
          password == other.password;
  @override
  get hashCode => (code, password).hashCode;
}

class EnterCodeIntent extends Intent {
  final Secret code;
  final Secret? password;
  const EnterCodeIntent({required this.code, this.password});
  EnterCodeIntent._(Secret this.code, Secret? this.password);
  static LiftRetVal<EnterCodeIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final code_lifted = FfiConverterSecret.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final code = code_lifted.value;
    new_offset += code_lifted.bytesRead;
    final password_lifted = FfiConverterOptionalSecret.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final password = password_lifted.value;
    new_offset += password_lifted.bytesRead;
    return LiftRetVal(EnterCodeIntent._(code, password), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSecret.allocationSize(code) +
        FfiConverterOptionalSecret.allocationSize(password) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 7);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSecret.write(
      code,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalSecret.write(
      password,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is EnterCodeIntent &&
          code == other.code &&
          password == other.password;
  @override
  get hashCode => (code, password).hashCode;
}

class ResendCodeIntent extends Intent {
  final Secret? password;
  const ResendCodeIntent({this.password});
  ResendCodeIntent._(Secret? this.password);
  static LiftRetVal<ResendCodeIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final password_lifted = FfiConverterOptionalSecret.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final password = password_lifted.value;
    new_offset += password_lifted.bytesRead;
    return LiftRetVal(ResendCodeIntent._(password), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterOptionalSecret.allocationSize(password) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 8);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterOptionalSecret.write(
      password,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ResendCodeIntent && password == other.password;
  @override
  get hashCode => password.hashCode;
}

class ResumeCodeIntent extends Intent {
  final CodeTask task;
  final Secret flow;
  final String email;
  final bool mailKept;
  final String? invite;
  final int inviteMonths;
  final int mailedAt;
  const ResumeCodeIntent({
    required this.task,
    required this.flow,
    required this.email,
    required this.mailKept,
    this.invite,
    required this.inviteMonths,
    required this.mailedAt,
  });
  ResumeCodeIntent._(
    CodeTask this.task,
    Secret this.flow,
    String this.email,
    bool this.mailKept,
    String? this.invite,
    int this.inviteMonths,
    int this.mailedAt,
  );
  static LiftRetVal<ResumeCodeIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final task_int = buf.buffer.asByteData(new_offset).getInt32(0);
    final task = FfiConverterCodeTask.lift(
      toRustBuffer(createUint8ListFromInt(task_int)),
    );
    new_offset += 4;
    final flow_lifted = FfiConverterSecret.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final flow = flow_lifted.value;
    new_offset += flow_lifted.bytesRead;
    final email_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final email = email_lifted.value;
    new_offset += email_lifted.bytesRead;
    final mailKept_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final mailKept = mailKept_lifted.value;
    new_offset += mailKept_lifted.bytesRead;
    final invite_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final invite = invite_lifted.value;
    new_offset += invite_lifted.bytesRead;
    final inviteMonths_lifted = FfiConverterUInt32.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final inviteMonths = inviteMonths_lifted.value;
    new_offset += inviteMonths_lifted.bytesRead;
    final mailedAt_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final mailedAt = mailedAt_lifted.value;
    new_offset += mailedAt_lifted.bytesRead;
    return LiftRetVal(
      ResumeCodeIntent._(
        task,
        flow,
        email,
        mailKept,
        invite,
        inviteMonths,
        mailedAt,
      ),
      new_offset,
    );
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4 +
        FfiConverterSecret.allocationSize(flow) +
        FfiConverterString.allocationSize(email) +
        FfiConverterBool.allocationSize(mailKept) +
        FfiConverterOptionalString.allocationSize(invite) +
        FfiConverterUInt32.allocationSize(inviteMonths) +
        FfiConverterUInt64.allocationSize(mailedAt) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 9);
    int new_offset = buf.offsetInBytes + 4;
    final task_buffer = FfiConverterCodeTask.lower(task);
    final task_int = task_buffer.asUint8List().buffer.asByteData().getInt32(0);
    buf.buffer.asByteData(new_offset).setInt32(0, task_int);
    new_offset += 4;
    new_offset += FfiConverterSecret.write(
      flow,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      email,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      mailKept,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      invite,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt32.write(
      inviteMonths,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt64.write(
      mailedAt,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ResumeCodeIntent &&
          task == other.task &&
          flow == other.flow &&
          email == other.email &&
          mailKept == other.mailKept &&
          invite == other.invite &&
          inviteMonths == other.inviteMonths &&
          mailedAt == other.mailedAt;
  @override
  get hashCode =>
      (task, flow, email, mailKept, invite, inviteMonths, mailedAt).hashCode;
}

class CancelCodeIntent extends Intent {
  const CancelCodeIntent();
  CancelCodeIntent._();
  static LiftRetVal<CancelCodeIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(CancelCodeIntent._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 10);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is CancelCodeIntent;
  @override
  get hashCode => 0;
}

class RecoveryCodeSavedIntent extends Intent {
  const RecoveryCodeSavedIntent();
  RecoveryCodeSavedIntent._();
  static LiftRetVal<RecoveryCodeSavedIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(RecoveryCodeSavedIntent._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 11);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is RecoveryCodeSavedIntent;
  @override
  get hashCode => 0;
}

class UnlockIntent extends Intent {
  final Secret password;
  const UnlockIntent({required this.password});
  UnlockIntent._(Secret this.password);
  static LiftRetVal<UnlockIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final password_lifted = FfiConverterSecret.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final password = password_lifted.value;
    new_offset += password_lifted.bytesRead;
    return LiftRetVal(UnlockIntent._(password), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSecret.allocationSize(password) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 12);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSecret.write(
      password,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is UnlockIntent && password == other.password;
  @override
  get hashCode => password.hashCode;
}

class LockIntent extends Intent {
  const LockIntent();
  LockIntent._();
  static LiftRetVal<LockIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(LockIntent._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 13);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is LockIntent;
  @override
  get hashCode => 0;
}

class KeepUnlockedIntent extends Intent {
  final bool keep;
  const KeepUnlockedIntent({required this.keep});
  KeepUnlockedIntent._(bool this.keep);
  static LiftRetVal<KeepUnlockedIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final keep_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final keep = keep_lifted.value;
    new_offset += keep_lifted.bytesRead;
    return LiftRetVal(KeepUnlockedIntent._(keep), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterBool.allocationSize(keep) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 14);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterBool.write(
      keep,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is KeepUnlockedIntent && keep == other.keep;
  @override
  get hashCode => keep.hashCode;
}

class ConsentToModelsIntent extends Intent {
  const ConsentToModelsIntent();
  ConsentToModelsIntent._();
  static LiftRetVal<ConsentToModelsIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(ConsentToModelsIntent._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 15);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is ConsentToModelsIntent;
  @override
  get hashCode => 0;
}

class SignOutIntent extends Intent {
  const SignOutIntent();
  SignOutIntent._();
  static LiftRetVal<SignOutIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(SignOutIntent._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 16);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is SignOutIntent;
  @override
  get hashCode => 0;
}

class ChangePasswordIntent extends Intent {
  final Secret current;
  final Secret password;
  const ChangePasswordIntent({required this.current, required this.password});
  ChangePasswordIntent._(Secret this.current, Secret this.password);
  static LiftRetVal<ChangePasswordIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final current_lifted = FfiConverterSecret.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final current = current_lifted.value;
    new_offset += current_lifted.bytesRead;
    final password_lifted = FfiConverterSecret.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final password = password_lifted.value;
    new_offset += password_lifted.bytesRead;
    return LiftRetVal(ChangePasswordIntent._(current, password), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSecret.allocationSize(current) +
        FfiConverterSecret.allocationSize(password) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 17);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSecret.write(
      current,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSecret.write(
      password,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ChangePasswordIntent &&
          current == other.current &&
          password == other.password;
  @override
  get hashCode => (current, password).hashCode;
}

class ReplaceRecoveryCodeIntent extends Intent {
  final Secret password;
  const ReplaceRecoveryCodeIntent({required this.password});
  ReplaceRecoveryCodeIntent._(Secret this.password);
  static LiftRetVal<ReplaceRecoveryCodeIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final password_lifted = FfiConverterSecret.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final password = password_lifted.value;
    new_offset += password_lifted.bytesRead;
    return LiftRetVal(ReplaceRecoveryCodeIntent._(password), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSecret.allocationSize(password) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 18);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSecret.write(
      password,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ReplaceRecoveryCodeIntent && password == other.password;
  @override
  get hashCode => password.hashCode;
}

class CancelRecoveryCodeIntent extends Intent {
  const CancelRecoveryCodeIntent();
  CancelRecoveryCodeIntent._();
  static LiftRetVal<CancelRecoveryCodeIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(CancelRecoveryCodeIntent._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 19);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is CancelRecoveryCodeIntent;
  @override
  get hashCode => 0;
}

class DeleteAccountIntent extends Intent {
  final Secret password;
  const DeleteAccountIntent({required this.password});
  DeleteAccountIntent._(Secret this.password);
  static LiftRetVal<DeleteAccountIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final password_lifted = FfiConverterSecret.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final password = password_lifted.value;
    new_offset += password_lifted.bytesRead;
    return LiftRetVal(DeleteAccountIntent._(password), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSecret.allocationSize(password) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 20);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSecret.write(
      password,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is DeleteAccountIntent && password == other.password;
  @override
  get hashCode => password.hashCode;
}

class DismissAccountDeletionIntent extends Intent {
  const DismissAccountDeletionIntent();
  DismissAccountDeletionIntent._();
  static LiftRetVal<DismissAccountDeletionIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(DismissAccountDeletionIntent._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 21);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is DismissAccountDeletionIntent;
  @override
  get hashCode => 0;
}

class SetEmailIntent extends Intent {
  final String email;
  const SetEmailIntent({required this.email});
  SetEmailIntent._(String this.email);
  static LiftRetVal<SetEmailIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final email_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final email = email_lifted.value;
    new_offset += email_lifted.bytesRead;
    return LiftRetVal(SetEmailIntent._(email), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(email) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 22);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      email,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is SetEmailIntent && email == other.email;
  @override
  get hashCode => email.hashCode;
}

class ConfirmEmailIntent extends Intent {
  final Secret code;
  final Secret password;
  const ConfirmEmailIntent({required this.code, required this.password});
  ConfirmEmailIntent._(Secret this.code, Secret this.password);
  static LiftRetVal<ConfirmEmailIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final code_lifted = FfiConverterSecret.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final code = code_lifted.value;
    new_offset += code_lifted.bytesRead;
    final password_lifted = FfiConverterSecret.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final password = password_lifted.value;
    new_offset += password_lifted.bytesRead;
    return LiftRetVal(ConfirmEmailIntent._(code, password), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSecret.allocationSize(code) +
        FfiConverterSecret.allocationSize(password) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 23);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSecret.write(
      code,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSecret.write(
      password,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ConfirmEmailIntent &&
          code == other.code &&
          password == other.password;
  @override
  get hashCode => (code, password).hashCode;
}

class ResendEmailCodeIntent extends Intent {
  const ResendEmailCodeIntent();
  ResendEmailCodeIntent._();
  static LiftRetVal<ResendEmailCodeIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(ResendEmailCodeIntent._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 24);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is ResendEmailCodeIntent;
  @override
  get hashCode => 0;
}

class CancelEmailChangeIntent extends Intent {
  const CancelEmailChangeIntent();
  CancelEmailChangeIntent._();
  static LiftRetVal<CancelEmailChangeIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(CancelEmailChangeIntent._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 25);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is CancelEmailChangeIntent;
  @override
  get hashCode => 0;
}

class RemoveEmailIntent extends Intent {
  final Secret password;
  const RemoveEmailIntent({required this.password});
  RemoveEmailIntent._(Secret this.password);
  static LiftRetVal<RemoveEmailIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final password_lifted = FfiConverterSecret.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final password = password_lifted.value;
    new_offset += password_lifted.bytesRead;
    return LiftRetVal(RemoveEmailIntent._(password), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSecret.allocationSize(password) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 26);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSecret.write(
      password,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is RemoveEmailIntent && password == other.password;
  @override
  get hashCode => password.hashCode;
}

class OpenChatIntent extends Intent {
  final String? chat;
  const OpenChatIntent({this.chat});
  OpenChatIntent._(String? this.chat);
  static LiftRetVal<OpenChatIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final chat_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final chat = chat_lifted.value;
    new_offset += chat_lifted.bytesRead;
    return LiftRetVal(OpenChatIntent._(chat), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterOptionalString.allocationSize(chat) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 27);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterOptionalString.write(
      chat,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is OpenChatIntent && chat == other.chat;
  @override
  get hashCode => chat.hashCode;
}

class SendIntent extends Intent {
  final String? chat;
  final String text;
  final String? model;
  final List<AttachmentView> attachments;
  const SendIntent({
    this.chat,
    required this.text,
    this.model,
    this.attachments = const [],
  });
  SendIntent._(
    String? this.chat,
    String this.text,
    String? this.model,
    List<AttachmentView> this.attachments,
  );
  static LiftRetVal<SendIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final chat_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final chat = chat_lifted.value;
    new_offset += chat_lifted.bytesRead;
    final text_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final text = text_lifted.value;
    new_offset += text_lifted.bytesRead;
    final model_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final model = model_lifted.value;
    new_offset += model_lifted.bytesRead;
    final attachments_lifted = FfiConverterSequenceAttachmentView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final attachments = attachments_lifted.value;
    new_offset += attachments_lifted.bytesRead;
    return LiftRetVal(SendIntent._(chat, text, model, attachments), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterOptionalString.allocationSize(chat) +
        FfiConverterString.allocationSize(text) +
        FfiConverterOptionalString.allocationSize(model) +
        FfiConverterSequenceAttachmentView.allocationSize(attachments) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 28);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterOptionalString.write(
      chat,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      text,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      model,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceAttachmentView.write(
      attachments,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is SendIntent &&
          chat == other.chat &&
          text == other.text &&
          model == other.model &&
          _uniffiDeepEquals(attachments, other.attachments);
  @override
  get hashCode => (chat, text, model, _uniffiDeepHash(attachments)).hashCode;
}

class SetTimeZoneIntent extends Intent {
  final String? tz;
  const SetTimeZoneIntent({this.tz});
  SetTimeZoneIntent._(String? this.tz);
  static LiftRetVal<SetTimeZoneIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final tz_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final tz = tz_lifted.value;
    new_offset += tz_lifted.bytesRead;
    return LiftRetVal(SetTimeZoneIntent._(tz), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterOptionalString.allocationSize(tz) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 29);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterOptionalString.write(
      tz,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is SetTimeZoneIntent && tz == other.tz;
  @override
  get hashCode => tz.hashCode;
}

class StopIntent extends Intent {
  final String chat;
  const StopIntent({required this.chat});
  StopIntent._(String this.chat);
  static LiftRetVal<StopIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final chat_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final chat = chat_lifted.value;
    new_offset += chat_lifted.bytesRead;
    return LiftRetVal(StopIntent._(chat), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(chat) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 30);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      chat,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is StopIntent && chat == other.chat;
  @override
  get hashCode => chat.hashCode;
}

class RewindIntent extends Intent {
  final String chat;
  final String node;
  const RewindIntent({required this.chat, required this.node});
  RewindIntent._(String this.chat, String this.node);
  static LiftRetVal<RewindIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final chat_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final chat = chat_lifted.value;
    new_offset += chat_lifted.bytesRead;
    final node_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final node = node_lifted.value;
    new_offset += node_lifted.bytesRead;
    return LiftRetVal(RewindIntent._(chat, node), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(chat) +
        FfiConverterString.allocationSize(node) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 31);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      chat,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      node,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is RewindIntent && chat == other.chat && node == other.node;
  @override
  get hashCode => (chat, node).hashCode;
}

class EditIntent extends Intent {
  final String chat;
  final String node;
  final String text;
  const EditIntent({
    required this.chat,
    required this.node,
    required this.text,
  });
  EditIntent._(String this.chat, String this.node, String this.text);
  static LiftRetVal<EditIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final chat_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final chat = chat_lifted.value;
    new_offset += chat_lifted.bytesRead;
    final node_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final node = node_lifted.value;
    new_offset += node_lifted.bytesRead;
    final text_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final text = text_lifted.value;
    new_offset += text_lifted.bytesRead;
    return LiftRetVal(EditIntent._(chat, node, text), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(chat) +
        FfiConverterString.allocationSize(node) +
        FfiConverterString.allocationSize(text) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 32);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      chat,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      node,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      text,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is EditIntent &&
          chat == other.chat &&
          node == other.node &&
          text == other.text;
  @override
  get hashCode => (chat, node, text).hashCode;
}

class RegenerateIntent extends Intent {
  final String chat;
  final String node;
  const RegenerateIntent({required this.chat, required this.node});
  RegenerateIntent._(String this.chat, String this.node);
  static LiftRetVal<RegenerateIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final chat_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final chat = chat_lifted.value;
    new_offset += chat_lifted.bytesRead;
    final node_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final node = node_lifted.value;
    new_offset += node_lifted.bytesRead;
    return LiftRetVal(RegenerateIntent._(chat, node), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(chat) +
        FfiConverterString.allocationSize(node) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 33);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      chat,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      node,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is RegenerateIntent && chat == other.chat && node == other.node;
  @override
  get hashCode => (chat, node).hashCode;
}

class ShowBranchIntent extends Intent {
  final String chat;
  final String node;
  const ShowBranchIntent({required this.chat, required this.node});
  ShowBranchIntent._(String this.chat, String this.node);
  static LiftRetVal<ShowBranchIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final chat_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final chat = chat_lifted.value;
    new_offset += chat_lifted.bytesRead;
    final node_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final node = node_lifted.value;
    new_offset += node_lifted.bytesRead;
    return LiftRetVal(ShowBranchIntent._(chat, node), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(chat) +
        FfiConverterString.allocationSize(node) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 34);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      chat,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      node,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ShowBranchIntent && chat == other.chat && node == other.node;
  @override
  get hashCode => (chat, node).hashCode;
}

class ForkIntent extends Intent {
  final String chat;
  final String? node;
  const ForkIntent({required this.chat, this.node});
  ForkIntent._(String this.chat, String? this.node);
  static LiftRetVal<ForkIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final chat_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final chat = chat_lifted.value;
    new_offset += chat_lifted.bytesRead;
    final node_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final node = node_lifted.value;
    new_offset += node_lifted.bytesRead;
    return LiftRetVal(ForkIntent._(chat, node), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(chat) +
        FfiConverterOptionalString.allocationSize(node) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 35);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      chat,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      node,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ForkIntent && chat == other.chat && node == other.node;
  @override
  get hashCode => (chat, node).hashCode;
}

class RenameIntent extends Intent {
  final String chat;
  final String title;
  const RenameIntent({required this.chat, required this.title});
  RenameIntent._(String this.chat, String this.title);
  static LiftRetVal<RenameIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final chat_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final chat = chat_lifted.value;
    new_offset += chat_lifted.bytesRead;
    final title_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final title = title_lifted.value;
    new_offset += title_lifted.bytesRead;
    return LiftRetVal(RenameIntent._(chat, title), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(chat) +
        FfiConverterString.allocationSize(title) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 36);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      chat,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      title,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is RenameIntent && chat == other.chat && title == other.title;
  @override
  get hashCode => (chat, title).hashCode;
}

class SetModelIntent extends Intent {
  final String chat;
  final String model;
  const SetModelIntent({required this.chat, required this.model});
  SetModelIntent._(String this.chat, String this.model);
  static LiftRetVal<SetModelIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final chat_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final chat = chat_lifted.value;
    new_offset += chat_lifted.bytesRead;
    final model_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final model = model_lifted.value;
    new_offset += model_lifted.bytesRead;
    return LiftRetVal(SetModelIntent._(chat, model), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(chat) +
        FfiConverterString.allocationSize(model) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 37);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      chat,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      model,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is SetModelIntent && chat == other.chat && model == other.model;
  @override
  get hashCode => (chat, model).hashCode;
}

class DeleteIntent extends Intent {
  final String chat;
  const DeleteIntent({required this.chat});
  DeleteIntent._(String this.chat);
  static LiftRetVal<DeleteIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final chat_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final chat = chat_lifted.value;
    new_offset += chat_lifted.bytesRead;
    return LiftRetVal(DeleteIntent._(chat), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(chat) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 38);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      chat,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is DeleteIntent && chat == other.chat;
  @override
  get hashCode => chat.hashCode;
}

class ApproveIntent extends Intent {
  final String chat;
  final String call;
  final bool allow;
  const ApproveIntent({
    required this.chat,
    required this.call,
    required this.allow,
  });
  ApproveIntent._(String this.chat, String this.call, bool this.allow);
  static LiftRetVal<ApproveIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final chat_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final chat = chat_lifted.value;
    new_offset += chat_lifted.bytesRead;
    final call_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final call = call_lifted.value;
    new_offset += call_lifted.bytesRead;
    final allow_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final allow = allow_lifted.value;
    new_offset += allow_lifted.bytesRead;
    return LiftRetVal(ApproveIntent._(chat, call, allow), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(chat) +
        FfiConverterString.allocationSize(call) +
        FfiConverterBool.allocationSize(allow) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 39);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      chat,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      call,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      allow,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ApproveIntent &&
          chat == other.chat &&
          call == other.call &&
          allow == other.allow;
  @override
  get hashCode => (chat, call, allow).hashCode;
}

class SearchIntent extends Intent {
  final String query;
  const SearchIntent({required this.query});
  SearchIntent._(String this.query);
  static LiftRetVal<SearchIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final query_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final query = query_lifted.value;
    new_offset += query_lifted.bytesRead;
    return LiftRetVal(SearchIntent._(query), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(query) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 40);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      query,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is SearchIntent && query == other.query;
  @override
  get hashCode => query.hashCode;
}

class FocusIntent extends Intent {
  final String? chat;
  const FocusIntent({this.chat});
  FocusIntent._(String? this.chat);
  static LiftRetVal<FocusIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final chat_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final chat = chat_lifted.value;
    new_offset += chat_lifted.bytesRead;
    return LiftRetVal(FocusIntent._(chat), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterOptionalString.allocationSize(chat) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 41);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterOptionalString.write(
      chat,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is FocusIntent && chat == other.chat;
  @override
  get hashCode => chat.hashCode;
}

class TypingIntent extends Intent {
  final String? chat;
  const TypingIntent({this.chat});
  TypingIntent._(String? this.chat);
  static LiftRetVal<TypingIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final chat_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final chat = chat_lifted.value;
    new_offset += chat_lifted.bytesRead;
    return LiftRetVal(TypingIntent._(chat), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterOptionalString.allocationSize(chat) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 42);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterOptionalString.write(
      chat,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is TypingIntent && chat == other.chat;
  @override
  get hashCode => chat.hashCode;
}

class TapIntent extends Intent {
  final String? chat;
  const TapIntent({this.chat});
  TapIntent._(String? this.chat);
  static LiftRetVal<TapIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final chat_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final chat = chat_lifted.value;
    new_offset += chat_lifted.bytesRead;
    return LiftRetVal(TapIntent._(chat), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterOptionalString.allocationSize(chat) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 43);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterOptionalString.write(
      chat,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is TapIntent && chat == other.chat;
  @override
  get hashCode => chat.hashCode;
}

class SelectHomeIntent extends Intent {
  final String home;
  const SelectHomeIntent({required this.home});
  SelectHomeIntent._(String this.home);
  static LiftRetVal<SelectHomeIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final home_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final home = home_lifted.value;
    new_offset += home_lifted.bytesRead;
    return LiftRetVal(SelectHomeIntent._(home), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(home) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 44);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      home,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is SelectHomeIntent && home == other.home;
  @override
  get hashCode => home.hashCode;
}

class WakeIntent extends Intent {
  final String home;
  const WakeIntent({required this.home});
  WakeIntent._(String this.home);
  static LiftRetVal<WakeIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final home_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final home = home_lifted.value;
    new_offset += home_lifted.bytesRead;
    return LiftRetVal(WakeIntent._(home), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(home) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 45);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      home,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is WakeIntent && home == other.home;
  @override
  get hashCode => home.hashCode;
}

class StartOverIntent extends Intent {
  final String home;
  const StartOverIntent({required this.home});
  StartOverIntent._(String this.home);
  static LiftRetVal<StartOverIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final home_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final home = home_lifted.value;
    new_offset += home_lifted.bytesRead;
    return LiftRetVal(StartOverIntent._(home), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(home) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 46);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      home,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is StartOverIntent && home == other.home;
  @override
  get hashCode => home.hashCode;
}

class UpdateLexebotIntent extends Intent {
  final String home;
  const UpdateLexebotIntent({required this.home});
  UpdateLexebotIntent._(String this.home);
  static LiftRetVal<UpdateLexebotIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final home_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final home = home_lifted.value;
    new_offset += home_lifted.bytesRead;
    return LiftRetVal(UpdateLexebotIntent._(home), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(home) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 47);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      home,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is UpdateLexebotIntent && home == other.home;
  @override
  get hashCode => home.hashCode;
}

class PairIntent extends Intent {
  final String home;
  final Secret code;
  const PairIntent({required this.home, required this.code});
  PairIntent._(String this.home, Secret this.code);
  static LiftRetVal<PairIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final home_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final home = home_lifted.value;
    new_offset += home_lifted.bytesRead;
    final code_lifted = FfiConverterSecret.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final code = code_lifted.value;
    new_offset += code_lifted.bytesRead;
    return LiftRetVal(PairIntent._(home, code), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(home) +
        FfiConverterSecret.allocationSize(code) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 48);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      home,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSecret.write(
      code,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is PairIntent && home == other.home && code == other.code;
  @override
  get hashCode => (home, code).hashCode;
}

class DeleteHomeIntent extends Intent {
  final String home;
  final String name;
  const DeleteHomeIntent({required this.home, required this.name});
  DeleteHomeIntent._(String this.home, String this.name);
  static LiftRetVal<DeleteHomeIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final home_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final home = home_lifted.value;
    new_offset += home_lifted.bytesRead;
    final name_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    return LiftRetVal(DeleteHomeIntent._(home, name), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(home) +
        FfiConverterString.allocationSize(name) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 49);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      home,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      name,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is DeleteHomeIntent && home == other.home && name == other.name;
  @override
  get hashCode => (home, name).hashCode;
}

class OpenAttachIntent extends Intent {
  final Secret link;
  const OpenAttachIntent({required this.link});
  OpenAttachIntent._(Secret this.link);
  static LiftRetVal<OpenAttachIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final link_lifted = FfiConverterSecret.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final link = link_lifted.value;
    new_offset += link_lifted.bytesRead;
    return LiftRetVal(OpenAttachIntent._(link), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSecret.allocationSize(link) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 50);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSecret.write(
      link,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is OpenAttachIntent && link == other.link;
  @override
  get hashCode => link.hashCode;
}

class ApproveAttachIntent extends Intent {
  const ApproveAttachIntent();
  ApproveAttachIntent._();
  static LiftRetVal<ApproveAttachIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(ApproveAttachIntent._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 51);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is ApproveAttachIntent;
  @override
  get hashCode => 0;
}

class CancelAttachIntent extends Intent {
  const CancelAttachIntent();
  CancelAttachIntent._();
  static LiftRetVal<CancelAttachIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(CancelAttachIntent._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 52);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is CancelAttachIntent;
  @override
  get hashCode => 0;
}

class OpenCreditsIntent extends Intent {
  const OpenCreditsIntent();
  OpenCreditsIntent._();
  static LiftRetVal<OpenCreditsIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(OpenCreditsIntent._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 53);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is OpenCreditsIntent;
  @override
  get hashCode => 0;
}

class MoreCreditsIntent extends Intent {
  const MoreCreditsIntent();
  MoreCreditsIntent._();
  static LiftRetVal<MoreCreditsIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(MoreCreditsIntent._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 54);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is MoreCreditsIntent;
  @override
  get hashCode => 0;
}

class RefreshCreditsIntent extends Intent {
  const RefreshCreditsIntent();
  RefreshCreditsIntent._();
  static LiftRetVal<RefreshCreditsIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(RefreshCreditsIntent._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 55);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is RefreshCreditsIntent;
  @override
  get hashCode => 0;
}

class PlanCheckoutIntent extends Intent {
  final PayMethod method;
  const PlanCheckoutIntent({required this.method});
  PlanCheckoutIntent._(PayMethod this.method);
  static LiftRetVal<PlanCheckoutIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final method_int = buf.buffer.asByteData(new_offset).getInt32(0);
    final method = FfiConverterPayMethod.lift(
      toRustBuffer(createUint8ListFromInt(method_int)),
    );
    new_offset += 4;
    return LiftRetVal(PlanCheckoutIntent._(method), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4 + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 56);
    int new_offset = buf.offsetInBytes + 4;
    final method_buffer = FfiConverterPayMethod.lower(method);
    final method_int = method_buffer.asUint8List().buffer.asByteData().getInt32(
      0,
    );
    buf.buffer.asByteData(new_offset).setInt32(0, method_int);
    new_offset += 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is PlanCheckoutIntent && method == other.method;
  @override
  get hashCode => method.hashCode;
}

class TopUpIntent extends Intent {
  final int cents;
  final PayMethod method;
  const TopUpIntent({required this.cents, required this.method});
  TopUpIntent._(int this.cents, PayMethod this.method);
  static LiftRetVal<TopUpIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final cents_lifted = FfiConverterInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final cents = cents_lifted.value;
    new_offset += cents_lifted.bytesRead;
    final method_int = buf.buffer.asByteData(new_offset).getInt32(0);
    final method = FfiConverterPayMethod.lift(
      toRustBuffer(createUint8ListFromInt(method_int)),
    );
    new_offset += 4;
    return LiftRetVal(TopUpIntent._(cents, method), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterInt64.allocationSize(cents) + 4 + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 57);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterInt64.write(
      cents,
      Uint8List.view(buf.buffer, new_offset),
    );
    final method_buffer = FfiConverterPayMethod.lower(method);
    final method_int = method_buffer.asUint8List().buffer.asByteData().getInt32(
      0,
    );
    buf.buffer.asByteData(new_offset).setInt32(0, method_int);
    new_offset += 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is TopUpIntent && cents == other.cents && method == other.method;
  @override
  get hashCode => (cents, method).hashCode;
}

class OpenPortalIntent extends Intent {
  const OpenPortalIntent();
  OpenPortalIntent._();
  static LiftRetVal<OpenPortalIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(OpenPortalIntent._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 58);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is OpenPortalIntent;
  @override
  get hashCode => 0;
}

class SetRenewalIntent extends Intent {
  final bool renews;
  const SetRenewalIntent({required this.renews});
  SetRenewalIntent._(bool this.renews);
  static LiftRetVal<SetRenewalIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final renews_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final renews = renews_lifted.value;
    new_offset += renews_lifted.bytesRead;
    return LiftRetVal(SetRenewalIntent._(renews), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterBool.allocationSize(renews) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 59);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterBool.write(
      renews,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is SetRenewalIntent && renews == other.renews;
  @override
  get hashCode => renews.hashCode;
}

class CheckPaymentIntent extends Intent {
  const CheckPaymentIntent();
  CheckPaymentIntent._();
  static LiftRetVal<CheckPaymentIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(CheckPaymentIntent._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 60);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is CheckPaymentIntent;
  @override
  get hashCode => 0;
}

class DismissPaymentIntent extends Intent {
  const DismissPaymentIntent();
  DismissPaymentIntent._();
  static LiftRetVal<DismissPaymentIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(DismissPaymentIntent._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 61);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is DismissPaymentIntent;
  @override
  get hashCode => 0;
}

class ConnectLexeIntent extends Intent {
  const ConnectLexeIntent();
  ConnectLexeIntent._();
  static LiftRetVal<ConnectLexeIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(ConnectLexeIntent._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 62);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is ConnectLexeIntent;
  @override
  get hashCode => 0;
}

class ConnectNwcIntent extends Intent {
  final NwcWallet wallet;
  const ConnectNwcIntent({required this.wallet});
  ConnectNwcIntent._(NwcWallet this.wallet);
  static LiftRetVal<ConnectNwcIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final wallet_int = buf.buffer.asByteData(new_offset).getInt32(0);
    final wallet = FfiConverterNwcWallet.lift(
      toRustBuffer(createUint8ListFromInt(wallet_int)),
    );
    new_offset += 4;
    return LiftRetVal(ConnectNwcIntent._(wallet), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4 + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 63);
    int new_offset = buf.offsetInBytes + 4;
    final wallet_buffer = FfiConverterNwcWallet.lower(wallet);
    final wallet_int = wallet_buffer.asUint8List().buffer.asByteData().getInt32(
      0,
    );
    buf.buffer.asByteData(new_offset).setInt32(0, wallet_int);
    new_offset += 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ConnectNwcIntent && wallet == other.wallet;
  @override
  get hashCode => wallet.hashCode;
}

class PasteWalletIntent extends Intent {
  final Secret uri;
  final NwcWallet? wallet;
  const PasteWalletIntent({required this.uri, this.wallet});
  PasteWalletIntent._(Secret this.uri, NwcWallet? this.wallet);
  static LiftRetVal<PasteWalletIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final uri_lifted = FfiConverterSecret.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final uri = uri_lifted.value;
    new_offset += uri_lifted.bytesRead;
    final wallet_lifted = FfiConverterOptionalNwcWallet.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final wallet = wallet_lifted.value;
    new_offset += wallet_lifted.bytesRead;
    return LiftRetVal(PasteWalletIntent._(uri, wallet), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSecret.allocationSize(uri) +
        FfiConverterOptionalNwcWallet.allocationSize(wallet) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 64);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSecret.write(
      uri,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalNwcWallet.write(
      wallet,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is PasteWalletIntent && uri == other.uri && wallet == other.wallet;
  @override
  get hashCode => (uri, wallet).hashCode;
}

class WalletReturnedIntent extends Intent {
  final String query;
  const WalletReturnedIntent({required this.query});
  WalletReturnedIntent._(String this.query);
  static LiftRetVal<WalletReturnedIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final query_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final query = query_lifted.value;
    new_offset += query_lifted.bytesRead;
    return LiftRetVal(WalletReturnedIntent._(query), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(query) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 65);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      query,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is WalletReturnedIntent && query == other.query;
  @override
  get hashCode => query.hashCode;
}

class DismissConnectIntent extends Intent {
  const DismissConnectIntent();
  DismissConnectIntent._();
  static LiftRetVal<DismissConnectIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(DismissConnectIntent._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 66);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is DismissConnectIntent;
  @override
  get hashCode => 0;
}

class DisconnectWalletIntent extends Intent {
  const DisconnectWalletIntent();
  DisconnectWalletIntent._();
  static LiftRetVal<DisconnectWalletIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(DisconnectWalletIntent._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 67);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is DisconnectWalletIntent;
  @override
  get hashCode => 0;
}

class SetSettingsIntent extends Intent {
  final String? model;
  final ApprovalMode mode;
  final SendMode send;
  final bool memory;
  const SetSettingsIntent({
    this.model,
    required this.mode,
    required this.send,
    required this.memory,
  });
  SetSettingsIntent._(
    String? this.model,
    ApprovalMode this.mode,
    SendMode this.send,
    bool this.memory,
  );
  static LiftRetVal<SetSettingsIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final model_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final model = model_lifted.value;
    new_offset += model_lifted.bytesRead;
    final mode_int = buf.buffer.asByteData(new_offset).getInt32(0);
    final mode = FfiConverterApprovalMode.lift(
      toRustBuffer(createUint8ListFromInt(mode_int)),
    );
    new_offset += 4;
    final send_int = buf.buffer.asByteData(new_offset).getInt32(0);
    final send = FfiConverterSendMode.lift(
      toRustBuffer(createUint8ListFromInt(send_int)),
    );
    new_offset += 4;
    final memory_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final memory = memory_lifted.value;
    new_offset += memory_lifted.bytesRead;
    return LiftRetVal(
      SetSettingsIntent._(model, mode, send, memory),
      new_offset,
    );
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterOptionalString.allocationSize(model) +
        4 +
        4 +
        FfiConverterBool.allocationSize(memory) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 68);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterOptionalString.write(
      model,
      Uint8List.view(buf.buffer, new_offset),
    );
    final mode_buffer = FfiConverterApprovalMode.lower(mode);
    final mode_int = mode_buffer.asUint8List().buffer.asByteData().getInt32(0);
    buf.buffer.asByteData(new_offset).setInt32(0, mode_int);
    new_offset += 4;
    final send_buffer = FfiConverterSendMode.lower(send);
    final send_int = send_buffer.asUint8List().buffer.asByteData().getInt32(0);
    buf.buffer.asByteData(new_offset).setInt32(0, send_int);
    new_offset += 4;
    new_offset += FfiConverterBool.write(
      memory,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is SetSettingsIntent &&
          model == other.model &&
          mode == other.mode &&
          send == other.send &&
          memory == other.memory;
  @override
  get hashCode => (model, mode, send, memory).hashCode;
}

class SetMemoryIntent extends Intent {
  final String home;
  final String text;
  const SetMemoryIntent({required this.home, required this.text});
  SetMemoryIntent._(String this.home, String this.text);
  static LiftRetVal<SetMemoryIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final home_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final home = home_lifted.value;
    new_offset += home_lifted.bytesRead;
    final text_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final text = text_lifted.value;
    new_offset += text_lifted.bytesRead;
    return LiftRetVal(SetMemoryIntent._(home, text), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(home) +
        FfiConverterString.allocationSize(text) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 69);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      home,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      text,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is SetMemoryIntent && home == other.home && text == other.text;
  @override
  get hashCode => (home, text).hashCode;
}

class SetAboutIntent extends Intent {
  final AboutField field;
  const SetAboutIntent({required this.field});
  SetAboutIntent._(AboutField this.field);
  static LiftRetVal<SetAboutIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final field_lifted = FfiConverterAboutField.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final field = field_lifted.value;
    new_offset += field_lifted.bytesRead;
    return LiftRetVal(SetAboutIntent._(field), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterAboutField.allocationSize(field) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 70);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterAboutField.write(
      field,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is SetAboutIntent && field == other.field;
  @override
  get hashCode => field.hashCode;
}

class SaveRoutineIntent extends Intent {
  final String? id;
  final String home;
  final ScheduleView schedule;
  final String prompt;
  final String? name;
  final String? chat;
  final bool enabled;
  final bool auto;
  const SaveRoutineIntent({
    this.id,
    required this.home,
    required this.schedule,
    required this.prompt,
    this.name,
    this.chat,
    required this.enabled,
    required this.auto,
  });
  SaveRoutineIntent._(
    String? this.id,
    String this.home,
    ScheduleView this.schedule,
    String this.prompt,
    String? this.name,
    String? this.chat,
    bool this.enabled,
    bool this.auto,
  );
  static LiftRetVal<SaveRoutineIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final id_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final id = id_lifted.value;
    new_offset += id_lifted.bytesRead;
    final home_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final home = home_lifted.value;
    new_offset += home_lifted.bytesRead;
    final schedule_lifted = FfiConverterScheduleView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final schedule = schedule_lifted.value;
    new_offset += schedule_lifted.bytesRead;
    final prompt_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final prompt = prompt_lifted.value;
    new_offset += prompt_lifted.bytesRead;
    final name_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    final chat_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final chat = chat_lifted.value;
    new_offset += chat_lifted.bytesRead;
    final enabled_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final enabled = enabled_lifted.value;
    new_offset += enabled_lifted.bytesRead;
    final auto_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final auto = auto_lifted.value;
    new_offset += auto_lifted.bytesRead;
    return LiftRetVal(
      SaveRoutineIntent._(
        id,
        home,
        schedule,
        prompt,
        name,
        chat,
        enabled,
        auto,
      ),
      new_offset,
    );
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterOptionalString.allocationSize(id) +
        FfiConverterString.allocationSize(home) +
        FfiConverterScheduleView.allocationSize(schedule) +
        FfiConverterString.allocationSize(prompt) +
        FfiConverterOptionalString.allocationSize(name) +
        FfiConverterOptionalString.allocationSize(chat) +
        FfiConverterBool.allocationSize(enabled) +
        FfiConverterBool.allocationSize(auto) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 71);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterOptionalString.write(
      id,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      home,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterScheduleView.write(
      schedule,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      prompt,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      name,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      chat,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      enabled,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      auto,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is SaveRoutineIntent &&
          id == other.id &&
          home == other.home &&
          schedule == other.schedule &&
          prompt == other.prompt &&
          name == other.name &&
          chat == other.chat &&
          enabled == other.enabled &&
          auto == other.auto;
  @override
  get hashCode =>
      (id, home, schedule, prompt, name, chat, enabled, auto).hashCode;
}

class DeleteRoutineIntent extends Intent {
  final String id;
  const DeleteRoutineIntent({required this.id});
  DeleteRoutineIntent._(String this.id);
  static LiftRetVal<DeleteRoutineIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final id_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final id = id_lifted.value;
    new_offset += id_lifted.bytesRead;
    return LiftRetVal(DeleteRoutineIntent._(id), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(id) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 72);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      id,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is DeleteRoutineIntent && id == other.id;
  @override
  get hashCode => id.hashCode;
}

class RunRoutineIntent extends Intent {
  final String id;
  const RunRoutineIntent({required this.id});
  RunRoutineIntent._(String this.id);
  static LiftRetVal<RunRoutineIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final id_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final id = id_lifted.value;
    new_offset += id_lifted.bytesRead;
    return LiftRetVal(RunRoutineIntent._(id), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(id) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 73);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      id,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is RunRoutineIntent && id == other.id;
  @override
  get hashCode => id.hashCode;
}

class ConnectIntent extends Intent {
  final String home;
  final ConnectionProvider provider;
  final List<Grant> grants;
  const ConnectIntent({
    required this.home,
    required this.provider,
    required this.grants,
  });
  ConnectIntent._(
    String this.home,
    ConnectionProvider this.provider,
    List<Grant> this.grants,
  );
  static LiftRetVal<ConnectIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final home_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final home = home_lifted.value;
    new_offset += home_lifted.bytesRead;
    final provider_int = buf.buffer.asByteData(new_offset).getInt32(0);
    final provider = FfiConverterConnectionProvider.lift(
      toRustBuffer(createUint8ListFromInt(provider_int)),
    );
    new_offset += 4;
    final grants_lifted = FfiConverterSequenceGrant.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final grants = grants_lifted.value;
    new_offset += grants_lifted.bytesRead;
    return LiftRetVal(ConnectIntent._(home, provider, grants), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(home) +
        4 +
        FfiConverterSequenceGrant.allocationSize(grants) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 74);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      home,
      Uint8List.view(buf.buffer, new_offset),
    );
    final provider_buffer = FfiConverterConnectionProvider.lower(provider);
    final provider_int = provider_buffer
        .asUint8List()
        .buffer
        .asByteData()
        .getInt32(0);
    buf.buffer.asByteData(new_offset).setInt32(0, provider_int);
    new_offset += 4;
    new_offset += FfiConverterSequenceGrant.write(
      grants,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ConnectIntent &&
          home == other.home &&
          provider == other.provider &&
          _uniffiDeepEquals(grants, other.grants);
  @override
  get hashCode => (home, provider, _uniffiDeepHash(grants)).hashCode;
}

class DismissConnectionIntent extends Intent {
  final String home;
  const DismissConnectionIntent({required this.home});
  DismissConnectionIntent._(String this.home);
  static LiftRetVal<DismissConnectionIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final home_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final home = home_lifted.value;
    new_offset += home_lifted.bytesRead;
    return LiftRetVal(DismissConnectionIntent._(home), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(home) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 75);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      home,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is DismissConnectionIntent && home == other.home;
  @override
  get hashCode => home.hashCode;
}

class DisconnectIntent extends Intent {
  final String home;
  final String connection;
  const DisconnectIntent({required this.home, required this.connection});
  DisconnectIntent._(String this.home, String this.connection);
  static LiftRetVal<DisconnectIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final home_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final home = home_lifted.value;
    new_offset += home_lifted.bytesRead;
    final connection_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final connection = connection_lifted.value;
    new_offset += connection_lifted.bytesRead;
    return LiftRetVal(DisconnectIntent._(home, connection), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(home) +
        FfiConverterString.allocationSize(connection) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 76);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      home,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      connection,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is DisconnectIntent &&
          home == other.home &&
          connection == other.connection;
  @override
  get hashCode => (home, connection).hashCode;
}

class ListFilesIntent extends Intent {
  final String home;
  final String path;
  const ListFilesIntent({required this.home, required this.path});
  ListFilesIntent._(String this.home, String this.path);
  static LiftRetVal<ListFilesIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final home_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final home = home_lifted.value;
    new_offset += home_lifted.bytesRead;
    final path_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final path = path_lifted.value;
    new_offset += path_lifted.bytesRead;
    return LiftRetVal(ListFilesIntent._(home, path), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(home) +
        FfiConverterString.allocationSize(path) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 77);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      home,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      path,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ListFilesIntent && home == other.home && path == other.path;
  @override
  get hashCode => (home, path).hashCode;
}

class ReadFileIntent extends Intent {
  final String home;
  final String path;
  const ReadFileIntent({required this.home, required this.path});
  ReadFileIntent._(String this.home, String this.path);
  static LiftRetVal<ReadFileIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final home_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final home = home_lifted.value;
    new_offset += home_lifted.bytesRead;
    final path_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final path = path_lifted.value;
    new_offset += path_lifted.bytesRead;
    return LiftRetVal(ReadFileIntent._(home, path), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(home) +
        FfiConverterString.allocationSize(path) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 78);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      home,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      path,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ReadFileIntent && home == other.home && path == other.path;
  @override
  get hashCode => (home, path).hashCode;
}

class CloseFileIntent extends Intent {
  final String home;
  const CloseFileIntent({required this.home});
  CloseFileIntent._(String this.home);
  static LiftRetVal<CloseFileIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final home_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final home = home_lifted.value;
    new_offset += home_lifted.bytesRead;
    return LiftRetVal(CloseFileIntent._(home), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(home) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 79);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      home,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is CloseFileIntent && home == other.home;
  @override
  get hashCode => home.hashCode;
}

class PutSecretIntent extends Intent {
  final String home;
  final String name;
  final Secret value;
  final List<SecretUseView> uses;
  final String sites;
  const PutSecretIntent({
    required this.home,
    required this.name,
    required this.value,
    required this.uses,
    required this.sites,
  });
  PutSecretIntent._(
    String this.home,
    String this.name,
    Secret this.value,
    List<SecretUseView> this.uses,
    String this.sites,
  );
  static LiftRetVal<PutSecretIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final home_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final home = home_lifted.value;
    new_offset += home_lifted.bytesRead;
    final name_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    final value_lifted = FfiConverterSecret.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final value = value_lifted.value;
    new_offset += value_lifted.bytesRead;
    final uses_lifted = FfiConverterSequenceSecretUseView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final uses = uses_lifted.value;
    new_offset += uses_lifted.bytesRead;
    final sites_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final sites = sites_lifted.value;
    new_offset += sites_lifted.bytesRead;
    return LiftRetVal(
      PutSecretIntent._(home, name, value, uses, sites),
      new_offset,
    );
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(home) +
        FfiConverterString.allocationSize(name) +
        FfiConverterSecret.allocationSize(value) +
        FfiConverterSequenceSecretUseView.allocationSize(uses) +
        FfiConverterString.allocationSize(sites) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 80);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      home,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      name,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSecret.write(
      value,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceSecretUseView.write(
      uses,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      sites,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is PutSecretIntent &&
          home == other.home &&
          name == other.name &&
          value == other.value &&
          _uniffiDeepEquals(uses, other.uses) &&
          sites == other.sites;
  @override
  get hashCode => (home, name, value, _uniffiDeepHash(uses), sites).hashCode;
}

class DeleteSecretIntent extends Intent {
  final String home;
  final String name;
  const DeleteSecretIntent({required this.home, required this.name});
  DeleteSecretIntent._(String this.home, String this.name);
  static LiftRetVal<DeleteSecretIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final home_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final home = home_lifted.value;
    new_offset += home_lifted.bytesRead;
    final name_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    return LiftRetVal(DeleteSecretIntent._(home, name), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(home) +
        FfiConverterString.allocationSize(name) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 81);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      home,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      name,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is DeleteSecretIntent && home == other.home && name == other.name;
  @override
  get hashCode => (home, name).hashCode;
}

class DismissSecretChangeIntent extends Intent {
  final String home;
  const DismissSecretChangeIntent({required this.home});
  DismissSecretChangeIntent._(String this.home);
  static LiftRetVal<DismissSecretChangeIntent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final home_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final home = home_lifted.value;
    new_offset += home_lifted.bytesRead;
    return LiftRetVal(DismissSecretChangeIntent._(home), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(home) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 82);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      home,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is DismissSecretChangeIntent && home == other.home;
  @override
  get hashCode => home.hashCode;
}

enum LiveButton { left, middle, right }

class FfiConverterLiveButton {
  static LiftRetVal<LiveButton> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(LiveButton.left, 4);
      case 2:
        return LiftRetVal(LiveButton.middle, 4);
      case 3:
        return LiftRetVal(LiveButton.right, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static LiveButton lift(RustBuffer buffer) {
    return FfiConverterLiveButton.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(LiveButton input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(LiveButton _value) {
    return 4;
  }

  static int write(LiveButton value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

enum LiveControl { mine, other, none }

class FfiConverterLiveControl {
  static LiftRetVal<LiveControl> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(LiveControl.mine, 4);
      case 2:
        return LiftRetVal(LiveControl.other, 4);
      case 3:
        return LiftRetVal(LiveControl.none, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static LiveControl lift(RustBuffer buffer) {
    return FfiConverterLiveControl.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(LiveControl input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(LiveControl _value) {
    return 4;
  }

  static int write(LiveControl value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

sealed class LiveInput {
  const LiveInput();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterLiveInput {
  static LiveInput lift(RustBuffer buffer) {
    return FfiConverterLiveInput.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<LiveInput> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = PointerLiveInput.read(subview);
        return LiftRetVal<LiveInput>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = WheelLiveInput.read(subview);
        return LiftRetVal<LiveInput>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = KeyLiveInput.read(subview);
        return LiftRetVal<LiveInput>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 4:
        final lifted = TextLiveInput.read(subview);
        return LiftRetVal<LiveInput>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(LiveInput value) {
    return value.lower();
  }

  static int allocationSize(LiveInput value) {
    return value.allocationSize();
  }

  static int write(LiveInput value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class PointerLiveInput extends LiveInput {
  final LivePointerAct act;
  final int x;
  final int y;
  final LiveButton button;
  final int clicks;
  const PointerLiveInput({
    required this.act,
    required this.x,
    required this.y,
    required this.button,
    required this.clicks,
  });
  PointerLiveInput._(
    LivePointerAct this.act,
    int this.x,
    int this.y,
    LiveButton this.button,
    int this.clicks,
  );
  static LiftRetVal<PointerLiveInput> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final act_int = buf.buffer.asByteData(new_offset).getInt32(0);
    final act = FfiConverterLivePointerAct.lift(
      toRustBuffer(createUint8ListFromInt(act_int)),
    );
    new_offset += 4;
    final x_lifted = FfiConverterInt32.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final x = x_lifted.value;
    new_offset += x_lifted.bytesRead;
    final y_lifted = FfiConverterInt32.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final y = y_lifted.value;
    new_offset += y_lifted.bytesRead;
    final button_int = buf.buffer.asByteData(new_offset).getInt32(0);
    final button = FfiConverterLiveButton.lift(
      toRustBuffer(createUint8ListFromInt(button_int)),
    );
    new_offset += 4;
    final clicks_lifted = FfiConverterUInt8.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final clicks = clicks_lifted.value;
    new_offset += clicks_lifted.bytesRead;
    return LiftRetVal(
      PointerLiveInput._(act, x, y, button, clicks),
      new_offset,
    );
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4 +
        FfiConverterInt32.allocationSize(x) +
        FfiConverterInt32.allocationSize(y) +
        4 +
        FfiConverterUInt8.allocationSize(clicks) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    final act_buffer = FfiConverterLivePointerAct.lower(act);
    final act_int = act_buffer.asUint8List().buffer.asByteData().getInt32(0);
    buf.buffer.asByteData(new_offset).setInt32(0, act_int);
    new_offset += 4;
    new_offset += FfiConverterInt32.write(
      x,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterInt32.write(
      y,
      Uint8List.view(buf.buffer, new_offset),
    );
    final button_buffer = FfiConverterLiveButton.lower(button);
    final button_int = button_buffer.asUint8List().buffer.asByteData().getInt32(
      0,
    );
    buf.buffer.asByteData(new_offset).setInt32(0, button_int);
    new_offset += 4;
    new_offset += FfiConverterUInt8.write(
      clicks,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is PointerLiveInput &&
          act == other.act &&
          x == other.x &&
          y == other.y &&
          button == other.button &&
          clicks == other.clicks;
  @override
  get hashCode => (act, x, y, button, clicks).hashCode;
}

class WheelLiveInput extends LiveInput {
  final int x;
  final int y;
  final int dx;
  final int dy;
  const WheelLiveInput({
    required this.x,
    required this.y,
    required this.dx,
    required this.dy,
  });
  WheelLiveInput._(int this.x, int this.y, int this.dx, int this.dy);
  static LiftRetVal<WheelLiveInput> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final x_lifted = FfiConverterInt32.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final x = x_lifted.value;
    new_offset += x_lifted.bytesRead;
    final y_lifted = FfiConverterInt32.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final y = y_lifted.value;
    new_offset += y_lifted.bytesRead;
    final dx_lifted = FfiConverterInt32.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final dx = dx_lifted.value;
    new_offset += dx_lifted.bytesRead;
    final dy_lifted = FfiConverterInt32.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final dy = dy_lifted.value;
    new_offset += dy_lifted.bytesRead;
    return LiftRetVal(WheelLiveInput._(x, y, dx, dy), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterInt32.allocationSize(x) +
        FfiConverterInt32.allocationSize(y) +
        FfiConverterInt32.allocationSize(dx) +
        FfiConverterInt32.allocationSize(dy) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterInt32.write(
      x,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterInt32.write(
      y,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterInt32.write(
      dx,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterInt32.write(
      dy,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is WheelLiveInput &&
          x == other.x &&
          y == other.y &&
          dx == other.dx &&
          dy == other.dy;
  @override
  get hashCode => (x, y, dx, dy).hashCode;
}

class KeyLiveInput extends LiveInput {
  final LiveKeyAct act;
  final String key;
  final String code;
  final bool ctrl;
  final bool shift;
  final bool alt;
  final bool meta;
  const KeyLiveInput({
    required this.act,
    required this.key,
    required this.code,
    required this.ctrl,
    required this.shift,
    required this.alt,
    required this.meta,
  });
  KeyLiveInput._(
    LiveKeyAct this.act,
    String this.key,
    String this.code,
    bool this.ctrl,
    bool this.shift,
    bool this.alt,
    bool this.meta,
  );
  static LiftRetVal<KeyLiveInput> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final act_int = buf.buffer.asByteData(new_offset).getInt32(0);
    final act = FfiConverterLiveKeyAct.lift(
      toRustBuffer(createUint8ListFromInt(act_int)),
    );
    new_offset += 4;
    final key_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final key = key_lifted.value;
    new_offset += key_lifted.bytesRead;
    final code_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final code = code_lifted.value;
    new_offset += code_lifted.bytesRead;
    final ctrl_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final ctrl = ctrl_lifted.value;
    new_offset += ctrl_lifted.bytesRead;
    final shift_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final shift = shift_lifted.value;
    new_offset += shift_lifted.bytesRead;
    final alt_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final alt = alt_lifted.value;
    new_offset += alt_lifted.bytesRead;
    final meta_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final meta = meta_lifted.value;
    new_offset += meta_lifted.bytesRead;
    return LiftRetVal(
      KeyLiveInput._(act, key, code, ctrl, shift, alt, meta),
      new_offset,
    );
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4 +
        FfiConverterString.allocationSize(key) +
        FfiConverterString.allocationSize(code) +
        FfiConverterBool.allocationSize(ctrl) +
        FfiConverterBool.allocationSize(shift) +
        FfiConverterBool.allocationSize(alt) +
        FfiConverterBool.allocationSize(meta) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    final act_buffer = FfiConverterLiveKeyAct.lower(act);
    final act_int = act_buffer.asUint8List().buffer.asByteData().getInt32(0);
    buf.buffer.asByteData(new_offset).setInt32(0, act_int);
    new_offset += 4;
    new_offset += FfiConverterString.write(
      key,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      code,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      ctrl,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      shift,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      alt,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      meta,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is KeyLiveInput &&
          act == other.act &&
          key == other.key &&
          code == other.code &&
          ctrl == other.ctrl &&
          shift == other.shift &&
          alt == other.alt &&
          meta == other.meta;
  @override
  get hashCode => (act, key, code, ctrl, shift, alt, meta).hashCode;
}

class TextLiveInput extends LiveInput {
  final String text;
  const TextLiveInput({required this.text});
  TextLiveInput._(String this.text);
  static LiftRetVal<TextLiveInput> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final text_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final text = text_lifted.value;
    new_offset += text_lifted.bytesRead;
    return LiftRetVal(TextLiveInput._(text), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(text) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 4);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      text,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is TextLiveInput && text == other.text;
  @override
  get hashCode => text.hashCode;
}

enum LiveKeyAct { down, up }

class FfiConverterLiveKeyAct {
  static LiftRetVal<LiveKeyAct> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(LiveKeyAct.down, 4);
      case 2:
        return LiftRetVal(LiveKeyAct.up, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static LiveKeyAct lift(RustBuffer buffer) {
    return FfiConverterLiveKeyAct.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(LiveKeyAct input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(LiveKeyAct _value) {
    return 4;
  }

  static int write(LiveKeyAct value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

enum LivePointerAct { move, down, up }

class FfiConverterLivePointerAct {
  static LiftRetVal<LivePointerAct> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(LivePointerAct.move, 4);
      case 2:
        return LiftRetVal(LivePointerAct.down, 4);
      case 3:
        return LiftRetVal(LivePointerAct.up, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static LivePointerAct lift(RustBuffer buffer) {
    return FfiConverterLivePointerAct.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(LivePointerAct input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(LivePointerAct _value) {
    return 4;
  }

  static int write(LivePointerAct value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

sealed class LiveViewEvent {
  const LiveViewEvent();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterLiveViewEvent {
  static LiveViewEvent lift(RustBuffer buffer) {
    return FfiConverterLiveViewEvent.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<LiveViewEvent> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = FrameLiveViewEvent.read(subview);
        return LiftRetVal<LiveViewEvent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = StateLiveViewEvent.read(subview);
        return LiftRetVal<LiveViewEvent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = ClosedLiveViewEvent.read(subview);
        return LiftRetVal<LiveViewEvent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 4:
        final lifted = PausedLiveViewEvent.read(subview);
        return LiftRetVal<LiveViewEvent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(LiveViewEvent value) {
    return value.lower();
  }

  static int allocationSize(LiveViewEvent value) {
    return value.allocationSize();
  }

  static int write(LiveViewEvent value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class FrameLiveViewEvent extends LiveViewEvent {
  final Uint8List data;
  final int width;
  final int height;
  final LiveViewState view;
  const FrameLiveViewEvent({
    required this.data,
    required this.width,
    required this.height,
    required this.view,
  });
  FrameLiveViewEvent._(
    Uint8List this.data,
    int this.width,
    int this.height,
    LiveViewState this.view,
  );
  static LiftRetVal<FrameLiveViewEvent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final data_lifted = FfiConverterUint8List.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final data = data_lifted.value;
    new_offset += data_lifted.bytesRead;
    final width_lifted = FfiConverterUInt32.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final width = width_lifted.value;
    new_offset += width_lifted.bytesRead;
    final height_lifted = FfiConverterUInt32.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final height = height_lifted.value;
    new_offset += height_lifted.bytesRead;
    final view_lifted = FfiConverterLiveViewState.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final view = view_lifted.value;
    new_offset += view_lifted.bytesRead;
    return LiftRetVal(
      FrameLiveViewEvent._(data, width, height, view),
      new_offset,
    );
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterUint8List.allocationSize(data) +
        FfiConverterUInt32.allocationSize(width) +
        FfiConverterUInt32.allocationSize(height) +
        FfiConverterLiveViewState.allocationSize(view) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterUint8List.write(
      data,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt32.write(
      width,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt32.write(
      height,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterLiveViewState.write(
      view,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is FrameLiveViewEvent &&
          _uniffiDeepEquals(data, other.data) &&
          width == other.width &&
          height == other.height &&
          view == other.view;
  @override
  get hashCode => (_uniffiDeepHash(data), width, height, view).hashCode;
}

class StateLiveViewEvent extends LiveViewEvent {
  final LiveViewState view;
  const StateLiveViewEvent({required this.view});
  StateLiveViewEvent._(LiveViewState this.view);
  static LiftRetVal<StateLiveViewEvent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final view_lifted = FfiConverterLiveViewState.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final view = view_lifted.value;
    new_offset += view_lifted.bytesRead;
    return LiftRetVal(StateLiveViewEvent._(view), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterLiveViewState.allocationSize(view) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterLiveViewState.write(
      view,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is StateLiveViewEvent && view == other.view;
  @override
  get hashCode => view.hashCode;
}

class ClosedLiveViewEvent extends LiveViewEvent {
  final String why;
  const ClosedLiveViewEvent({required this.why});
  ClosedLiveViewEvent._(String this.why);
  static LiftRetVal<ClosedLiveViewEvent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final why_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final why = why_lifted.value;
    new_offset += why_lifted.bytesRead;
    return LiftRetVal(ClosedLiveViewEvent._(why), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(why) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      why,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ClosedLiveViewEvent && why == other.why;
  @override
  get hashCode => why.hashCode;
}

class PausedLiveViewEvent extends LiveViewEvent {
  const PausedLiveViewEvent();
  PausedLiveViewEvent._();
  static LiftRetVal<PausedLiveViewEvent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(PausedLiveViewEvent._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 4);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is PausedLiveViewEvent;
  @override
  get hashCode => 0;
}

enum Align { none, left, center, right }

class FfiConverterAlign {
  static LiftRetVal<Align> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(Align.none, 4);
      case 2:
        return LiftRetVal(Align.left, 4);
      case 3:
        return LiftRetVal(Align.center, 4);
      case 4:
        return LiftRetVal(Align.right, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static Align lift(RustBuffer buffer) {
    return FfiConverterAlign.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(Align input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(Align _value) {
    return 4;
  }

  static int write(Align value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

sealed class Inline {
  const Inline();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterInline {
  static Inline lift(RustBuffer buffer) {
    return FfiConverterInline.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<Inline> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = TextInline.read(subview);
        return LiftRetVal<Inline>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = CodeInline.read(subview);
        return LiftRetVal<Inline>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = MathInline.read(subview);
        return LiftRetVal<Inline>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 4:
        final lifted = EmphasisInline.read(subview);
        return LiftRetVal<Inline>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 5:
        final lifted = StrongInline.read(subview);
        return LiftRetVal<Inline>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 6:
        final lifted = StrikethroughInline.read(subview);
        return LiftRetVal<Inline>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 7:
        final lifted = LinkInline.read(subview);
        return LiftRetVal<Inline>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 8:
        final lifted = SoftBreakInline.read(subview);
        return LiftRetVal<Inline>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 9:
        final lifted = HardBreakInline.read(subview);
        return LiftRetVal<Inline>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 10:
        final lifted = FootnoteRefInline.read(subview);
        return LiftRetVal<Inline>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(Inline value) {
    return value.lower();
  }

  static int allocationSize(Inline value) {
    return value.allocationSize();
  }

  static int write(Inline value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class TextInline extends Inline {
  final String text;
  const TextInline({required this.text});
  TextInline._(String this.text);
  static LiftRetVal<TextInline> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final text_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final text = text_lifted.value;
    new_offset += text_lifted.bytesRead;
    return LiftRetVal(TextInline._(text), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(text) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      text,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is TextInline && text == other.text;
  @override
  get hashCode => text.hashCode;
}

class CodeInline extends Inline {
  final String text;
  const CodeInline({required this.text});
  CodeInline._(String this.text);
  static LiftRetVal<CodeInline> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final text_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final text = text_lifted.value;
    new_offset += text_lifted.bytesRead;
    return LiftRetVal(CodeInline._(text), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(text) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      text,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is CodeInline && text == other.text;
  @override
  get hashCode => text.hashCode;
}

class MathInline extends Inline {
  final String text;
  final bool display;
  const MathInline({required this.text, required this.display});
  MathInline._(String this.text, bool this.display);
  static LiftRetVal<MathInline> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final text_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final text = text_lifted.value;
    new_offset += text_lifted.bytesRead;
    final display_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final display = display_lifted.value;
    new_offset += display_lifted.bytesRead;
    return LiftRetVal(MathInline._(text, display), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(text) +
        FfiConverterBool.allocationSize(display) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      text,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      display,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is MathInline && text == other.text && display == other.display;
  @override
  get hashCode => (text, display).hashCode;
}

class EmphasisInline extends Inline {
  final List<Inline> inlines;
  const EmphasisInline({required this.inlines});
  EmphasisInline._(List<Inline> this.inlines);
  static LiftRetVal<EmphasisInline> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final inlines_lifted = FfiConverterSequenceInline.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final inlines = inlines_lifted.value;
    new_offset += inlines_lifted.bytesRead;
    return LiftRetVal(EmphasisInline._(inlines), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSequenceInline.allocationSize(inlines) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 4);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSequenceInline.write(
      inlines,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is EmphasisInline && _uniffiDeepEquals(inlines, other.inlines);
  @override
  get hashCode => _uniffiDeepHash(inlines).hashCode;
}

class StrongInline extends Inline {
  final List<Inline> inlines;
  const StrongInline({required this.inlines});
  StrongInline._(List<Inline> this.inlines);
  static LiftRetVal<StrongInline> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final inlines_lifted = FfiConverterSequenceInline.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final inlines = inlines_lifted.value;
    new_offset += inlines_lifted.bytesRead;
    return LiftRetVal(StrongInline._(inlines), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSequenceInline.allocationSize(inlines) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 5);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSequenceInline.write(
      inlines,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is StrongInline && _uniffiDeepEquals(inlines, other.inlines);
  @override
  get hashCode => _uniffiDeepHash(inlines).hashCode;
}

class StrikethroughInline extends Inline {
  final List<Inline> inlines;
  const StrikethroughInline({required this.inlines});
  StrikethroughInline._(List<Inline> this.inlines);
  static LiftRetVal<StrikethroughInline> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final inlines_lifted = FfiConverterSequenceInline.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final inlines = inlines_lifted.value;
    new_offset += inlines_lifted.bytesRead;
    return LiftRetVal(StrikethroughInline._(inlines), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSequenceInline.allocationSize(inlines) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 6);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSequenceInline.write(
      inlines,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is StrikethroughInline && _uniffiDeepEquals(inlines, other.inlines);
  @override
  get hashCode => _uniffiDeepHash(inlines).hashCode;
}

class LinkInline extends Inline {
  final String url;
  final List<Inline> inlines;
  const LinkInline({required this.url, required this.inlines});
  LinkInline._(String this.url, List<Inline> this.inlines);
  static LiftRetVal<LinkInline> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final url_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final url = url_lifted.value;
    new_offset += url_lifted.bytesRead;
    final inlines_lifted = FfiConverterSequenceInline.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final inlines = inlines_lifted.value;
    new_offset += inlines_lifted.bytesRead;
    return LiftRetVal(LinkInline._(url, inlines), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(url) +
        FfiConverterSequenceInline.allocationSize(inlines) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 7);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      url,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceInline.write(
      inlines,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is LinkInline &&
          url == other.url &&
          _uniffiDeepEquals(inlines, other.inlines);
  @override
  get hashCode => (url, _uniffiDeepHash(inlines)).hashCode;
}

class SoftBreakInline extends Inline {
  const SoftBreakInline();
  SoftBreakInline._();
  static LiftRetVal<SoftBreakInline> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(SoftBreakInline._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 8);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is SoftBreakInline;
  @override
  get hashCode => 0;
}

class HardBreakInline extends Inline {
  const HardBreakInline();
  HardBreakInline._();
  static LiftRetVal<HardBreakInline> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(HardBreakInline._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 9);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is HardBreakInline;
  @override
  get hashCode => 0;
}

class FootnoteRefInline extends Inline {
  final int number;
  final String? url;
  const FootnoteRefInline({required this.number, this.url});
  FootnoteRefInline._(int this.number, String? this.url);
  static LiftRetVal<FootnoteRefInline> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final number_lifted = FfiConverterUInt32.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final number = number_lifted.value;
    new_offset += number_lifted.bytesRead;
    final url_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final url = url_lifted.value;
    new_offset += url_lifted.bytesRead;
    return LiftRetVal(FootnoteRefInline._(number, url), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterUInt32.allocationSize(number) +
        FfiConverterOptionalString.allocationSize(url) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 10);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterUInt32.write(
      number,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      url,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is FootnoteRefInline && number == other.number && url == other.url;
  @override
  get hashCode => (number, url).hashCode;
}

sealed class MdBlock {
  const MdBlock();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterMdBlock {
  static MdBlock lift(RustBuffer buffer) {
    return FfiConverterMdBlock.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<MdBlock> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = ParagraphMdBlock.read(subview);
        return LiftRetVal<MdBlock>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = HeadingMdBlock.read(subview);
        return LiftRetVal<MdBlock>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = QuoteMdBlock.read(subview);
        return LiftRetVal<MdBlock>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 4:
        final lifted = ListMdBlock.read(subview);
        return LiftRetVal<MdBlock>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 5:
        final lifted = CodeMdBlock.read(subview);
        return LiftRetVal<MdBlock>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 6:
        final lifted = TableMdBlock.read(subview);
        return LiftRetVal<MdBlock>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 7:
        final lifted = RuleMdBlock.read(subview);
        return LiftRetVal<MdBlock>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 8:
        final lifted = FootnotesMdBlock.read(subview);
        return LiftRetVal<MdBlock>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(MdBlock value) {
    return value.lower();
  }

  static int allocationSize(MdBlock value) {
    return value.allocationSize();
  }

  static int write(MdBlock value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class ParagraphMdBlock extends MdBlock {
  final List<Inline> inlines;
  const ParagraphMdBlock({required this.inlines});
  ParagraphMdBlock._(List<Inline> this.inlines);
  static LiftRetVal<ParagraphMdBlock> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final inlines_lifted = FfiConverterSequenceInline.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final inlines = inlines_lifted.value;
    new_offset += inlines_lifted.bytesRead;
    return LiftRetVal(ParagraphMdBlock._(inlines), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSequenceInline.allocationSize(inlines) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSequenceInline.write(
      inlines,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ParagraphMdBlock && _uniffiDeepEquals(inlines, other.inlines);
  @override
  get hashCode => _uniffiDeepHash(inlines).hashCode;
}

class HeadingMdBlock extends MdBlock {
  final int level;
  final List<Inline> inlines;
  const HeadingMdBlock({required this.level, required this.inlines});
  HeadingMdBlock._(int this.level, List<Inline> this.inlines);
  static LiftRetVal<HeadingMdBlock> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final level_lifted = FfiConverterUInt8.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final level = level_lifted.value;
    new_offset += level_lifted.bytesRead;
    final inlines_lifted = FfiConverterSequenceInline.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final inlines = inlines_lifted.value;
    new_offset += inlines_lifted.bytesRead;
    return LiftRetVal(HeadingMdBlock._(level, inlines), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterUInt8.allocationSize(level) +
        FfiConverterSequenceInline.allocationSize(inlines) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterUInt8.write(
      level,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceInline.write(
      inlines,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is HeadingMdBlock &&
          level == other.level &&
          _uniffiDeepEquals(inlines, other.inlines);
  @override
  get hashCode => (level, _uniffiDeepHash(inlines)).hashCode;
}

class QuoteMdBlock extends MdBlock {
  final List<MdBlock> blocks;
  const QuoteMdBlock({required this.blocks});
  QuoteMdBlock._(List<MdBlock> this.blocks);
  static LiftRetVal<QuoteMdBlock> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final blocks_lifted = FfiConverterSequenceMdBlock.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final blocks = blocks_lifted.value;
    new_offset += blocks_lifted.bytesRead;
    return LiftRetVal(QuoteMdBlock._(blocks), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSequenceMdBlock.allocationSize(blocks) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSequenceMdBlock.write(
      blocks,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is QuoteMdBlock && _uniffiDeepEquals(blocks, other.blocks);
  @override
  get hashCode => _uniffiDeepHash(blocks).hashCode;
}

class ListMdBlock extends MdBlock {
  final int? start;
  final List<ListItem> items;
  const ListMdBlock({this.start, required this.items});
  ListMdBlock._(int? this.start, List<ListItem> this.items);
  static LiftRetVal<ListMdBlock> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final start_lifted = FfiConverterOptionalUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final start = start_lifted.value;
    new_offset += start_lifted.bytesRead;
    final items_lifted = FfiConverterSequenceListItem.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final items = items_lifted.value;
    new_offset += items_lifted.bytesRead;
    return LiftRetVal(ListMdBlock._(start, items), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterOptionalUInt64.allocationSize(start) +
        FfiConverterSequenceListItem.allocationSize(items) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 4);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterOptionalUInt64.write(
      start,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceListItem.write(
      items,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ListMdBlock &&
          start == other.start &&
          _uniffiDeepEquals(items, other.items);
  @override
  get hashCode => (start, _uniffiDeepHash(items)).hashCode;
}

class CodeMdBlock extends MdBlock {
  final String? lang;
  final String text;
  const CodeMdBlock({this.lang, required this.text});
  CodeMdBlock._(String? this.lang, String this.text);
  static LiftRetVal<CodeMdBlock> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final lang_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final lang = lang_lifted.value;
    new_offset += lang_lifted.bytesRead;
    final text_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final text = text_lifted.value;
    new_offset += text_lifted.bytesRead;
    return LiftRetVal(CodeMdBlock._(lang, text), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterOptionalString.allocationSize(lang) +
        FfiConverterString.allocationSize(text) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 5);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterOptionalString.write(
      lang,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      text,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is CodeMdBlock && lang == other.lang && text == other.text;
  @override
  get hashCode => (lang, text).hashCode;
}

class TableMdBlock extends MdBlock {
  final List<Align> align;
  final List<List<Inline>> head;
  final List<List<List<Inline>>> rows;
  const TableMdBlock({
    required this.align,
    required this.head,
    required this.rows,
  });
  TableMdBlock._(
    List<Align> this.align,
    List<List<Inline>> this.head,
    List<List<List<Inline>>> this.rows,
  );
  static LiftRetVal<TableMdBlock> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final align_lifted = FfiConverterSequenceAlign.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final align = align_lifted.value;
    new_offset += align_lifted.bytesRead;
    final head_lifted = FfiConverterSequenceSequenceInline.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final head = head_lifted.value;
    new_offset += head_lifted.bytesRead;
    final rows_lifted = FfiConverterSequenceSequenceSequenceInline.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final rows = rows_lifted.value;
    new_offset += rows_lifted.bytesRead;
    return LiftRetVal(TableMdBlock._(align, head, rows), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSequenceAlign.allocationSize(align) +
        FfiConverterSequenceSequenceInline.allocationSize(head) +
        FfiConverterSequenceSequenceSequenceInline.allocationSize(rows) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 6);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSequenceAlign.write(
      align,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceSequenceInline.write(
      head,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceSequenceSequenceInline.write(
      rows,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is TableMdBlock &&
          _uniffiDeepEquals(align, other.align) &&
          _uniffiDeepEquals(head, other.head) &&
          _uniffiDeepEquals(rows, other.rows);
  @override
  get hashCode => (
    _uniffiDeepHash(align),
    _uniffiDeepHash(head),
    _uniffiDeepHash(rows),
  ).hashCode;
}

class RuleMdBlock extends MdBlock {
  const RuleMdBlock();
  RuleMdBlock._();
  static LiftRetVal<RuleMdBlock> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(RuleMdBlock._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 7);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is RuleMdBlock;
  @override
  get hashCode => 0;
}

class FootnotesMdBlock extends MdBlock {
  final List<List<MdBlock>> notes;
  const FootnotesMdBlock({required this.notes});
  FootnotesMdBlock._(List<List<MdBlock>> this.notes);
  static LiftRetVal<FootnotesMdBlock> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final notes_lifted = FfiConverterSequenceSequenceMdBlock.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final notes = notes_lifted.value;
    new_offset += notes_lifted.bytesRead;
    return LiftRetVal(FootnotesMdBlock._(notes), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSequenceSequenceMdBlock.allocationSize(notes) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 8);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSequenceSequenceMdBlock.write(
      notes,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is FootnotesMdBlock && _uniffiDeepEquals(notes, other.notes);
  @override
  get hashCode => _uniffiDeepHash(notes).hashCode;
}

sealed class SecretChangeState {
  const SecretChangeState();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterSecretChangeState {
  static SecretChangeState lift(RustBuffer buffer) {
    return FfiConverterSecretChangeState.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<SecretChangeState> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = SavingSecretChangeState.read(subview);
        return LiftRetVal<SecretChangeState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = DoneSecretChangeState.read(subview);
        return LiftRetVal<SecretChangeState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = FailedSecretChangeState.read(subview);
        return LiftRetVal<SecretChangeState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(SecretChangeState value) {
    return value.lower();
  }

  static int allocationSize(SecretChangeState value) {
    return value.allocationSize();
  }

  static int write(SecretChangeState value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class SavingSecretChangeState extends SecretChangeState {
  const SavingSecretChangeState();
  SavingSecretChangeState._();
  static LiftRetVal<SavingSecretChangeState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(SavingSecretChangeState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is SavingSecretChangeState;
  @override
  get hashCode => 0;
}

class DoneSecretChangeState extends SecretChangeState {
  const DoneSecretChangeState();
  DoneSecretChangeState._();
  static LiftRetVal<DoneSecretChangeState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(DoneSecretChangeState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is DoneSecretChangeState;
  @override
  get hashCode => 0;
}

class FailedSecretChangeState extends SecretChangeState {
  final SecretFieldView? field;
  final String why;
  const FailedSecretChangeState({this.field, required this.why});
  FailedSecretChangeState._(SecretFieldView? this.field, String this.why);
  static LiftRetVal<FailedSecretChangeState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final field_lifted = FfiConverterOptionalSecretFieldView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final field = field_lifted.value;
    new_offset += field_lifted.bytesRead;
    final why_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final why = why_lifted.value;
    new_offset += why_lifted.bytesRead;
    return LiftRetVal(FailedSecretChangeState._(field, why), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterOptionalSecretFieldView.allocationSize(field) +
        FfiConverterString.allocationSize(why) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterOptionalSecretFieldView.write(
      field,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      why,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is FailedSecretChangeState &&
          field == other.field &&
          why == other.why;
  @override
  get hashCode => (field, why).hashCode;
}

enum SecretFieldView { name, value, uses, sites }

class FfiConverterSecretFieldView {
  static LiftRetVal<SecretFieldView> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(SecretFieldView.name, 4);
      case 2:
        return LiftRetVal(SecretFieldView.value, 4);
      case 3:
        return LiftRetVal(SecretFieldView.uses, 4);
      case 4:
        return LiftRetVal(SecretFieldView.sites, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static SecretFieldView lift(RustBuffer buffer) {
    return FfiConverterSecretFieldView.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(SecretFieldView input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(SecretFieldView _value) {
    return 4;
  }

  static int write(SecretFieldView value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

enum SecretUseView { request, program, page, unknown }

class FfiConverterSecretUseView {
  static LiftRetVal<SecretUseView> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(SecretUseView.request, 4);
      case 2:
        return LiftRetVal(SecretUseView.program, 4);
      case 3:
        return LiftRetVal(SecretUseView.page, 4);
      case 4:
        return LiftRetVal(SecretUseView.unknown, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static SecretUseView lift(RustBuffer buffer) {
    return FfiConverterSecretUseView.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(SecretUseView input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(SecretUseView _value) {
    return 4;
  }

  static int write(SecretUseView value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

sealed class Update {
  const Update();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterUpdate {
  static Update lift(RustBuffer buffer) {
    return FfiConverterUpdate.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<Update> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = SessionUpdate.read(subview);
        return LiftRetVal<Update>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = ChatsUpdate.read(subview);
        return LiftRetVal<Update>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = ChatUpdate.read(subview);
        return LiftRetVal<Update>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 4:
        final lifted = BlocksUpdate.read(subview);
        return LiftRetVal<Update>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 5:
        final lifted = HomesUpdate.read(subview);
        return LiftRetVal<Update>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 6:
        final lifted = CreditsUpdate.read(subview);
        return LiftRetVal<Update>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 7:
        final lifted = CreditHistoryUpdate.read(subview);
        return LiftRetVal<Update>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 8:
        final lifted = ModelsUpdate.read(subview);
        return LiftRetVal<Update>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 9:
        final lifted = SettingsUpdate.read(subview);
        return LiftRetVal<Update>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 10:
        final lifted = RoutinesUpdate.read(subview);
        return LiftRetVal<Update>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 11:
        final lifted = SearchUpdate.read(subview);
        return LiftRetVal<Update>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 12:
        final lifted = ComposerUpdate.read(subview);
        return LiftRetVal<Update>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 13:
        final lifted = UnsentUpdate.read(subview);
        return LiftRetVal<Update>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 14:
        final lifted = PasswordChangedUpdate.read(subview);
        return LiftRetVal<Update>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 15:
        final lifted = ErrorUpdate.read(subview);
        return LiftRetVal<Update>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(Update value) {
    return value.lower();
  }

  static int allocationSize(Update value) {
    return value.allocationSize();
  }

  static int write(Update value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class SessionUpdate extends Update {
  final SessionView session;
  const SessionUpdate({required this.session});
  SessionUpdate._(SessionView this.session);
  static LiftRetVal<SessionUpdate> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final session_lifted = FfiConverterSessionView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final session = session_lifted.value;
    new_offset += session_lifted.bytesRead;
    return LiftRetVal(SessionUpdate._(session), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSessionView.allocationSize(session) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSessionView.write(
      session,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is SessionUpdate && session == other.session;
  @override
  get hashCode => session.hashCode;
}

class ChatsUpdate extends Update {
  final List<ChatSummary> chats;
  const ChatsUpdate({required this.chats});
  ChatsUpdate._(List<ChatSummary> this.chats);
  static LiftRetVal<ChatsUpdate> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final chats_lifted = FfiConverterSequenceChatSummary.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final chats = chats_lifted.value;
    new_offset += chats_lifted.bytesRead;
    return LiftRetVal(ChatsUpdate._(chats), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSequenceChatSummary.allocationSize(chats) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSequenceChatSummary.write(
      chats,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ChatsUpdate && _uniffiDeepEquals(chats, other.chats);
  @override
  get hashCode => _uniffiDeepHash(chats).hashCode;
}

class ChatUpdate extends Update {
  final ChatView? chat;
  const ChatUpdate({this.chat});
  ChatUpdate._(ChatView? this.chat);
  static LiftRetVal<ChatUpdate> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final chat_lifted = FfiConverterOptionalChatView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final chat = chat_lifted.value;
    new_offset += chat_lifted.bytesRead;
    return LiftRetVal(ChatUpdate._(chat), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterOptionalChatView.allocationSize(chat) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterOptionalChatView.write(
      chat,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is ChatUpdate && chat == other.chat;
  @override
  get hashCode => chat.hashCode;
}

class BlocksUpdate extends Update {
  final String chat;
  final List<String>? keys;
  final List<Block> blocks;
  const BlocksUpdate({required this.chat, this.keys, required this.blocks});
  BlocksUpdate._(
    String this.chat,
    List<String>? this.keys,
    List<Block> this.blocks,
  );
  static LiftRetVal<BlocksUpdate> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final chat_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final chat = chat_lifted.value;
    new_offset += chat_lifted.bytesRead;
    final keys_lifted = FfiConverterOptionalSequenceString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final keys = keys_lifted.value;
    new_offset += keys_lifted.bytesRead;
    final blocks_lifted = FfiConverterSequenceBlock.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final blocks = blocks_lifted.value;
    new_offset += blocks_lifted.bytesRead;
    return LiftRetVal(BlocksUpdate._(chat, keys, blocks), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(chat) +
        FfiConverterOptionalSequenceString.allocationSize(keys) +
        FfiConverterSequenceBlock.allocationSize(blocks) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 4);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      chat,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalSequenceString.write(
      keys,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceBlock.write(
      blocks,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is BlocksUpdate &&
          chat == other.chat &&
          _uniffiDeepEquals(keys, other.keys) &&
          _uniffiDeepEquals(blocks, other.blocks);
  @override
  get hashCode =>
      (chat, _uniffiDeepHash(keys), _uniffiDeepHash(blocks)).hashCode;
}

class HomesUpdate extends Update {
  final List<HomeView> homes;
  const HomesUpdate({required this.homes});
  HomesUpdate._(List<HomeView> this.homes);
  static LiftRetVal<HomesUpdate> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final homes_lifted = FfiConverterSequenceHomeView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final homes = homes_lifted.value;
    new_offset += homes_lifted.bytesRead;
    return LiftRetVal(HomesUpdate._(homes), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSequenceHomeView.allocationSize(homes) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 5);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSequenceHomeView.write(
      homes,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is HomesUpdate && _uniffiDeepEquals(homes, other.homes);
  @override
  get hashCode => _uniffiDeepHash(homes).hashCode;
}

class CreditsUpdate extends Update {
  final CreditsView? credits;
  const CreditsUpdate({this.credits});
  CreditsUpdate._(CreditsView? this.credits);
  static LiftRetVal<CreditsUpdate> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final credits_lifted = FfiConverterOptionalCreditsView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final credits = credits_lifted.value;
    new_offset += credits_lifted.bytesRead;
    return LiftRetVal(CreditsUpdate._(credits), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterOptionalCreditsView.allocationSize(credits) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 6);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterOptionalCreditsView.write(
      credits,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is CreditsUpdate && credits == other.credits;
  @override
  get hashCode => credits.hashCode;
}

class CreditHistoryUpdate extends Update {
  final CreditHistoryView? history;
  const CreditHistoryUpdate({this.history});
  CreditHistoryUpdate._(CreditHistoryView? this.history);
  static LiftRetVal<CreditHistoryUpdate> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final history_lifted = FfiConverterOptionalCreditHistoryView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final history = history_lifted.value;
    new_offset += history_lifted.bytesRead;
    return LiftRetVal(CreditHistoryUpdate._(history), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterOptionalCreditHistoryView.allocationSize(history) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 7);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterOptionalCreditHistoryView.write(
      history,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is CreditHistoryUpdate && history == other.history;
  @override
  get hashCode => history.hashCode;
}

class ModelsUpdate extends Update {
  final List<ModelView> models;
  const ModelsUpdate({required this.models});
  ModelsUpdate._(List<ModelView> this.models);
  static LiftRetVal<ModelsUpdate> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final models_lifted = FfiConverterSequenceModelView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final models = models_lifted.value;
    new_offset += models_lifted.bytesRead;
    return LiftRetVal(ModelsUpdate._(models), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSequenceModelView.allocationSize(models) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 8);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSequenceModelView.write(
      models,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ModelsUpdate && _uniffiDeepEquals(models, other.models);
  @override
  get hashCode => _uniffiDeepHash(models).hashCode;
}

class SettingsUpdate extends Update {
  final SettingsView? settings;
  const SettingsUpdate({this.settings});
  SettingsUpdate._(SettingsView? this.settings);
  static LiftRetVal<SettingsUpdate> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final settings_lifted = FfiConverterOptionalSettingsView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final settings = settings_lifted.value;
    new_offset += settings_lifted.bytesRead;
    return LiftRetVal(SettingsUpdate._(settings), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterOptionalSettingsView.allocationSize(settings) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 9);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterOptionalSettingsView.write(
      settings,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is SettingsUpdate && settings == other.settings;
  @override
  get hashCode => settings.hashCode;
}

class RoutinesUpdate extends Update {
  final List<RoutineView> routines;
  const RoutinesUpdate({required this.routines});
  RoutinesUpdate._(List<RoutineView> this.routines);
  static LiftRetVal<RoutinesUpdate> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final routines_lifted = FfiConverterSequenceRoutineView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final routines = routines_lifted.value;
    new_offset += routines_lifted.bytesRead;
    return LiftRetVal(RoutinesUpdate._(routines), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSequenceRoutineView.allocationSize(routines) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 10);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSequenceRoutineView.write(
      routines,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is RoutinesUpdate && _uniffiDeepEquals(routines, other.routines);
  @override
  get hashCode => _uniffiDeepHash(routines).hashCode;
}

class SearchUpdate extends Update {
  final SearchView search;
  const SearchUpdate({required this.search});
  SearchUpdate._(SearchView this.search);
  static LiftRetVal<SearchUpdate> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final search_lifted = FfiConverterSearchView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final search = search_lifted.value;
    new_offset += search_lifted.bytesRead;
    return LiftRetVal(SearchUpdate._(search), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSearchView.allocationSize(search) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 11);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSearchView.write(
      search,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is SearchUpdate && search == other.search;
  @override
  get hashCode => search.hashCode;
}

class ComposerUpdate extends Update {
  final String chat;
  final String text;
  final List<AttachmentView> attachments;
  const ComposerUpdate({
    required this.chat,
    required this.text,
    required this.attachments,
  });
  ComposerUpdate._(
    String this.chat,
    String this.text,
    List<AttachmentView> this.attachments,
  );
  static LiftRetVal<ComposerUpdate> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final chat_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final chat = chat_lifted.value;
    new_offset += chat_lifted.bytesRead;
    final text_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final text = text_lifted.value;
    new_offset += text_lifted.bytesRead;
    final attachments_lifted = FfiConverterSequenceAttachmentView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final attachments = attachments_lifted.value;
    new_offset += attachments_lifted.bytesRead;
    return LiftRetVal(ComposerUpdate._(chat, text, attachments), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(chat) +
        FfiConverterString.allocationSize(text) +
        FfiConverterSequenceAttachmentView.allocationSize(attachments) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 12);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      chat,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      text,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceAttachmentView.write(
      attachments,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ComposerUpdate &&
          chat == other.chat &&
          text == other.text &&
          _uniffiDeepEquals(attachments, other.attachments);
  @override
  get hashCode => (chat, text, _uniffiDeepHash(attachments)).hashCode;
}

class UnsentUpdate extends Update {
  final String? chat;
  final String text;
  final List<AttachmentView> attachments;
  const UnsentUpdate({
    this.chat,
    required this.text,
    required this.attachments,
  });
  UnsentUpdate._(
    String? this.chat,
    String this.text,
    List<AttachmentView> this.attachments,
  );
  static LiftRetVal<UnsentUpdate> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final chat_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final chat = chat_lifted.value;
    new_offset += chat_lifted.bytesRead;
    final text_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final text = text_lifted.value;
    new_offset += text_lifted.bytesRead;
    final attachments_lifted = FfiConverterSequenceAttachmentView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final attachments = attachments_lifted.value;
    new_offset += attachments_lifted.bytesRead;
    return LiftRetVal(UnsentUpdate._(chat, text, attachments), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterOptionalString.allocationSize(chat) +
        FfiConverterString.allocationSize(text) +
        FfiConverterSequenceAttachmentView.allocationSize(attachments) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 13);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterOptionalString.write(
      chat,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      text,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceAttachmentView.write(
      attachments,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is UnsentUpdate &&
          chat == other.chat &&
          text == other.text &&
          _uniffiDeepEquals(attachments, other.attachments);
  @override
  get hashCode => (chat, text, _uniffiDeepHash(attachments)).hashCode;
}

class PasswordChangedUpdate extends Update {
  final ErrorView? error;
  const PasswordChangedUpdate({this.error});
  PasswordChangedUpdate._(ErrorView? this.error);
  static LiftRetVal<PasswordChangedUpdate> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final error_lifted = FfiConverterOptionalErrorView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final error = error_lifted.value;
    new_offset += error_lifted.bytesRead;
    return LiftRetVal(PasswordChangedUpdate._(error), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterOptionalErrorView.allocationSize(error) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 14);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterOptionalErrorView.write(
      error,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is PasswordChangedUpdate && error == other.error;
  @override
  get hashCode => error.hashCode;
}

class ErrorUpdate extends Update {
  final ErrorView error;
  const ErrorUpdate({required this.error});
  ErrorUpdate._(ErrorView this.error);
  static LiftRetVal<ErrorUpdate> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final error_lifted = FfiConverterErrorView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final error = error_lifted.value;
    new_offset += error_lifted.bytesRead;
    return LiftRetVal(ErrorUpdate._(error), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterErrorView.allocationSize(error) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 15);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterErrorView.write(
      error,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is ErrorUpdate && error == other.error;
  @override
  get hashCode => error.hashCode;
}

sealed class EnclaveCheckView {
  const EnclaveCheckView();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterEnclaveCheckView {
  static EnclaveCheckView lift(RustBuffer buffer) {
    return FfiConverterEnclaveCheckView.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<EnclaveCheckView> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = DirectEnclaveCheckView.read(subview);
        return LiftRetVal<EnclaveCheckView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = CheckingEnclaveCheckView.read(subview);
        return LiftRetVal<EnclaveCheckView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = FailedEnclaveCheckView.read(subview);
        return LiftRetVal<EnclaveCheckView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 4:
        final lifted = VerifiedEnclaveCheckView.read(subview);
        return LiftRetVal<EnclaveCheckView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 5:
        final lifted = UnknownEnclaveCheckView.read(subview);
        return LiftRetVal<EnclaveCheckView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(EnclaveCheckView value) {
    return value.lower();
  }

  static int allocationSize(EnclaveCheckView value) {
    return value.allocationSize();
  }

  static int write(EnclaveCheckView value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class DirectEnclaveCheckView extends EnclaveCheckView {
  const DirectEnclaveCheckView();
  DirectEnclaveCheckView._();
  static LiftRetVal<DirectEnclaveCheckView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(DirectEnclaveCheckView._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is DirectEnclaveCheckView;
  @override
  get hashCode => 0;
}

class CheckingEnclaveCheckView extends EnclaveCheckView {
  const CheckingEnclaveCheckView();
  CheckingEnclaveCheckView._();
  static LiftRetVal<CheckingEnclaveCheckView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(CheckingEnclaveCheckView._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is CheckingEnclaveCheckView;
  @override
  get hashCode => 0;
}

class FailedEnclaveCheckView extends EnclaveCheckView {
  const FailedEnclaveCheckView();
  FailedEnclaveCheckView._();
  static LiftRetVal<FailedEnclaveCheckView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(FailedEnclaveCheckView._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is FailedEnclaveCheckView;
  @override
  get hashCode => 0;
}

class VerifiedEnclaveCheckView extends EnclaveCheckView {
  final EnclaveReportView report;
  const VerifiedEnclaveCheckView({required this.report});
  VerifiedEnclaveCheckView._(EnclaveReportView this.report);
  static LiftRetVal<VerifiedEnclaveCheckView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final report_lifted = FfiConverterEnclaveReportView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final report = report_lifted.value;
    new_offset += report_lifted.bytesRead;
    return LiftRetVal(VerifiedEnclaveCheckView._(report), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterEnclaveReportView.allocationSize(report) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 4);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterEnclaveReportView.write(
      report,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is VerifiedEnclaveCheckView && report == other.report;
  @override
  get hashCode => report.hashCode;
}

class UnknownEnclaveCheckView extends EnclaveCheckView {
  const UnknownEnclaveCheckView();
  UnknownEnclaveCheckView._();
  static LiftRetVal<UnknownEnclaveCheckView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(UnknownEnclaveCheckView._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 5);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is UnknownEnclaveCheckView;
  @override
  get hashCode => 0;
}

sealed class TcbView {
  const TcbView();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterTcbView {
  static TcbView lift(RustBuffer buffer) {
    return FfiConverterTcbView.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<TcbView> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = UpToDateTcbView.read(subview);
        return LiftRetVal<TcbView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = AdvisoriesTcbView.read(subview);
        return LiftRetVal<TcbView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(TcbView value) {
    return value.lower();
  }

  static int allocationSize(TcbView value) {
    return value.allocationSize();
  }

  static int write(TcbView value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class UpToDateTcbView extends TcbView {
  const UpToDateTcbView();
  UpToDateTcbView._();
  static LiftRetVal<UpToDateTcbView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(UpToDateTcbView._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is UpToDateTcbView;
  @override
  get hashCode => 0;
}

class AdvisoriesTcbView extends TcbView {
  final List<String> ids;
  const AdvisoriesTcbView({required this.ids});
  AdvisoriesTcbView._(List<String> this.ids);
  static LiftRetVal<AdvisoriesTcbView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final ids_lifted = FfiConverterSequenceString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final ids = ids_lifted.value;
    new_offset += ids_lifted.bytesRead;
    return LiftRetVal(AdvisoriesTcbView._(ids), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSequenceString.allocationSize(ids) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSequenceString.write(
      ids,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is AdvisoriesTcbView && _uniffiDeepEquals(ids, other.ids);
  @override
  get hashCode => _uniffiDeepHash(ids).hashCode;
}

sealed class AccountDeletion {
  const AccountDeletion();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterAccountDeletion {
  static AccountDeletion lift(RustBuffer buffer) {
    return FfiConverterAccountDeletion.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<AccountDeletion> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = StretchingAccountDeletion.read(subview);
        return LiftRetVal<AccountDeletion>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = DisconnectingAccountDeletion.read(subview);
        return LiftRetVal<AccountDeletion>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = DeletingAccountDeletion.read(subview);
        return LiftRetVal<AccountDeletion>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 4:
        final lifted = RefusedAccountDeletion.read(subview);
        return LiftRetVal<AccountDeletion>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(AccountDeletion value) {
    return value.lower();
  }

  static int allocationSize(AccountDeletion value) {
    return value.allocationSize();
  }

  static int write(AccountDeletion value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class StretchingAccountDeletion extends AccountDeletion {
  const StretchingAccountDeletion();
  StretchingAccountDeletion._();
  static LiftRetVal<StretchingAccountDeletion> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(StretchingAccountDeletion._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is StretchingAccountDeletion;
  @override
  get hashCode => 0;
}

class DisconnectingAccountDeletion extends AccountDeletion {
  const DisconnectingAccountDeletion();
  DisconnectingAccountDeletion._();
  static LiftRetVal<DisconnectingAccountDeletion> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(DisconnectingAccountDeletion._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is DisconnectingAccountDeletion;
  @override
  get hashCode => 0;
}

class DeletingAccountDeletion extends AccountDeletion {
  const DeletingAccountDeletion();
  DeletingAccountDeletion._();
  static LiftRetVal<DeletingAccountDeletion> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(DeletingAccountDeletion._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is DeletingAccountDeletion;
  @override
  get hashCode => 0;
}

class RefusedAccountDeletion extends AccountDeletion {
  final ErrorView error;
  const RefusedAccountDeletion({required this.error});
  RefusedAccountDeletion._(ErrorView this.error);
  static LiftRetVal<RefusedAccountDeletion> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final error_lifted = FfiConverterErrorView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final error = error_lifted.value;
    new_offset += error_lifted.bytesRead;
    return LiftRetVal(RefusedAccountDeletion._(error), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterErrorView.allocationSize(error) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 4);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterErrorView.write(
      error,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is RefusedAccountDeletion && error == other.error;
  @override
  get hashCode => error.hashCode;
}

enum ApprovalMode { ask, auto }

class FfiConverterApprovalMode {
  static LiftRetVal<ApprovalMode> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(ApprovalMode.ask, 4);
      case 2:
        return LiftRetVal(ApprovalMode.auto, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static ApprovalMode lift(RustBuffer buffer) {
    return FfiConverterApprovalMode.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(ApprovalMode input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(ApprovalMode _value) {
    return 4;
  }

  static int write(ApprovalMode value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

sealed class ApprovalState {
  const ApprovalState();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterApprovalState {
  static ApprovalState lift(RustBuffer buffer) {
    return FfiConverterApprovalState.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<ApprovalState> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = AskedApprovalState.read(subview);
        return LiftRetVal<ApprovalState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = AnsweringApprovalState.read(subview);
        return LiftRetVal<ApprovalState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = AnsweredApprovalState.read(subview);
        return LiftRetVal<ApprovalState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(ApprovalState value) {
    return value.lower();
  }

  static int allocationSize(ApprovalState value) {
    return value.allocationSize();
  }

  static int write(ApprovalState value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class AskedApprovalState extends ApprovalState {
  final bool signed;
  const AskedApprovalState({required this.signed});
  AskedApprovalState._(bool this.signed);
  static LiftRetVal<AskedApprovalState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final signed_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final signed = signed_lifted.value;
    new_offset += signed_lifted.bytesRead;
    return LiftRetVal(AskedApprovalState._(signed), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterBool.allocationSize(signed) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterBool.write(
      signed,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is AskedApprovalState && signed == other.signed;
  @override
  get hashCode => signed.hashCode;
}

class AnsweringApprovalState extends ApprovalState {
  final bool allow;
  const AnsweringApprovalState({required this.allow});
  AnsweringApprovalState._(bool this.allow);
  static LiftRetVal<AnsweringApprovalState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final allow_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final allow = allow_lifted.value;
    new_offset += allow_lifted.bytesRead;
    return LiftRetVal(AnsweringApprovalState._(allow), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterBool.allocationSize(allow) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterBool.write(
      allow,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is AnsweringApprovalState && allow == other.allow;
  @override
  get hashCode => allow.hashCode;
}

class AnsweredApprovalState extends ApprovalState {
  final bool allow;
  final String? by;
  const AnsweredApprovalState({required this.allow, this.by});
  AnsweredApprovalState._(bool this.allow, String? this.by);
  static LiftRetVal<AnsweredApprovalState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final allow_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final allow = allow_lifted.value;
    new_offset += allow_lifted.bytesRead;
    final by_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final by = by_lifted.value;
    new_offset += by_lifted.bytesRead;
    return LiftRetVal(AnsweredApprovalState._(allow, by), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterBool.allocationSize(allow) +
        FfiConverterOptionalString.allocationSize(by) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterBool.write(
      allow,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      by,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is AnsweredApprovalState && allow == other.allow && by == other.by;
  @override
  get hashCode => (allow, by).hashCode;
}

sealed class AttachState {
  const AttachState();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterAttachState {
  static AttachState lift(RustBuffer buffer) {
    return FfiConverterAttachState.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<AttachState> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = OpeningAttachState.read(subview);
        return LiftRetVal<AttachState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = AskingAttachState.read(subview);
        return LiftRetVal<AttachState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = WaitingAttachState.read(subview);
        return LiftRetVal<AttachState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 4:
        final lifted = AddingAttachState.read(subview);
        return LiftRetVal<AttachState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 5:
        final lifted = AddedAttachState.read(subview);
        return LiftRetVal<AttachState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 6:
        final lifted = DeclinedAttachState.read(subview);
        return LiftRetVal<AttachState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 7:
        final lifted = ExpiredAttachState.read(subview);
        return LiftRetVal<AttachState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 8:
        final lifted = FailedAttachState.read(subview);
        return LiftRetVal<AttachState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(AttachState value) {
    return value.lower();
  }

  static int allocationSize(AttachState value) {
    return value.allocationSize();
  }

  static int write(AttachState value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class OpeningAttachState extends AttachState {
  const OpeningAttachState();
  OpeningAttachState._();
  static LiftRetVal<OpeningAttachState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(OpeningAttachState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is OpeningAttachState;
  @override
  get hashCode => 0;
}

class AskingAttachState extends AttachState {
  final String name;
  const AskingAttachState({required this.name});
  AskingAttachState._(String this.name);
  static LiftRetVal<AskingAttachState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final name_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    return LiftRetVal(AskingAttachState._(name), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(name) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      name,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is AskingAttachState && name == other.name;
  @override
  get hashCode => name.hashCode;
}

class WaitingAttachState extends AttachState {
  final String name;
  const WaitingAttachState({required this.name});
  WaitingAttachState._(String this.name);
  static LiftRetVal<WaitingAttachState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final name_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    return LiftRetVal(WaitingAttachState._(name), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(name) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      name,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is WaitingAttachState && name == other.name;
  @override
  get hashCode => name.hashCode;
}

class AddingAttachState extends AttachState {
  final String name;
  const AddingAttachState({required this.name});
  AddingAttachState._(String this.name);
  static LiftRetVal<AddingAttachState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final name_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    return LiftRetVal(AddingAttachState._(name), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(name) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 4);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      name,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is AddingAttachState && name == other.name;
  @override
  get hashCode => name.hashCode;
}

class AddedAttachState extends AttachState {
  final String name;
  const AddedAttachState({required this.name});
  AddedAttachState._(String this.name);
  static LiftRetVal<AddedAttachState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final name_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    return LiftRetVal(AddedAttachState._(name), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(name) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 5);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      name,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is AddedAttachState && name == other.name;
  @override
  get hashCode => name.hashCode;
}

class DeclinedAttachState extends AttachState {
  const DeclinedAttachState();
  DeclinedAttachState._();
  static LiftRetVal<DeclinedAttachState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(DeclinedAttachState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 6);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is DeclinedAttachState;
  @override
  get hashCode => 0;
}

class ExpiredAttachState extends AttachState {
  const ExpiredAttachState();
  ExpiredAttachState._();
  static LiftRetVal<ExpiredAttachState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(ExpiredAttachState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 7);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is ExpiredAttachState;
  @override
  get hashCode => 0;
}

class FailedAttachState extends AttachState {
  final ErrorView error;
  const FailedAttachState({required this.error});
  FailedAttachState._(ErrorView this.error);
  static LiftRetVal<FailedAttachState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final error_lifted = FfiConverterErrorView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final error = error_lifted.value;
    new_offset += error_lifted.bytesRead;
    return LiftRetVal(FailedAttachState._(error), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterErrorView.allocationSize(error) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 8);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterErrorView.write(
      error,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is FailedAttachState && error == other.error;
  @override
  get hashCode => error.hashCode;
}

sealed class BlockContent {
  const BlockContent();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterBlockContent {
  static BlockContent lift(RustBuffer buffer) {
    return FfiConverterBlockContent.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<BlockContent> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = UserBlockContent.read(subview);
        return LiftRetVal<BlockContent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = PendingSendBlockContent.read(subview);
        return LiftRetVal<BlockContent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = AssistantBlockContent.read(subview);
        return LiftRetVal<BlockContent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 4:
        final lifted = ReasoningBlockContent.read(subview);
        return LiftRetVal<BlockContent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 5:
        final lifted = ToolCallBlockContent.read(subview);
        return LiftRetVal<BlockContent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 6:
        final lifted = ApprovalBlockContent.read(subview);
        return LiftRetVal<BlockContent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 7:
        final lifted = OfferBlockContent.read(subview);
        return LiftRetVal<BlockContent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 8:
        final lifted = FolderRequestBlockContent.read(subview);
        return LiftRetVal<BlockContent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 9:
        final lifted = QuestionBlockContent.read(subview);
        return LiftRetVal<BlockContent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 10:
        final lifted = HandOverBlockContent.read(subview);
        return LiftRetVal<BlockContent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 11:
        final lifted = PicturesBlockContent.read(subview);
        return LiftRetVal<BlockContent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 12:
        final lifted = ProductsBlockContent.read(subview);
        return LiftRetVal<BlockContent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 13:
        final lifted = OrderBlockContent.read(subview);
        return LiftRetVal<BlockContent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 14:
        final lifted = SummaryBlockContent.read(subview);
        return LiftRetVal<BlockContent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 15:
        final lifted = EffectBlockContent.read(subview);
        return LiftRetVal<BlockContent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 16:
        final lifted = TurnEndBlockContent.read(subview);
        return LiftRetVal<BlockContent>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(BlockContent value) {
    return value.lower();
  }

  static int allocationSize(BlockContent value) {
    return value.allocationSize();
  }

  static int write(BlockContent value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class UserBlockContent extends BlockContent {
  final String node;
  final String text;
  final List<AttachmentView> attachments;
  final bool mine;
  final RoutineRef? routine;
  final Branches? branches;
  const UserBlockContent({
    required this.node,
    required this.text,
    required this.attachments,
    required this.mine,
    this.routine,
    this.branches,
  });
  UserBlockContent._(
    String this.node,
    String this.text,
    List<AttachmentView> this.attachments,
    bool this.mine,
    RoutineRef? this.routine,
    Branches? this.branches,
  );
  static LiftRetVal<UserBlockContent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final node_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final node = node_lifted.value;
    new_offset += node_lifted.bytesRead;
    final text_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final text = text_lifted.value;
    new_offset += text_lifted.bytesRead;
    final attachments_lifted = FfiConverterSequenceAttachmentView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final attachments = attachments_lifted.value;
    new_offset += attachments_lifted.bytesRead;
    final mine_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final mine = mine_lifted.value;
    new_offset += mine_lifted.bytesRead;
    final routine_lifted = FfiConverterOptionalRoutineRef.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final routine = routine_lifted.value;
    new_offset += routine_lifted.bytesRead;
    final branches_lifted = FfiConverterOptionalBranches.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final branches = branches_lifted.value;
    new_offset += branches_lifted.bytesRead;
    return LiftRetVal(
      UserBlockContent._(node, text, attachments, mine, routine, branches),
      new_offset,
    );
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(node) +
        FfiConverterString.allocationSize(text) +
        FfiConverterSequenceAttachmentView.allocationSize(attachments) +
        FfiConverterBool.allocationSize(mine) +
        FfiConverterOptionalRoutineRef.allocationSize(routine) +
        FfiConverterOptionalBranches.allocationSize(branches) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      node,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      text,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceAttachmentView.write(
      attachments,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      mine,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalRoutineRef.write(
      routine,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalBranches.write(
      branches,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is UserBlockContent &&
          node == other.node &&
          text == other.text &&
          _uniffiDeepEquals(attachments, other.attachments) &&
          mine == other.mine &&
          routine == other.routine &&
          branches == other.branches;
  @override
  get hashCode => (
    node,
    text,
    _uniffiDeepHash(attachments),
    mine,
    routine,
    branches,
  ).hashCode;
}

class PendingSendBlockContent extends BlockContent {
  final String text;
  final List<AttachmentView> attachments;
  const PendingSendBlockContent({
    required this.text,
    required this.attachments,
  });
  PendingSendBlockContent._(
    String this.text,
    List<AttachmentView> this.attachments,
  );
  static LiftRetVal<PendingSendBlockContent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final text_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final text = text_lifted.value;
    new_offset += text_lifted.bytesRead;
    final attachments_lifted = FfiConverterSequenceAttachmentView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final attachments = attachments_lifted.value;
    new_offset += attachments_lifted.bytesRead;
    return LiftRetVal(PendingSendBlockContent._(text, attachments), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(text) +
        FfiConverterSequenceAttachmentView.allocationSize(attachments) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      text,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceAttachmentView.write(
      attachments,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is PendingSendBlockContent &&
          text == other.text &&
          _uniffiDeepEquals(attachments, other.attachments);
  @override
  get hashCode => (text, _uniffiDeepHash(attachments)).hashCode;
}

class AssistantBlockContent extends BlockContent {
  final String node;
  final List<MdBlock> markdown;
  final bool streaming;
  final String model;
  final Branches? branches;
  const AssistantBlockContent({
    required this.node,
    required this.markdown,
    required this.streaming,
    required this.model,
    this.branches,
  });
  AssistantBlockContent._(
    String this.node,
    List<MdBlock> this.markdown,
    bool this.streaming,
    String this.model,
    Branches? this.branches,
  );
  static LiftRetVal<AssistantBlockContent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final node_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final node = node_lifted.value;
    new_offset += node_lifted.bytesRead;
    final markdown_lifted = FfiConverterSequenceMdBlock.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final markdown = markdown_lifted.value;
    new_offset += markdown_lifted.bytesRead;
    final streaming_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final streaming = streaming_lifted.value;
    new_offset += streaming_lifted.bytesRead;
    final model_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final model = model_lifted.value;
    new_offset += model_lifted.bytesRead;
    final branches_lifted = FfiConverterOptionalBranches.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final branches = branches_lifted.value;
    new_offset += branches_lifted.bytesRead;
    return LiftRetVal(
      AssistantBlockContent._(node, markdown, streaming, model, branches),
      new_offset,
    );
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(node) +
        FfiConverterSequenceMdBlock.allocationSize(markdown) +
        FfiConverterBool.allocationSize(streaming) +
        FfiConverterString.allocationSize(model) +
        FfiConverterOptionalBranches.allocationSize(branches) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      node,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceMdBlock.write(
      markdown,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      streaming,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      model,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalBranches.write(
      branches,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is AssistantBlockContent &&
          node == other.node &&
          _uniffiDeepEquals(markdown, other.markdown) &&
          streaming == other.streaming &&
          model == other.model &&
          branches == other.branches;
  @override
  get hashCode =>
      (node, _uniffiDeepHash(markdown), streaming, model, branches).hashCode;
}

class ReasoningBlockContent extends BlockContent {
  final String node;
  final List<MdBlock> markdown;
  final bool streaming;
  final Branches? branches;
  const ReasoningBlockContent({
    required this.node,
    required this.markdown,
    required this.streaming,
    this.branches,
  });
  ReasoningBlockContent._(
    String this.node,
    List<MdBlock> this.markdown,
    bool this.streaming,
    Branches? this.branches,
  );
  static LiftRetVal<ReasoningBlockContent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final node_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final node = node_lifted.value;
    new_offset += node_lifted.bytesRead;
    final markdown_lifted = FfiConverterSequenceMdBlock.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final markdown = markdown_lifted.value;
    new_offset += markdown_lifted.bytesRead;
    final streaming_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final streaming = streaming_lifted.value;
    new_offset += streaming_lifted.bytesRead;
    final branches_lifted = FfiConverterOptionalBranches.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final branches = branches_lifted.value;
    new_offset += branches_lifted.bytesRead;
    return LiftRetVal(
      ReasoningBlockContent._(node, markdown, streaming, branches),
      new_offset,
    );
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(node) +
        FfiConverterSequenceMdBlock.allocationSize(markdown) +
        FfiConverterBool.allocationSize(streaming) +
        FfiConverterOptionalBranches.allocationSize(branches) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 4);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      node,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceMdBlock.write(
      markdown,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      streaming,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalBranches.write(
      branches,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ReasoningBlockContent &&
          node == other.node &&
          _uniffiDeepEquals(markdown, other.markdown) &&
          streaming == other.streaming &&
          branches == other.branches;
  @override
  get hashCode =>
      (node, _uniffiDeepHash(markdown), streaming, branches).hashCode;
}

class ToolCallBlockContent extends BlockContent {
  final String node;
  final String? name;
  final ToolTitle title;
  final String? repeats;
  final String input;
  final ToolStatus status;
  final int? exitCode;
  final int? workingSince;
  final List<OutputPart> output;
  final bool watch;
  final Branches? branches;
  const ToolCallBlockContent({
    required this.node,
    this.name,
    required this.title,
    this.repeats,
    required this.input,
    required this.status,
    this.exitCode,
    this.workingSince,
    required this.output,
    required this.watch,
    this.branches,
  });
  ToolCallBlockContent._(
    String this.node,
    String? this.name,
    ToolTitle this.title,
    String? this.repeats,
    String this.input,
    ToolStatus this.status,
    int? this.exitCode,
    int? this.workingSince,
    List<OutputPart> this.output,
    bool this.watch,
    Branches? this.branches,
  );
  static LiftRetVal<ToolCallBlockContent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final node_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final node = node_lifted.value;
    new_offset += node_lifted.bytesRead;
    final name_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    final title_lifted = FfiConverterToolTitle.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final title = title_lifted.value;
    new_offset += title_lifted.bytesRead;
    final repeats_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final repeats = repeats_lifted.value;
    new_offset += repeats_lifted.bytesRead;
    final input_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final input = input_lifted.value;
    new_offset += input_lifted.bytesRead;
    final status_int = buf.buffer.asByteData(new_offset).getInt32(0);
    final status = FfiConverterToolStatus.lift(
      toRustBuffer(createUint8ListFromInt(status_int)),
    );
    new_offset += 4;
    final exitCode_lifted = FfiConverterOptionalInt32.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final exitCode = exitCode_lifted.value;
    new_offset += exitCode_lifted.bytesRead;
    final workingSince_lifted = FfiConverterOptionalUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final workingSince = workingSince_lifted.value;
    new_offset += workingSince_lifted.bytesRead;
    final output_lifted = FfiConverterSequenceOutputPart.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final output = output_lifted.value;
    new_offset += output_lifted.bytesRead;
    final watch_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final watch = watch_lifted.value;
    new_offset += watch_lifted.bytesRead;
    final branches_lifted = FfiConverterOptionalBranches.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final branches = branches_lifted.value;
    new_offset += branches_lifted.bytesRead;
    return LiftRetVal(
      ToolCallBlockContent._(
        node,
        name,
        title,
        repeats,
        input,
        status,
        exitCode,
        workingSince,
        output,
        watch,
        branches,
      ),
      new_offset,
    );
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(node) +
        FfiConverterOptionalString.allocationSize(name) +
        FfiConverterToolTitle.allocationSize(title) +
        FfiConverterOptionalString.allocationSize(repeats) +
        FfiConverterString.allocationSize(input) +
        4 +
        FfiConverterOptionalInt32.allocationSize(exitCode) +
        FfiConverterOptionalUInt64.allocationSize(workingSince) +
        FfiConverterSequenceOutputPart.allocationSize(output) +
        FfiConverterBool.allocationSize(watch) +
        FfiConverterOptionalBranches.allocationSize(branches) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 5);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      node,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      name,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterToolTitle.write(
      title,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      repeats,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      input,
      Uint8List.view(buf.buffer, new_offset),
    );
    final status_buffer = FfiConverterToolStatus.lower(status);
    final status_int = status_buffer.asUint8List().buffer.asByteData().getInt32(
      0,
    );
    buf.buffer.asByteData(new_offset).setInt32(0, status_int);
    new_offset += 4;
    new_offset += FfiConverterOptionalInt32.write(
      exitCode,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalUInt64.write(
      workingSince,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceOutputPart.write(
      output,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      watch,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalBranches.write(
      branches,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ToolCallBlockContent &&
          node == other.node &&
          name == other.name &&
          title == other.title &&
          repeats == other.repeats &&
          input == other.input &&
          status == other.status &&
          exitCode == other.exitCode &&
          workingSince == other.workingSince &&
          _uniffiDeepEquals(output, other.output) &&
          watch == other.watch &&
          branches == other.branches;
  @override
  get hashCode => (
    node,
    name,
    title,
    repeats,
    input,
    status,
    exitCode,
    workingSince,
    _uniffiDeepHash(output),
    watch,
    branches,
  ).hashCode;
}

class ApprovalBlockContent extends BlockContent {
  final String call;
  final String name;
  final ToolTitle title;
  final String input;
  final ApprovalState state;
  final String? why;
  const ApprovalBlockContent({
    required this.call,
    required this.name,
    required this.title,
    required this.input,
    required this.state,
    this.why,
  });
  ApprovalBlockContent._(
    String this.call,
    String this.name,
    ToolTitle this.title,
    String this.input,
    ApprovalState this.state,
    String? this.why,
  );
  static LiftRetVal<ApprovalBlockContent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final call_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final call = call_lifted.value;
    new_offset += call_lifted.bytesRead;
    final name_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    final title_lifted = FfiConverterToolTitle.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final title = title_lifted.value;
    new_offset += title_lifted.bytesRead;
    final input_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final input = input_lifted.value;
    new_offset += input_lifted.bytesRead;
    final state_lifted = FfiConverterApprovalState.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final state = state_lifted.value;
    new_offset += state_lifted.bytesRead;
    final why_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final why = why_lifted.value;
    new_offset += why_lifted.bytesRead;
    return LiftRetVal(
      ApprovalBlockContent._(call, name, title, input, state, why),
      new_offset,
    );
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(call) +
        FfiConverterString.allocationSize(name) +
        FfiConverterToolTitle.allocationSize(title) +
        FfiConverterString.allocationSize(input) +
        FfiConverterApprovalState.allocationSize(state) +
        FfiConverterOptionalString.allocationSize(why) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 6);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      call,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      name,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterToolTitle.write(
      title,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      input,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterApprovalState.write(
      state,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      why,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ApprovalBlockContent &&
          call == other.call &&
          name == other.name &&
          title == other.title &&
          input == other.input &&
          state == other.state &&
          why == other.why;
  @override
  get hashCode => (call, name, title, input, state, why).hashCode;
}

class OfferBlockContent extends BlockContent {
  final String call;
  final String home;
  final Grant grant;
  final ConnectionProvider? provider;
  final OfferState state;
  const OfferBlockContent({
    required this.call,
    required this.home,
    required this.grant,
    this.provider,
    required this.state,
  });
  OfferBlockContent._(
    String this.call,
    String this.home,
    Grant this.grant,
    ConnectionProvider? this.provider,
    OfferState this.state,
  );
  static LiftRetVal<OfferBlockContent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final call_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final call = call_lifted.value;
    new_offset += call_lifted.bytesRead;
    final home_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final home = home_lifted.value;
    new_offset += home_lifted.bytesRead;
    final grant_int = buf.buffer.asByteData(new_offset).getInt32(0);
    final grant = FfiConverterGrant.lift(
      toRustBuffer(createUint8ListFromInt(grant_int)),
    );
    new_offset += 4;
    final provider_lifted = FfiConverterOptionalConnectionProvider.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final provider = provider_lifted.value;
    new_offset += provider_lifted.bytesRead;
    final state_lifted = FfiConverterOfferState.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final state = state_lifted.value;
    new_offset += state_lifted.bytesRead;
    return LiftRetVal(
      OfferBlockContent._(call, home, grant, provider, state),
      new_offset,
    );
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(call) +
        FfiConverterString.allocationSize(home) +
        4 +
        FfiConverterOptionalConnectionProvider.allocationSize(provider) +
        FfiConverterOfferState.allocationSize(state) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 7);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      call,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      home,
      Uint8List.view(buf.buffer, new_offset),
    );
    final grant_buffer = FfiConverterGrant.lower(grant);
    final grant_int = grant_buffer.asUint8List().buffer.asByteData().getInt32(
      0,
    );
    buf.buffer.asByteData(new_offset).setInt32(0, grant_int);
    new_offset += 4;
    new_offset += FfiConverterOptionalConnectionProvider.write(
      provider,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOfferState.write(
      state,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is OfferBlockContent &&
          call == other.call &&
          home == other.home &&
          grant == other.grant &&
          provider == other.provider &&
          state == other.state;
  @override
  get hashCode => (call, home, grant, provider, state).hashCode;
}

class FolderRequestBlockContent extends BlockContent {
  final String call;
  final String path;
  final bool change;
  final String? why;
  final String computer;
  final String command;
  final String? warning;
  final FolderRequestState state;
  const FolderRequestBlockContent({
    required this.call,
    required this.path,
    required this.change,
    this.why,
    required this.computer,
    required this.command,
    this.warning,
    required this.state,
  });
  FolderRequestBlockContent._(
    String this.call,
    String this.path,
    bool this.change,
    String? this.why,
    String this.computer,
    String this.command,
    String? this.warning,
    FolderRequestState this.state,
  );
  static LiftRetVal<FolderRequestBlockContent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final call_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final call = call_lifted.value;
    new_offset += call_lifted.bytesRead;
    final path_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final path = path_lifted.value;
    new_offset += path_lifted.bytesRead;
    final change_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final change = change_lifted.value;
    new_offset += change_lifted.bytesRead;
    final why_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final why = why_lifted.value;
    new_offset += why_lifted.bytesRead;
    final computer_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final computer = computer_lifted.value;
    new_offset += computer_lifted.bytesRead;
    final command_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final command = command_lifted.value;
    new_offset += command_lifted.bytesRead;
    final warning_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final warning = warning_lifted.value;
    new_offset += warning_lifted.bytesRead;
    final state_lifted = FfiConverterFolderRequestState.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final state = state_lifted.value;
    new_offset += state_lifted.bytesRead;
    return LiftRetVal(
      FolderRequestBlockContent._(
        call,
        path,
        change,
        why,
        computer,
        command,
        warning,
        state,
      ),
      new_offset,
    );
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(call) +
        FfiConverterString.allocationSize(path) +
        FfiConverterBool.allocationSize(change) +
        FfiConverterOptionalString.allocationSize(why) +
        FfiConverterString.allocationSize(computer) +
        FfiConverterString.allocationSize(command) +
        FfiConverterOptionalString.allocationSize(warning) +
        FfiConverterFolderRequestState.allocationSize(state) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 8);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      call,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      path,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      change,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      why,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      computer,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      command,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      warning,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterFolderRequestState.write(
      state,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is FolderRequestBlockContent &&
          call == other.call &&
          path == other.path &&
          change == other.change &&
          why == other.why &&
          computer == other.computer &&
          command == other.command &&
          warning == other.warning &&
          state == other.state;
  @override
  get hashCode =>
      (call, path, change, why, computer, command, warning, state).hashCode;
}

class QuestionBlockContent extends BlockContent {
  final String call;
  final String question;
  final List<String> options;
  final QuestionState state;
  const QuestionBlockContent({
    required this.call,
    required this.question,
    required this.options,
    required this.state,
  });
  QuestionBlockContent._(
    String this.call,
    String this.question,
    List<String> this.options,
    QuestionState this.state,
  );
  static LiftRetVal<QuestionBlockContent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final call_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final call = call_lifted.value;
    new_offset += call_lifted.bytesRead;
    final question_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final question = question_lifted.value;
    new_offset += question_lifted.bytesRead;
    final options_lifted = FfiConverterSequenceString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final options = options_lifted.value;
    new_offset += options_lifted.bytesRead;
    final state_lifted = FfiConverterQuestionState.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final state = state_lifted.value;
    new_offset += state_lifted.bytesRead;
    return LiftRetVal(
      QuestionBlockContent._(call, question, options, state),
      new_offset,
    );
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(call) +
        FfiConverterString.allocationSize(question) +
        FfiConverterSequenceString.allocationSize(options) +
        FfiConverterQuestionState.allocationSize(state) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 9);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      call,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      question,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceString.write(
      options,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterQuestionState.write(
      state,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is QuestionBlockContent &&
          call == other.call &&
          question == other.question &&
          _uniffiDeepEquals(options, other.options) &&
          state == other.state;
  @override
  get hashCode => (call, question, _uniffiDeepHash(options), state).hashCode;
}

class HandOverBlockContent extends BlockContent {
  final String call;
  final String task;
  final List<String> answers;
  final QuestionState state;
  const HandOverBlockContent({
    required this.call,
    required this.task,
    required this.answers,
    required this.state,
  });
  HandOverBlockContent._(
    String this.call,
    String this.task,
    List<String> this.answers,
    QuestionState this.state,
  );
  static LiftRetVal<HandOverBlockContent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final call_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final call = call_lifted.value;
    new_offset += call_lifted.bytesRead;
    final task_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final task = task_lifted.value;
    new_offset += task_lifted.bytesRead;
    final answers_lifted = FfiConverterSequenceString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final answers = answers_lifted.value;
    new_offset += answers_lifted.bytesRead;
    final state_lifted = FfiConverterQuestionState.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final state = state_lifted.value;
    new_offset += state_lifted.bytesRead;
    return LiftRetVal(
      HandOverBlockContent._(call, task, answers, state),
      new_offset,
    );
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(call) +
        FfiConverterString.allocationSize(task) +
        FfiConverterSequenceString.allocationSize(answers) +
        FfiConverterQuestionState.allocationSize(state) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 10);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      call,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      task,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceString.write(
      answers,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterQuestionState.write(
      state,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is HandOverBlockContent &&
          call == other.call &&
          task == other.task &&
          _uniffiDeepEquals(answers, other.answers) &&
          state == other.state;
  @override
  get hashCode => (call, task, _uniffiDeepHash(answers), state).hashCode;
}

class PicturesBlockContent extends BlockContent {
  final String call;
  final List<PictureView> pictures;
  const PicturesBlockContent({required this.call, required this.pictures});
  PicturesBlockContent._(String this.call, List<PictureView> this.pictures);
  static LiftRetVal<PicturesBlockContent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final call_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final call = call_lifted.value;
    new_offset += call_lifted.bytesRead;
    final pictures_lifted = FfiConverterSequencePictureView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final pictures = pictures_lifted.value;
    new_offset += pictures_lifted.bytesRead;
    return LiftRetVal(PicturesBlockContent._(call, pictures), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(call) +
        FfiConverterSequencePictureView.allocationSize(pictures) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 11);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      call,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequencePictureView.write(
      pictures,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is PicturesBlockContent &&
          call == other.call &&
          _uniffiDeepEquals(pictures, other.pictures);
  @override
  get hashCode => (call, _uniffiDeepHash(pictures)).hashCode;
}

class ProductsBlockContent extends BlockContent {
  final String call;
  final List<ProductView> products;
  const ProductsBlockContent({required this.call, required this.products});
  ProductsBlockContent._(String this.call, List<ProductView> this.products);
  static LiftRetVal<ProductsBlockContent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final call_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final call = call_lifted.value;
    new_offset += call_lifted.bytesRead;
    final products_lifted = FfiConverterSequenceProductView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final products = products_lifted.value;
    new_offset += products_lifted.bytesRead;
    return LiftRetVal(ProductsBlockContent._(call, products), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(call) +
        FfiConverterSequenceProductView.allocationSize(products) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 12);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      call,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceProductView.write(
      products,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ProductsBlockContent &&
          call == other.call &&
          _uniffiDeepEquals(products, other.products);
  @override
  get hashCode => (call, _uniffiDeepHash(products)).hashCode;
}

class OrderBlockContent extends BlockContent {
  final String call;
  final OrderView order;
  const OrderBlockContent({required this.call, required this.order});
  OrderBlockContent._(String this.call, OrderView this.order);
  static LiftRetVal<OrderBlockContent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final call_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final call = call_lifted.value;
    new_offset += call_lifted.bytesRead;
    final order_lifted = FfiConverterOrderView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final order = order_lifted.value;
    new_offset += order_lifted.bytesRead;
    return LiftRetVal(OrderBlockContent._(call, order), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(call) +
        FfiConverterOrderView.allocationSize(order) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 13);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      call,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOrderView.write(
      order,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is OrderBlockContent && call == other.call && order == other.order;
  @override
  get hashCode => (call, order).hashCode;
}

class SummaryBlockContent extends BlockContent {
  final String node;
  final List<MdBlock> markdown;
  const SummaryBlockContent({required this.node, required this.markdown});
  SummaryBlockContent._(String this.node, List<MdBlock> this.markdown);
  static LiftRetVal<SummaryBlockContent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final node_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final node = node_lifted.value;
    new_offset += node_lifted.bytesRead;
    final markdown_lifted = FfiConverterSequenceMdBlock.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final markdown = markdown_lifted.value;
    new_offset += markdown_lifted.bytesRead;
    return LiftRetVal(SummaryBlockContent._(node, markdown), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(node) +
        FfiConverterSequenceMdBlock.allocationSize(markdown) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 14);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      node,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceMdBlock.write(
      markdown,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is SummaryBlockContent &&
          node == other.node &&
          _uniffiDeepEquals(markdown, other.markdown);
  @override
  get hashCode => (node, _uniffiDeepHash(markdown)).hashCode;
}

class EffectBlockContent extends BlockContent {
  final String node;
  final String what;
  final String detail;
  const EffectBlockContent({
    required this.node,
    required this.what,
    required this.detail,
  });
  EffectBlockContent._(String this.node, String this.what, String this.detail);
  static LiftRetVal<EffectBlockContent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final node_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final node = node_lifted.value;
    new_offset += node_lifted.bytesRead;
    final what_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final what = what_lifted.value;
    new_offset += what_lifted.bytesRead;
    final detail_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final detail = detail_lifted.value;
    new_offset += detail_lifted.bytesRead;
    return LiftRetVal(EffectBlockContent._(node, what, detail), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(node) +
        FfiConverterString.allocationSize(what) +
        FfiConverterString.allocationSize(detail) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 15);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      node,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      what,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      detail,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is EffectBlockContent &&
          node == other.node &&
          what == other.what &&
          detail == other.detail;
  @override
  get hashCode => (node, what, detail).hashCode;
}

class TurnEndBlockContent extends BlockContent {
  final TurnOutcome outcome;
  final Branches? branches;
  const TurnEndBlockContent({required this.outcome, this.branches});
  TurnEndBlockContent._(TurnOutcome this.outcome, Branches? this.branches);
  static LiftRetVal<TurnEndBlockContent> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final outcome_lifted = FfiConverterTurnOutcome.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final outcome = outcome_lifted.value;
    new_offset += outcome_lifted.bytesRead;
    final branches_lifted = FfiConverterOptionalBranches.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final branches = branches_lifted.value;
    new_offset += branches_lifted.bytesRead;
    return LiftRetVal(TurnEndBlockContent._(outcome, branches), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterTurnOutcome.allocationSize(outcome) +
        FfiConverterOptionalBranches.allocationSize(branches) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 16);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterTurnOutcome.write(
      outcome,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalBranches.write(
      branches,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is TurnEndBlockContent &&
          outcome == other.outcome &&
          branches == other.branches;
  @override
  get hashCode => (outcome, branches).hashCode;
}

enum ChangeAuthor { agent, user }

class FfiConverterChangeAuthor {
  static LiftRetVal<ChangeAuthor> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(ChangeAuthor.agent, 4);
      case 2:
        return LiftRetVal(ChangeAuthor.user, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static ChangeAuthor lift(RustBuffer buffer) {
    return FfiConverterChangeAuthor.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(ChangeAuthor input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(ChangeAuthor _value) {
    return 4;
  }

  static int write(ChangeAuthor value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

enum CodeTask { signUp, signIn }

class FfiConverterCodeTask {
  static LiftRetVal<CodeTask> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(CodeTask.signUp, 4);
      case 2:
        return LiftRetVal(CodeTask.signIn, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static CodeTask lift(RustBuffer buffer) {
    return FfiConverterCodeTask.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(CodeTask input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(CodeTask _value) {
    return 4;
  }

  static int write(CodeTask value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

enum ComputerView { absent, starting, ready, failed }

class FfiConverterComputerView {
  static LiftRetVal<ComputerView> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(ComputerView.absent, 4);
      case 2:
        return LiftRetVal(ComputerView.starting, 4);
      case 3:
        return LiftRetVal(ComputerView.ready, 4);
      case 4:
        return LiftRetVal(ComputerView.failed, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static ComputerView lift(RustBuffer buffer) {
    return FfiConverterComputerView.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(ComputerView input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(ComputerView _value) {
    return 4;
  }

  static int write(ComputerView value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

sealed class ConnectBy {
  const ConnectBy();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterConnectBy {
  static ConnectBy lift(RustBuffer buffer) {
    return FfiConverterConnectBy.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<ConnectBy> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = LexeConnectBy.read(subview);
        return LiftRetVal<ConnectBy>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = NwcConnectBy.read(subview);
        return LiftRetVal<ConnectBy>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = PastedConnectBy.read(subview);
        return LiftRetVal<ConnectBy>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(ConnectBy value) {
    return value.lower();
  }

  static int allocationSize(ConnectBy value) {
    return value.allocationSize();
  }

  static int write(ConnectBy value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class LexeConnectBy extends ConnectBy {
  const LexeConnectBy();
  LexeConnectBy._();
  static LiftRetVal<LexeConnectBy> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(LexeConnectBy._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is LexeConnectBy;
  @override
  get hashCode => 0;
}

class NwcConnectBy extends ConnectBy {
  final NwcWallet? wallet;
  const NwcConnectBy({this.wallet});
  NwcConnectBy._(NwcWallet? this.wallet);
  static LiftRetVal<NwcConnectBy> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final wallet_lifted = FfiConverterOptionalNwcWallet.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final wallet = wallet_lifted.value;
    new_offset += wallet_lifted.bytesRead;
    return LiftRetVal(NwcConnectBy._(wallet), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterOptionalNwcWallet.allocationSize(wallet) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterOptionalNwcWallet.write(
      wallet,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is NwcConnectBy && wallet == other.wallet;
  @override
  get hashCode => wallet.hashCode;
}

class PastedConnectBy extends ConnectBy {
  const PastedConnectBy();
  PastedConnectBy._();
  static LiftRetVal<PastedConnectBy> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(PastedConnectBy._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is PastedConnectBy;
  @override
  get hashCode => 0;
}

sealed class ConnectState {
  const ConnectState();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterConnectState {
  static ConnectState lift(RustBuffer buffer) {
    return FfiConverterConnectState.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<ConnectState> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = StartingConnectState.read(subview);
        return LiftRetVal<ConnectState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = OpenConnectState.read(subview);
        return LiftRetVal<ConnectState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = CompletingConnectState.read(subview);
        return LiftRetVal<ConnectState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 4:
        final lifted = ConnectedConnectState.read(subview);
        return LiftRetVal<ConnectState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 5:
        final lifted = RejectedConnectState.read(subview);
        return LiftRetVal<ConnectState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 6:
        final lifted = ExpiredConnectState.read(subview);
        return LiftRetVal<ConnectState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 7:
        final lifted = FailedConnectState.read(subview);
        return LiftRetVal<ConnectState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(ConnectState value) {
    return value.lower();
  }

  static int allocationSize(ConnectState value) {
    return value.allocationSize();
  }

  static int write(ConnectState value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class StartingConnectState extends ConnectState {
  const StartingConnectState();
  StartingConnectState._();
  static LiftRetVal<StartingConnectState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(StartingConnectState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is StartingConnectState;
  @override
  get hashCode => 0;
}

class OpenConnectState extends ConnectState {
  final Secret link;
  final int expiresAt;
  const OpenConnectState({required this.link, required this.expiresAt});
  OpenConnectState._(Secret this.link, int this.expiresAt);
  static LiftRetVal<OpenConnectState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final link_lifted = FfiConverterSecret.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final link = link_lifted.value;
    new_offset += link_lifted.bytesRead;
    final expiresAt_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final expiresAt = expiresAt_lifted.value;
    new_offset += expiresAt_lifted.bytesRead;
    return LiftRetVal(OpenConnectState._(link, expiresAt), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSecret.allocationSize(link) +
        FfiConverterUInt64.allocationSize(expiresAt) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSecret.write(
      link,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt64.write(
      expiresAt,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is OpenConnectState &&
          link == other.link &&
          expiresAt == other.expiresAt;
  @override
  get hashCode => (link, expiresAt).hashCode;
}

class CompletingConnectState extends ConnectState {
  const CompletingConnectState();
  CompletingConnectState._();
  static LiftRetVal<CompletingConnectState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(CompletingConnectState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is CompletingConnectState;
  @override
  get hashCode => 0;
}

class ConnectedConnectState extends ConnectState {
  const ConnectedConnectState();
  ConnectedConnectState._();
  static LiftRetVal<ConnectedConnectState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(ConnectedConnectState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 4);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is ConnectedConnectState;
  @override
  get hashCode => 0;
}

class RejectedConnectState extends ConnectState {
  final String? why;
  const RejectedConnectState({this.why});
  RejectedConnectState._(String? this.why);
  static LiftRetVal<RejectedConnectState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final why_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final why = why_lifted.value;
    new_offset += why_lifted.bytesRead;
    return LiftRetVal(RejectedConnectState._(why), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterOptionalString.allocationSize(why) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 5);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterOptionalString.write(
      why,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is RejectedConnectState && why == other.why;
  @override
  get hashCode => why.hashCode;
}

class ExpiredConnectState extends ConnectState {
  const ExpiredConnectState();
  ExpiredConnectState._();
  static LiftRetVal<ExpiredConnectState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(ExpiredConnectState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 6);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is ExpiredConnectState;
  @override
  get hashCode => 0;
}

class FailedConnectState extends ConnectState {
  final ErrorView error;
  const FailedConnectState({required this.error});
  FailedConnectState._(ErrorView this.error);
  static LiftRetVal<FailedConnectState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final error_lifted = FfiConverterErrorView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final error = error_lifted.value;
    new_offset += error_lifted.bytesRead;
    return LiftRetVal(FailedConnectState._(error), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterErrorView.allocationSize(error) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 7);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterErrorView.write(
      error,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is FailedConnectState && error == other.error;
  @override
  get hashCode => error.hashCode;
}

sealed class ConnectableView {
  const ConnectableView();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterConnectableView {
  static ConnectableView lift(RustBuffer buffer) {
    return FfiConverterConnectableView.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<ConnectableView> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = ReadyConnectableView.read(subview);
        return LiftRetVal<ConnectableView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = UnavailableConnectableView.read(subview);
        return LiftRetVal<ConnectableView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(ConnectableView value) {
    return value.lower();
  }

  static int allocationSize(ConnectableView value) {
    return value.allocationSize();
  }

  static int write(ConnectableView value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class ReadyConnectableView extends ConnectableView {
  final List<ConnectableProvider> providers;
  const ReadyConnectableView({required this.providers});
  ReadyConnectableView._(List<ConnectableProvider> this.providers);
  static LiftRetVal<ReadyConnectableView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final providers_lifted = FfiConverterSequenceConnectableProvider.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final providers = providers_lifted.value;
    new_offset += providers_lifted.bytesRead;
    return LiftRetVal(ReadyConnectableView._(providers), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSequenceConnectableProvider.allocationSize(providers) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSequenceConnectableProvider.write(
      providers,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ReadyConnectableView &&
          _uniffiDeepEquals(providers, other.providers);
  @override
  get hashCode => _uniffiDeepHash(providers).hashCode;
}

class UnavailableConnectableView extends ConnectableView {
  final String why;
  const UnavailableConnectableView({required this.why});
  UnavailableConnectableView._(String this.why);
  static LiftRetVal<UnavailableConnectableView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final why_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final why = why_lifted.value;
    new_offset += why_lifted.bytesRead;
    return LiftRetVal(UnavailableConnectableView._(why), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(why) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      why,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is UnavailableConnectableView && why == other.why;
  @override
  get hashCode => why.hashCode;
}

enum ConnectionProvider { google, microsoft, dropbox, unknown }

class FfiConverterConnectionProvider {
  static LiftRetVal<ConnectionProvider> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(ConnectionProvider.google, 4);
      case 2:
        return LiftRetVal(ConnectionProvider.microsoft, 4);
      case 3:
        return LiftRetVal(ConnectionProvider.dropbox, 4);
      case 4:
        return LiftRetVal(ConnectionProvider.unknown, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static ConnectionProvider lift(RustBuffer buffer) {
    return FfiConverterConnectionProvider.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(ConnectionProvider input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(ConnectionProvider _value) {
    return 4;
  }

  static int write(ConnectionProvider value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

sealed class ConnectionState {
  const ConnectionState();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterConnectionState {
  static ConnectionState lift(RustBuffer buffer) {
    return FfiConverterConnectionState.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<ConnectionState> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = ConnectedConnectionState.read(subview);
        return LiftRetVal<ConnectionState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = BrokenConnectionState.read(subview);
        return LiftRetVal<ConnectionState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = DisconnectedConnectionState.read(subview);
        return LiftRetVal<ConnectionState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 4:
        final lifted = UnknownConnectionState.read(subview);
        return LiftRetVal<ConnectionState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(ConnectionState value) {
    return value.lower();
  }

  static int allocationSize(ConnectionState value) {
    return value.allocationSize();
  }

  static int write(ConnectionState value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class ConnectedConnectionState extends ConnectionState {
  const ConnectedConnectionState();
  ConnectedConnectionState._();
  static LiftRetVal<ConnectedConnectionState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(ConnectedConnectionState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is ConnectedConnectionState;
  @override
  get hashCode => 0;
}

class BrokenConnectionState extends ConnectionState {
  final String why;
  const BrokenConnectionState({required this.why});
  BrokenConnectionState._(String this.why);
  static LiftRetVal<BrokenConnectionState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final why_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final why = why_lifted.value;
    new_offset += why_lifted.bytesRead;
    return LiftRetVal(BrokenConnectionState._(why), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(why) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      why,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is BrokenConnectionState && why == other.why;
  @override
  get hashCode => why.hashCode;
}

class DisconnectedConnectionState extends ConnectionState {
  final bool revoked;
  const DisconnectedConnectionState({required this.revoked});
  DisconnectedConnectionState._(bool this.revoked);
  static LiftRetVal<DisconnectedConnectionState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final revoked_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final revoked = revoked_lifted.value;
    new_offset += revoked_lifted.bytesRead;
    return LiftRetVal(DisconnectedConnectionState._(revoked), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterBool.allocationSize(revoked) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterBool.write(
      revoked,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is DisconnectedConnectionState && revoked == other.revoked;
  @override
  get hashCode => revoked.hashCode;
}

class UnknownConnectionState extends ConnectionState {
  const UnknownConnectionState();
  UnknownConnectionState._();
  static LiftRetVal<UnknownConnectionState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(UnknownConnectionState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 4);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is UnknownConnectionState;
  @override
  get hashCode => 0;
}

enum CreditKind {
  payment,
  topUp,
  adjustment,
  compute,
  models,
  webSearch,
  other,
}

class FfiConverterCreditKind {
  static LiftRetVal<CreditKind> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(CreditKind.payment, 4);
      case 2:
        return LiftRetVal(CreditKind.topUp, 4);
      case 3:
        return LiftRetVal(CreditKind.adjustment, 4);
      case 4:
        return LiftRetVal(CreditKind.compute, 4);
      case 5:
        return LiftRetVal(CreditKind.models, 4);
      case 6:
        return LiftRetVal(CreditKind.webSearch, 4);
      case 7:
        return LiftRetVal(CreditKind.other, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static CreditKind lift(RustBuffer buffer) {
    return FfiConverterCreditKind.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(CreditKind input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(CreditKind _value) {
    return 4;
  }

  static int write(CreditKind value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

sealed class DeletionState {
  const DeletionState();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterDeletionState {
  static DeletionState lift(RustBuffer buffer) {
    return FfiConverterDeletionState.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<DeletionState> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = AskedDeletionState.read(subview);
        return LiftRetVal<DeletionState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = WorkingDeletionState.read(subview);
        return LiftRetVal<DeletionState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = FailedDeletionState.read(subview);
        return LiftRetVal<DeletionState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(DeletionState value) {
    return value.lower();
  }

  static int allocationSize(DeletionState value) {
    return value.allocationSize();
  }

  static int write(DeletionState value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class AskedDeletionState extends DeletionState {
  const AskedDeletionState();
  AskedDeletionState._();
  static LiftRetVal<AskedDeletionState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(AskedDeletionState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is AskedDeletionState;
  @override
  get hashCode => 0;
}

class WorkingDeletionState extends DeletionState {
  const WorkingDeletionState();
  WorkingDeletionState._();
  static LiftRetVal<WorkingDeletionState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(WorkingDeletionState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is WorkingDeletionState;
  @override
  get hashCode => 0;
}

class FailedDeletionState extends DeletionState {
  final ErrorView error;
  const FailedDeletionState({required this.error});
  FailedDeletionState._(ErrorView this.error);
  static LiftRetVal<FailedDeletionState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final error_lifted = FfiConverterErrorView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final error = error_lifted.value;
    new_offset += error_lifted.bytesRead;
    return LiftRetVal(FailedDeletionState._(error), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterErrorView.allocationSize(error) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterErrorView.write(
      error,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is FailedDeletionState && error == other.error;
  @override
  get hashCode => error.hashCode;
}

sealed class DepositView {
  const DepositView();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterDepositView {
  static DepositView lift(RustBuffer buffer) {
    return FfiConverterDepositView.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<DepositView> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = NoCloudHomeDepositView.read(subview);
        return LiftRetVal<DepositView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = KeptDepositView.read(subview);
        return LiftRetVal<DepositView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = CheckingDepositView.read(subview);
        return LiftRetVal<DepositView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 4:
        final lifted = WorkingDepositView.read(subview);
        return LiftRetVal<DepositView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 5:
        final lifted = NotKeptDepositView.read(subview);
        return LiftRetVal<DepositView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(DepositView value) {
    return value.lower();
  }

  static int allocationSize(DepositView value) {
    return value.allocationSize();
  }

  static int write(DepositView value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class NoCloudHomeDepositView extends DepositView {
  const NoCloudHomeDepositView();
  NoCloudHomeDepositView._();
  static LiftRetVal<NoCloudHomeDepositView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(NoCloudHomeDepositView._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is NoCloudHomeDepositView;
  @override
  get hashCode => 0;
}

class KeptDepositView extends DepositView {
  final int expiresAt;
  const KeptDepositView({required this.expiresAt});
  KeptDepositView._(int this.expiresAt);
  static LiftRetVal<KeptDepositView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final expiresAt_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final expiresAt = expiresAt_lifted.value;
    new_offset += expiresAt_lifted.bytesRead;
    return LiftRetVal(KeptDepositView._(expiresAt), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterUInt64.allocationSize(expiresAt) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterUInt64.write(
      expiresAt,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is KeptDepositView && expiresAt == other.expiresAt;
  @override
  get hashCode => expiresAt.hashCode;
}

class CheckingDepositView extends DepositView {
  const CheckingDepositView();
  CheckingDepositView._();
  static LiftRetVal<CheckingDepositView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(CheckingDepositView._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is CheckingDepositView;
  @override
  get hashCode => 0;
}

class WorkingDepositView extends DepositView {
  const WorkingDepositView();
  WorkingDepositView._();
  static LiftRetVal<WorkingDepositView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(WorkingDepositView._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 4);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is WorkingDepositView;
  @override
  get hashCode => 0;
}

class NotKeptDepositView extends DepositView {
  final NotKeptReason reason;
  const NotKeptDepositView({required this.reason});
  NotKeptDepositView._(NotKeptReason this.reason);
  static LiftRetVal<NotKeptDepositView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final reason_lifted = FfiConverterNotKeptReason.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final reason = reason_lifted.value;
    new_offset += reason_lifted.bytesRead;
    return LiftRetVal(NotKeptDepositView._(reason), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterNotKeptReason.allocationSize(reason) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 5);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterNotKeptReason.write(
      reason,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is NotKeptDepositView && reason == other.reason;
  @override
  get hashCode => reason.hashCode;
}

sealed class DrawnFrom {
  const DrawnFrom();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterDrawnFrom {
  static DrawnFrom lift(RustBuffer buffer) {
    return FfiConverterDrawnFrom.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<DrawnFrom> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = AllowanceDrawnFrom.read(subview);
        return LiftRetVal<DrawnFrom>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = CreditsDrawnFrom.read(subview);
        return LiftRetVal<DrawnFrom>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = BothDrawnFrom.read(subview);
        return LiftRetVal<DrawnFrom>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(DrawnFrom value) {
    return value.lower();
  }

  static int allocationSize(DrawnFrom value) {
    return value.allocationSize();
  }

  static int write(DrawnFrom value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class AllowanceDrawnFrom extends DrawnFrom {
  const AllowanceDrawnFrom();
  AllowanceDrawnFrom._();
  static LiftRetVal<AllowanceDrawnFrom> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(AllowanceDrawnFrom._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is AllowanceDrawnFrom;
  @override
  get hashCode => 0;
}

class CreditsDrawnFrom extends DrawnFrom {
  const CreditsDrawnFrom();
  CreditsDrawnFrom._();
  static LiftRetVal<CreditsDrawnFrom> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(CreditsDrawnFrom._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is CreditsDrawnFrom;
  @override
  get hashCode => 0;
}

class BothDrawnFrom extends DrawnFrom {
  final String credits;
  const BothDrawnFrom({required this.credits});
  BothDrawnFrom._(String this.credits);
  static LiftRetVal<BothDrawnFrom> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final credits_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final credits = credits_lifted.value;
    new_offset += credits_lifted.bytesRead;
    return LiftRetVal(BothDrawnFrom._(credits), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(credits) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      credits,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is BothDrawnFrom && credits == other.credits;
  @override
  get hashCode => credits.hashCode;
}

sealed class EmailChange {
  const EmailChange();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterEmailChange {
  static EmailChange lift(RustBuffer buffer) {
    return FfiConverterEmailChange.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<EmailChange> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = SendingEmailChange.read(subview);
        return LiftRetVal<EmailChange>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = AwaitingCodeEmailChange.read(subview);
        return LiftRetVal<EmailChange>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = ConfirmingEmailChange.read(subview);
        return LiftRetVal<EmailChange>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 4:
        final lifted = RemovingEmailChange.read(subview);
        return LiftRetVal<EmailChange>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 5:
        final lifted = RefusedEmailChange.read(subview);
        return LiftRetVal<EmailChange>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(EmailChange value) {
    return value.lower();
  }

  static int allocationSize(EmailChange value) {
    return value.allocationSize();
  }

  static int write(EmailChange value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class SendingEmailChange extends EmailChange {
  const SendingEmailChange();
  SendingEmailChange._();
  static LiftRetVal<SendingEmailChange> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(SendingEmailChange._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is SendingEmailChange;
  @override
  get hashCode => 0;
}

class AwaitingCodeEmailChange extends EmailChange {
  final String email;
  final bool mailKept;
  final ErrorView? error;
  const AwaitingCodeEmailChange({
    required this.email,
    required this.mailKept,
    this.error,
  });
  AwaitingCodeEmailChange._(
    String this.email,
    bool this.mailKept,
    ErrorView? this.error,
  );
  static LiftRetVal<AwaitingCodeEmailChange> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final email_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final email = email_lifted.value;
    new_offset += email_lifted.bytesRead;
    final mailKept_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final mailKept = mailKept_lifted.value;
    new_offset += mailKept_lifted.bytesRead;
    final error_lifted = FfiConverterOptionalErrorView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final error = error_lifted.value;
    new_offset += error_lifted.bytesRead;
    return LiftRetVal(
      AwaitingCodeEmailChange._(email, mailKept, error),
      new_offset,
    );
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(email) +
        FfiConverterBool.allocationSize(mailKept) +
        FfiConverterOptionalErrorView.allocationSize(error) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      email,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      mailKept,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalErrorView.write(
      error,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is AwaitingCodeEmailChange &&
          email == other.email &&
          mailKept == other.mailKept &&
          error == other.error;
  @override
  get hashCode => (email, mailKept, error).hashCode;
}

class ConfirmingEmailChange extends EmailChange {
  const ConfirmingEmailChange();
  ConfirmingEmailChange._();
  static LiftRetVal<ConfirmingEmailChange> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(ConfirmingEmailChange._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is ConfirmingEmailChange;
  @override
  get hashCode => 0;
}

class RemovingEmailChange extends EmailChange {
  const RemovingEmailChange();
  RemovingEmailChange._();
  static LiftRetVal<RemovingEmailChange> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(RemovingEmailChange._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 4);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is RemovingEmailChange;
  @override
  get hashCode => 0;
}

class RefusedEmailChange extends EmailChange {
  final ErrorView error;
  const RefusedEmailChange({required this.error});
  RefusedEmailChange._(ErrorView this.error);
  static LiftRetVal<RefusedEmailChange> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final error_lifted = FfiConverterErrorView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final error = error_lifted.value;
    new_offset += error_lifted.bytesRead;
    return LiftRetVal(RefusedEmailChange._(error), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterErrorView.allocationSize(error) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 5);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterErrorView.write(
      error,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is RefusedEmailChange && error == other.error;
  @override
  get hashCode => error.hashCode;
}

enum ErrorKind {
  password,
  accountNumber,
  recoveryCode,
  badLogin,
  badCode,
  email,
  rateLimited,
  invite,
  noCredit,
  accountDeleted,
  accountReset,
  passwordChanged,
  linkGone,
  nothingToResume,
  signupOpen,
  tooLarge,
  storageFull,
  network,
  other,
}

class FfiConverterErrorKind {
  static LiftRetVal<ErrorKind> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(ErrorKind.password, 4);
      case 2:
        return LiftRetVal(ErrorKind.accountNumber, 4);
      case 3:
        return LiftRetVal(ErrorKind.recoveryCode, 4);
      case 4:
        return LiftRetVal(ErrorKind.badLogin, 4);
      case 5:
        return LiftRetVal(ErrorKind.badCode, 4);
      case 6:
        return LiftRetVal(ErrorKind.email, 4);
      case 7:
        return LiftRetVal(ErrorKind.rateLimited, 4);
      case 8:
        return LiftRetVal(ErrorKind.invite, 4);
      case 9:
        return LiftRetVal(ErrorKind.noCredit, 4);
      case 10:
        return LiftRetVal(ErrorKind.accountDeleted, 4);
      case 11:
        return LiftRetVal(ErrorKind.accountReset, 4);
      case 12:
        return LiftRetVal(ErrorKind.passwordChanged, 4);
      case 13:
        return LiftRetVal(ErrorKind.linkGone, 4);
      case 14:
        return LiftRetVal(ErrorKind.nothingToResume, 4);
      case 15:
        return LiftRetVal(ErrorKind.signupOpen, 4);
      case 16:
        return LiftRetVal(ErrorKind.tooLarge, 4);
      case 17:
        return LiftRetVal(ErrorKind.storageFull, 4);
      case 18:
        return LiftRetVal(ErrorKind.network, 4);
      case 19:
        return LiftRetVal(ErrorKind.other, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static ErrorKind lift(RustBuffer buffer) {
    return FfiConverterErrorKind.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(ErrorKind input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(ErrorKind _value) {
    return 4;
  }

  static int write(ErrorKind value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

sealed class FolderRequestState {
  const FolderRequestState();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterFolderRequestState {
  static FolderRequestState lift(RustBuffer buffer) {
    return FfiConverterFolderRequestState.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<FolderRequestState> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = AskedFolderRequestState.read(subview);
        return LiftRetVal<FolderRequestState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = AnsweringFolderRequestState.read(subview);
        return LiftRetVal<FolderRequestState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = SharedFolderRequestState.read(subview);
        return LiftRetVal<FolderRequestState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 4:
        final lifted = NotSharedFolderRequestState.read(subview);
        return LiftRetVal<FolderRequestState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 5:
        final lifted = NotNowFolderRequestState.read(subview);
        return LiftRetVal<FolderRequestState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(FolderRequestState value) {
    return value.lower();
  }

  static int allocationSize(FolderRequestState value) {
    return value.allocationSize();
  }

  static int write(FolderRequestState value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class AskedFolderRequestState extends FolderRequestState {
  const AskedFolderRequestState();
  AskedFolderRequestState._();
  static LiftRetVal<AskedFolderRequestState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(AskedFolderRequestState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is AskedFolderRequestState;
  @override
  get hashCode => 0;
}

class AnsweringFolderRequestState extends FolderRequestState {
  final bool allow;
  const AnsweringFolderRequestState({required this.allow});
  AnsweringFolderRequestState._(bool this.allow);
  static LiftRetVal<AnsweringFolderRequestState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final allow_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final allow = allow_lifted.value;
    new_offset += allow_lifted.bytesRead;
    return LiftRetVal(AnsweringFolderRequestState._(allow), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterBool.allocationSize(allow) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterBool.write(
      allow,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is AnsweringFolderRequestState && allow == other.allow;
  @override
  get hashCode => allow.hashCode;
}

class SharedFolderRequestState extends FolderRequestState {
  const SharedFolderRequestState();
  SharedFolderRequestState._();
  static LiftRetVal<SharedFolderRequestState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(SharedFolderRequestState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is SharedFolderRequestState;
  @override
  get hashCode => 0;
}

class NotSharedFolderRequestState extends FolderRequestState {
  const NotSharedFolderRequestState();
  NotSharedFolderRequestState._();
  static LiftRetVal<NotSharedFolderRequestState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(NotSharedFolderRequestState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 4);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is NotSharedFolderRequestState;
  @override
  get hashCode => 0;
}

class NotNowFolderRequestState extends FolderRequestState {
  const NotNowFolderRequestState();
  NotNowFolderRequestState._();
  static LiftRetVal<NotNowFolderRequestState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(NotNowFolderRequestState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 5);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is NotNowFolderRequestState;
  @override
  get hashCode => 0;
}

enum Grant { mail, calendar, files }

class FfiConverterGrant {
  static LiftRetVal<Grant> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(Grant.mail, 4);
      case 2:
        return LiftRetVal(Grant.calendar, 4);
      case 3:
        return LiftRetVal(Grant.files, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static Grant lift(RustBuffer buffer) {
    return FfiConverterGrant.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(Grant input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(Grant _value) {
    return 4;
  }

  static int write(Grant value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

enum HomeKind { cloud, machine }

class FfiConverterHomeKind {
  static LiftRetVal<HomeKind> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(HomeKind.cloud, 4);
      case 2:
        return LiftRetVal(HomeKind.machine, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static HomeKind lift(RustBuffer buffer) {
    return FfiConverterHomeKind.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(HomeKind input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(HomeKind _value) {
    return 4;
  }

  static int write(HomeKind value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

sealed class HomeState {
  const HomeState();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterHomeState {
  static HomeState lift(RustBuffer buffer) {
    return FfiConverterHomeState.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<HomeState> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = AsleepHomeState.read(subview);
        return LiftRetVal<HomeState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = NoComputerHomeState.read(subview);
        return LiftRetVal<HomeState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = WakingHomeState.read(subview);
        return LiftRetVal<HomeState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 4:
        final lifted = OfflineHomeState.read(subview);
        return LiftRetVal<HomeState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 5:
        final lifted = ConnectingHomeState.read(subview);
        return LiftRetVal<HomeState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 6:
        final lifted = UnreachableHomeState.read(subview);
        return LiftRetVal<HomeState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 7:
        final lifted = UnpairedHomeState.read(subview);
        return LiftRetVal<HomeState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 8:
        final lifted = OnlineHomeState.read(subview);
        return LiftRetVal<HomeState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 9:
        final lifted = HaltedHomeState.read(subview);
        return LiftRetVal<HomeState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 10:
        final lifted = FailedHomeState.read(subview);
        return LiftRetVal<HomeState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(HomeState value) {
    return value.lower();
  }

  static int allocationSize(HomeState value) {
    return value.allocationSize();
  }

  static int write(HomeState value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class AsleepHomeState extends HomeState {
  const AsleepHomeState();
  AsleepHomeState._();
  static LiftRetVal<AsleepHomeState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(AsleepHomeState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is AsleepHomeState;
  @override
  get hashCode => 0;
}

class NoComputerHomeState extends HomeState {
  final int deletedAt;
  final NextComputer next;
  const NoComputerHomeState({required this.deletedAt, required this.next});
  NoComputerHomeState._(int this.deletedAt, NextComputer this.next);
  static LiftRetVal<NoComputerHomeState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final deletedAt_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final deletedAt = deletedAt_lifted.value;
    new_offset += deletedAt_lifted.bytesRead;
    final next_int = buf.buffer.asByteData(new_offset).getInt32(0);
    final next = FfiConverterNextComputer.lift(
      toRustBuffer(createUint8ListFromInt(next_int)),
    );
    new_offset += 4;
    return LiftRetVal(NoComputerHomeState._(deletedAt, next), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterUInt64.allocationSize(deletedAt) + 4 + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterUInt64.write(
      deletedAt,
      Uint8List.view(buf.buffer, new_offset),
    );
    final next_buffer = FfiConverterNextComputer.lower(next);
    final next_int = next_buffer.asUint8List().buffer.asByteData().getInt32(0);
    buf.buffer.asByteData(new_offset).setInt32(0, next_int);
    new_offset += 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is NoComputerHomeState &&
          deletedAt == other.deletedAt &&
          next == other.next;
  @override
  get hashCode => (deletedAt, next).hashCode;
}

class WakingHomeState extends HomeState {
  final WakeStep step;
  const WakingHomeState({required this.step});
  WakingHomeState._(WakeStep this.step);
  static LiftRetVal<WakingHomeState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final step_int = buf.buffer.asByteData(new_offset).getInt32(0);
    final step = FfiConverterWakeStep.lift(
      toRustBuffer(createUint8ListFromInt(step_int)),
    );
    new_offset += 4;
    return LiftRetVal(WakingHomeState._(step), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4 + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    final step_buffer = FfiConverterWakeStep.lower(step);
    final step_int = step_buffer.asUint8List().buffer.asByteData().getInt32(0);
    buf.buffer.asByteData(new_offset).setInt32(0, step_int);
    new_offset += 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is WakingHomeState && step == other.step;
  @override
  get hashCode => step.hashCode;
}

class OfflineHomeState extends HomeState {
  const OfflineHomeState();
  OfflineHomeState._();
  static LiftRetVal<OfflineHomeState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(OfflineHomeState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 4);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is OfflineHomeState;
  @override
  get hashCode => 0;
}

class ConnectingHomeState extends HomeState {
  const ConnectingHomeState();
  ConnectingHomeState._();
  static LiftRetVal<ConnectingHomeState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(ConnectingHomeState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 5);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is ConnectingHomeState;
  @override
  get hashCode => 0;
}

class UnreachableHomeState extends HomeState {
  final ErrorView error;
  const UnreachableHomeState({required this.error});
  UnreachableHomeState._(ErrorView this.error);
  static LiftRetVal<UnreachableHomeState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final error_lifted = FfiConverterErrorView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final error = error_lifted.value;
    new_offset += error_lifted.bytesRead;
    return LiftRetVal(UnreachableHomeState._(error), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterErrorView.allocationSize(error) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 6);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterErrorView.write(
      error,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is UnreachableHomeState && error == other.error;
  @override
  get hashCode => error.hashCode;
}

class UnpairedHomeState extends HomeState {
  final PairingState pairing;
  const UnpairedHomeState({required this.pairing});
  UnpairedHomeState._(PairingState this.pairing);
  static LiftRetVal<UnpairedHomeState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final pairing_lifted = FfiConverterPairingState.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final pairing = pairing_lifted.value;
    new_offset += pairing_lifted.bytesRead;
    return LiftRetVal(UnpairedHomeState._(pairing), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterPairingState.allocationSize(pairing) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 7);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterPairingState.write(
      pairing,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is UnpairedHomeState && pairing == other.pairing;
  @override
  get hashCode => pairing.hashCode;
}

class OnlineHomeState extends HomeState {
  final ComputerView computer;
  const OnlineHomeState({required this.computer});
  OnlineHomeState._(ComputerView this.computer);
  static LiftRetVal<OnlineHomeState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final computer_int = buf.buffer.asByteData(new_offset).getInt32(0);
    final computer = FfiConverterComputerView.lift(
      toRustBuffer(createUint8ListFromInt(computer_int)),
    );
    new_offset += 4;
    return LiftRetVal(OnlineHomeState._(computer), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4 + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 8);
    int new_offset = buf.offsetInBytes + 4;
    final computer_buffer = FfiConverterComputerView.lower(computer);
    final computer_int = computer_buffer
        .asUint8List()
        .buffer
        .asByteData()
        .getInt32(0);
    buf.buffer.asByteData(new_offset).setInt32(0, computer_int);
    new_offset += 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is OnlineHomeState && computer == other.computer;
  @override
  get hashCode => computer.hashCode;
}

class HaltedHomeState extends HomeState {
  final HaltView halt;
  const HaltedHomeState({required this.halt});
  HaltedHomeState._(HaltView this.halt);
  static LiftRetVal<HaltedHomeState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final halt_lifted = FfiConverterHaltView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final halt = halt_lifted.value;
    new_offset += halt_lifted.bytesRead;
    return LiftRetVal(HaltedHomeState._(halt), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterHaltView.allocationSize(halt) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 9);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterHaltView.write(
      halt,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is HaltedHomeState && halt == other.halt;
  @override
  get hashCode => halt.hashCode;
}

class FailedHomeState extends HomeState {
  final ErrorView error;
  const FailedHomeState({required this.error});
  FailedHomeState._(ErrorView this.error);
  static LiftRetVal<FailedHomeState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final error_lifted = FfiConverterErrorView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final error = error_lifted.value;
    new_offset += error_lifted.bytesRead;
    return LiftRetVal(FailedHomeState._(error), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterErrorView.allocationSize(error) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 10);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterErrorView.write(
      error,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is FailedHomeState && error == other.error;
  @override
  get hashCode => error.hashCode;
}

sealed class MissedView {
  const MissedView();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterMissedView {
  static MissedView lift(RustBuffer buffer) {
    return FfiConverterMissedView.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<MissedView> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = WontRunMissedView.read(subview);
        return LiftRetVal<MissedView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(MissedView value) {
    return value.lower();
  }

  static int allocationSize(MissedView value) {
    return value.allocationSize();
  }

  static int write(MissedView value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class WontRunMissedView extends MissedView {
  final int at;
  const WontRunMissedView({required this.at});
  WontRunMissedView._(int this.at);
  static LiftRetVal<WontRunMissedView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final at_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final at = at_lifted.value;
    new_offset += at_lifted.bytesRead;
    return LiftRetVal(WontRunMissedView._(at), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterUInt64.allocationSize(at) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterUInt64.write(
      at,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is WontRunMissedView && at == other.at;
  @override
  get hashCode => at.hashCode;
}

enum NextComputer { withPlan, whenUsed }

class FfiConverterNextComputer {
  static LiftRetVal<NextComputer> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(NextComputer.withPlan, 4);
      case 2:
        return LiftRetVal(NextComputer.whenUsed, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static NextComputer lift(RustBuffer buffer) {
    return FfiConverterNextComputer.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(NextComputer input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(NextComputer _value) {
    return 4;
  }

  static int write(NextComputer value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

sealed class NotKeptReason {
  const NotKeptReason();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterNotKeptReason {
  static NotKeptReason lift(RustBuffer buffer) {
    return FfiConverterNotKeptReason.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<NotKeptReason> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = NeverOpenedNotKeptReason.read(subview);
        return LiftRetVal<NotKeptReason>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = FailedNotKeptReason.read(subview);
        return LiftRetVal<NotKeptReason>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = WaitingNotKeptReason.read(subview);
        return LiftRetVal<NotKeptReason>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(NotKeptReason value) {
    return value.lower();
  }

  static int allocationSize(NotKeptReason value) {
    return value.allocationSize();
  }

  static int write(NotKeptReason value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class NeverOpenedNotKeptReason extends NotKeptReason {
  const NeverOpenedNotKeptReason();
  NeverOpenedNotKeptReason._();
  static LiftRetVal<NeverOpenedNotKeptReason> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(NeverOpenedNotKeptReason._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is NeverOpenedNotKeptReason;
  @override
  get hashCode => 0;
}

class FailedNotKeptReason extends NotKeptReason {
  final ErrorView error;
  const FailedNotKeptReason({required this.error});
  FailedNotKeptReason._(ErrorView this.error);
  static LiftRetVal<FailedNotKeptReason> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final error_lifted = FfiConverterErrorView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final error = error_lifted.value;
    new_offset += error_lifted.bytesRead;
    return LiftRetVal(FailedNotKeptReason._(error), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterErrorView.allocationSize(error) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterErrorView.write(
      error,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is FailedNotKeptReason && error == other.error;
  @override
  get hashCode => error.hashCode;
}

class WaitingNotKeptReason extends NotKeptReason {
  const WaitingNotKeptReason();
  WaitingNotKeptReason._();
  static LiftRetVal<WaitingNotKeptReason> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(WaitingNotKeptReason._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is WaitingNotKeptReason;
  @override
  get hashCode => 0;
}

enum NwcWallet { alby, albyGo, coinos, other, primal, zeus }

class FfiConverterNwcWallet {
  static LiftRetVal<NwcWallet> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(NwcWallet.alby, 4);
      case 2:
        return LiftRetVal(NwcWallet.albyGo, 4);
      case 3:
        return LiftRetVal(NwcWallet.coinos, 4);
      case 4:
        return LiftRetVal(NwcWallet.other, 4);
      case 5:
        return LiftRetVal(NwcWallet.primal, 4);
      case 6:
        return LiftRetVal(NwcWallet.zeus, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static NwcWallet lift(RustBuffer buffer) {
    return FfiConverterNwcWallet.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(NwcWallet input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(NwcWallet _value) {
    return 4;
  }

  static int write(NwcWallet value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

sealed class OfferState {
  const OfferState();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterOfferState {
  static OfferState lift(RustBuffer buffer) {
    return FfiConverterOfferState.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<OfferState> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = WaitingOfferState.read(subview);
        return LiftRetVal<OfferState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = ConnectedOfferState.read(subview);
        return LiftRetVal<OfferState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = DeclinedOfferState.read(subview);
        return LiftRetVal<OfferState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 4:
        final lifted = MovedOnOfferState.read(subview);
        return LiftRetVal<OfferState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(OfferState value) {
    return value.lower();
  }

  static int allocationSize(OfferState value) {
    return value.allocationSize();
  }

  static int write(OfferState value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class WaitingOfferState extends OfferState {
  const WaitingOfferState();
  WaitingOfferState._();
  static LiftRetVal<WaitingOfferState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(WaitingOfferState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is WaitingOfferState;
  @override
  get hashCode => 0;
}

class ConnectedOfferState extends OfferState {
  final String address;
  const ConnectedOfferState({required this.address});
  ConnectedOfferState._(String this.address);
  static LiftRetVal<ConnectedOfferState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final address_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final address = address_lifted.value;
    new_offset += address_lifted.bytesRead;
    return LiftRetVal(ConnectedOfferState._(address), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(address) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      address,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ConnectedOfferState && address == other.address;
  @override
  get hashCode => address.hashCode;
}

class DeclinedOfferState extends OfferState {
  const DeclinedOfferState();
  DeclinedOfferState._();
  static LiftRetVal<DeclinedOfferState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(DeclinedOfferState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is DeclinedOfferState;
  @override
  get hashCode => 0;
}

class MovedOnOfferState extends OfferState {
  const MovedOnOfferState();
  MovedOnOfferState._();
  static LiftRetVal<MovedOnOfferState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(MovedOnOfferState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 4);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is MovedOnOfferState;
  @override
  get hashCode => 0;
}

enum OrderStage {
  ordered,
  shipped,
  outForDelivery,
  delivered,
  delayed,
  cancelled,
}

class FfiConverterOrderStage {
  static LiftRetVal<OrderStage> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(OrderStage.ordered, 4);
      case 2:
        return LiftRetVal(OrderStage.shipped, 4);
      case 3:
        return LiftRetVal(OrderStage.outForDelivery, 4);
      case 4:
        return LiftRetVal(OrderStage.delivered, 4);
      case 5:
        return LiftRetVal(OrderStage.delayed, 4);
      case 6:
        return LiftRetVal(OrderStage.cancelled, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static OrderStage lift(RustBuffer buffer) {
    return FfiConverterOrderStage.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(OrderStage input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(OrderStage _value) {
    return 4;
  }

  static int write(OrderStage value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

sealed class OutputPart {
  const OutputPart();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterOutputPart {
  static OutputPart lift(RustBuffer buffer) {
    return FfiConverterOutputPart.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<OutputPart> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = TextOutputPart.read(subview);
        return LiftRetVal<OutputPart>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = FileOutputPart.read(subview);
        return LiftRetVal<OutputPart>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(OutputPart value) {
    return value.lower();
  }

  static int allocationSize(OutputPart value) {
    return value.allocationSize();
  }

  static int write(OutputPart value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class TextOutputPart extends OutputPart {
  final String text;
  const TextOutputPart({required this.text});
  TextOutputPart._(String this.text);
  static LiftRetVal<TextOutputPart> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final text_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final text = text_lifted.value;
    new_offset += text_lifted.bytesRead;
    return LiftRetVal(TextOutputPart._(text), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(text) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      text,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is TextOutputPart && text == other.text;
  @override
  get hashCode => text.hashCode;
}

class FileOutputPart extends OutputPart {
  final AttachmentView file;
  const FileOutputPart({required this.file});
  FileOutputPart._(AttachmentView this.file);
  static LiftRetVal<FileOutputPart> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final file_lifted = FfiConverterAttachmentView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final file = file_lifted.value;
    new_offset += file_lifted.bytesRead;
    return LiftRetVal(FileOutputPart._(file), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterAttachmentView.allocationSize(file) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterAttachmentView.write(
      file,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is FileOutputPart && file == other.file;
  @override
  get hashCode => file.hashCode;
}

sealed class PairingState {
  const PairingState();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterPairingState {
  static PairingState lift(RustBuffer buffer) {
    return FfiConverterPairingState.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<PairingState> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = NeedsCodePairingState.read(subview);
        return LiftRetVal<PairingState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = CheckingPairingState.read(subview);
        return LiftRetVal<PairingState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(PairingState value) {
    return value.lower();
  }

  static int allocationSize(PairingState value) {
    return value.allocationSize();
  }

  static int write(PairingState value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class NeedsCodePairingState extends PairingState {
  final ErrorView? error;
  const NeedsCodePairingState({this.error});
  NeedsCodePairingState._(ErrorView? this.error);
  static LiftRetVal<NeedsCodePairingState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final error_lifted = FfiConverterOptionalErrorView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final error = error_lifted.value;
    new_offset += error_lifted.bytesRead;
    return LiftRetVal(NeedsCodePairingState._(error), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterOptionalErrorView.allocationSize(error) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterOptionalErrorView.write(
      error,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is NeedsCodePairingState && error == other.error;
  @override
  get hashCode => error.hashCode;
}

class CheckingPairingState extends PairingState {
  const CheckingPairingState();
  CheckingPairingState._();
  static LiftRetVal<CheckingPairingState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(CheckingPairingState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is CheckingPairingState;
  @override
  get hashCode => 0;
}

enum PayMethod { card, comp, dev, invoice, wallet, other }

class FfiConverterPayMethod {
  static LiftRetVal<PayMethod> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(PayMethod.card, 4);
      case 2:
        return LiftRetVal(PayMethod.comp, 4);
      case 3:
        return LiftRetVal(PayMethod.dev, 4);
      case 4:
        return LiftRetVal(PayMethod.invoice, 4);
      case 5:
        return LiftRetVal(PayMethod.wallet, 4);
      case 6:
        return LiftRetVal(PayMethod.other, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static PayMethod lift(RustBuffer buffer) {
    return FfiConverterPayMethod.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(PayMethod input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(PayMethod _value) {
    return 4;
  }

  static int write(PayMethod value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

enum PaymentPurpose { plan, topUp }

class FfiConverterPaymentPurpose {
  static LiftRetVal<PaymentPurpose> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(PaymentPurpose.plan, 4);
      case 2:
        return LiftRetVal(PaymentPurpose.topUp, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static PaymentPurpose lift(RustBuffer buffer) {
    return FfiConverterPaymentPurpose.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(PaymentPurpose input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(PaymentPurpose _value) {
    return 4;
  }

  static int write(PaymentPurpose value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

sealed class PaymentState {
  const PaymentState();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterPaymentState {
  static PaymentState lift(RustBuffer buffer) {
    return FfiConverterPaymentState.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<PaymentState> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = StartingPaymentState.read(subview);
        return LiftRetVal<PaymentState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = ReadyPaymentState.read(subview);
        return LiftRetVal<PaymentState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = ChargingPaymentState.read(subview);
        return LiftRetVal<PaymentState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 4:
        final lifted = InvoicePaymentState.read(subview);
        return LiftRetVal<PaymentState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 5:
        final lifted = UnconfirmedPaymentState.read(subview);
        return LiftRetVal<PaymentState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 6:
        final lifted = PaidPaymentState.read(subview);
        return LiftRetVal<PaymentState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 7:
        final lifted = FailedPaymentState.read(subview);
        return LiftRetVal<PaymentState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 8:
        final lifted = ExpiredPaymentState.read(subview);
        return LiftRetVal<PaymentState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(PaymentState value) {
    return value.lower();
  }

  static int allocationSize(PaymentState value) {
    return value.allocationSize();
  }

  static int write(PaymentState value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class StartingPaymentState extends PaymentState {
  const StartingPaymentState();
  StartingPaymentState._();
  static LiftRetVal<StartingPaymentState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(StartingPaymentState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is StartingPaymentState;
  @override
  get hashCode => 0;
}

class ReadyPaymentState extends PaymentState {
  final String url;
  final int expiresAt;
  const ReadyPaymentState({required this.url, required this.expiresAt});
  ReadyPaymentState._(String this.url, int this.expiresAt);
  static LiftRetVal<ReadyPaymentState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final url_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final url = url_lifted.value;
    new_offset += url_lifted.bytesRead;
    final expiresAt_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final expiresAt = expiresAt_lifted.value;
    new_offset += expiresAt_lifted.bytesRead;
    return LiftRetVal(ReadyPaymentState._(url, expiresAt), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(url) +
        FfiConverterUInt64.allocationSize(expiresAt) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      url,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt64.write(
      expiresAt,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ReadyPaymentState &&
          url == other.url &&
          expiresAt == other.expiresAt;
  @override
  get hashCode => (url, expiresAt).hashCode;
}

class ChargingPaymentState extends PaymentState {
  const ChargingPaymentState();
  ChargingPaymentState._();
  static LiftRetVal<ChargingPaymentState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(ChargingPaymentState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is ChargingPaymentState;
  @override
  get hashCode => 0;
}

class InvoicePaymentState extends PaymentState {
  final String invoice;
  final int sats;
  final int expiresAt;
  const InvoicePaymentState({
    required this.invoice,
    required this.sats,
    required this.expiresAt,
  });
  InvoicePaymentState._(String this.invoice, int this.sats, int this.expiresAt);
  static LiftRetVal<InvoicePaymentState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final invoice_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final invoice = invoice_lifted.value;
    new_offset += invoice_lifted.bytesRead;
    final sats_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final sats = sats_lifted.value;
    new_offset += sats_lifted.bytesRead;
    final expiresAt_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final expiresAt = expiresAt_lifted.value;
    new_offset += expiresAt_lifted.bytesRead;
    return LiftRetVal(
      InvoicePaymentState._(invoice, sats, expiresAt),
      new_offset,
    );
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(invoice) +
        FfiConverterUInt64.allocationSize(sats) +
        FfiConverterUInt64.allocationSize(expiresAt) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 4);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      invoice,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt64.write(
      sats,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt64.write(
      expiresAt,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is InvoicePaymentState &&
          invoice == other.invoice &&
          sats == other.sats &&
          expiresAt == other.expiresAt;
  @override
  get hashCode => (invoice, sats, expiresAt).hashCode;
}

class UnconfirmedPaymentState extends PaymentState {
  final bool cantCheck;
  const UnconfirmedPaymentState({required this.cantCheck});
  UnconfirmedPaymentState._(bool this.cantCheck);
  static LiftRetVal<UnconfirmedPaymentState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final cantCheck_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final cantCheck = cantCheck_lifted.value;
    new_offset += cantCheck_lifted.bytesRead;
    return LiftRetVal(UnconfirmedPaymentState._(cantCheck), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterBool.allocationSize(cantCheck) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 5);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterBool.write(
      cantCheck,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is UnconfirmedPaymentState && cantCheck == other.cantCheck;
  @override
  get hashCode => cantCheck.hashCode;
}

class PaidPaymentState extends PaymentState {
  final int? paidUntil;
  const PaidPaymentState({this.paidUntil});
  PaidPaymentState._(int? this.paidUntil);
  static LiftRetVal<PaidPaymentState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final paidUntil_lifted = FfiConverterOptionalUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final paidUntil = paidUntil_lifted.value;
    new_offset += paidUntil_lifted.bytesRead;
    return LiftRetVal(PaidPaymentState._(paidUntil), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterOptionalUInt64.allocationSize(paidUntil) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 6);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterOptionalUInt64.write(
      paidUntil,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is PaidPaymentState && paidUntil == other.paidUntil;
  @override
  get hashCode => paidUntil.hashCode;
}

class FailedPaymentState extends PaymentState {
  final ErrorView error;
  const FailedPaymentState({required this.error});
  FailedPaymentState._(ErrorView this.error);
  static LiftRetVal<FailedPaymentState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final error_lifted = FfiConverterErrorView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final error = error_lifted.value;
    new_offset += error_lifted.bytesRead;
    return LiftRetVal(FailedPaymentState._(error), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterErrorView.allocationSize(error) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 7);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterErrorView.write(
      error,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is FailedPaymentState && error == other.error;
  @override
  get hashCode => error.hashCode;
}

class ExpiredPaymentState extends PaymentState {
  const ExpiredPaymentState();
  ExpiredPaymentState._();
  static LiftRetVal<ExpiredPaymentState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(ExpiredPaymentState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 8);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is ExpiredPaymentState;
  @override
  get hashCode => 0;
}

enum PlanAction { start, comeBack, addCard, manage }

class FfiConverterPlanAction {
  static LiftRetVal<PlanAction> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(PlanAction.start, 4);
      case 2:
        return LiftRetVal(PlanAction.comeBack, 4);
      case 3:
        return LiftRetVal(PlanAction.addCard, 4);
      case 4:
        return LiftRetVal(PlanAction.manage, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static PlanAction lift(RustBuffer buffer) {
    return FfiConverterPlanAction.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(PlanAction input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(PlanAction _value) {
    return 4;
  }

  static int write(PlanAction value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

enum PlanRenewal { renews, ends }

class FfiConverterPlanRenewal {
  static LiftRetVal<PlanRenewal> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(PlanRenewal.renews, 4);
      case 2:
        return LiftRetVal(PlanRenewal.ends, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static PlanRenewal lift(RustBuffer buffer) {
    return FfiConverterPlanRenewal.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(PlanRenewal input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(PlanRenewal _value) {
    return 4;
  }

  static int write(PlanRenewal value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

enum PlanState { active, lapsed, broken, unknown }

class FfiConverterPlanState {
  static LiftRetVal<PlanState> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(PlanState.active, 4);
      case 2:
        return LiftRetVal(PlanState.lapsed, 4);
      case 3:
        return LiftRetVal(PlanState.broken, 4);
      case 4:
        return LiftRetVal(PlanState.unknown, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static PlanState lift(RustBuffer buffer) {
    return FfiConverterPlanState.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(PlanState input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(PlanState _value) {
    return 4;
  }

  static int write(PlanState value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

sealed class PortalView {
  const PortalView();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterPortalView {
  static PortalView lift(RustBuffer buffer) {
    return FfiConverterPortalView.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<PortalView> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = StartingPortalView.read(subview);
        return LiftRetVal<PortalView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = ReadyPortalView.read(subview);
        return LiftRetVal<PortalView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = FailedPortalView.read(subview);
        return LiftRetVal<PortalView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(PortalView value) {
    return value.lower();
  }

  static int allocationSize(PortalView value) {
    return value.allocationSize();
  }

  static int write(PortalView value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class StartingPortalView extends PortalView {
  const StartingPortalView();
  StartingPortalView._();
  static LiftRetVal<StartingPortalView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(StartingPortalView._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is StartingPortalView;
  @override
  get hashCode => 0;
}

class ReadyPortalView extends PortalView {
  final String url;
  const ReadyPortalView({required this.url});
  ReadyPortalView._(String this.url);
  static LiftRetVal<ReadyPortalView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final url_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final url = url_lifted.value;
    new_offset += url_lifted.bytesRead;
    return LiftRetVal(ReadyPortalView._(url), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(url) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      url,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is ReadyPortalView && url == other.url;
  @override
  get hashCode => url.hashCode;
}

class FailedPortalView extends PortalView {
  final ErrorView error;
  const FailedPortalView({required this.error});
  FailedPortalView._(ErrorView this.error);
  static LiftRetVal<FailedPortalView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final error_lifted = FfiConverterErrorView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final error = error_lifted.value;
    new_offset += error_lifted.bytesRead;
    return LiftRetVal(FailedPortalView._(error), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterErrorView.allocationSize(error) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterErrorView.write(
      error,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is FailedPortalView && error == other.error;
  @override
  get hashCode => error.hashCode;
}

sealed class QuestionState {
  const QuestionState();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterQuestionState {
  static QuestionState lift(RustBuffer buffer) {
    return FfiConverterQuestionState.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<QuestionState> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = WaitingQuestionState.read(subview);
        return LiftRetVal<QuestionState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = AnsweredQuestionState.read(subview);
        return LiftRetVal<QuestionState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(QuestionState value) {
    return value.lower();
  }

  static int allocationSize(QuestionState value) {
    return value.allocationSize();
  }

  static int write(QuestionState value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class WaitingQuestionState extends QuestionState {
  const WaitingQuestionState();
  WaitingQuestionState._();
  static LiftRetVal<WaitingQuestionState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(WaitingQuestionState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is WaitingQuestionState;
  @override
  get hashCode => 0;
}

class AnsweredQuestionState extends QuestionState {
  final int? picked;
  const AnsweredQuestionState({this.picked});
  AnsweredQuestionState._(int? this.picked);
  static LiftRetVal<AnsweredQuestionState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final picked_lifted = FfiConverterOptionalUInt32.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final picked = picked_lifted.value;
    new_offset += picked_lifted.bytesRead;
    return LiftRetVal(AnsweredQuestionState._(picked), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterOptionalUInt32.allocationSize(picked) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterOptionalUInt32.write(
      picked,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is AnsweredQuestionState && picked == other.picked;
  @override
  get hashCode => picked.hashCode;
}

sealed class RecoveryChange {
  const RecoveryChange();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterRecoveryChange {
  static RecoveryChange lift(RustBuffer buffer) {
    return FfiConverterRecoveryChange.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<RecoveryChange> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = StretchingRecoveryChange.read(subview);
        return LiftRetVal<RecoveryChange>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = ShowingRecoveryChange.read(subview);
        return LiftRetVal<RecoveryChange>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = SendingRecoveryChange.read(subview);
        return LiftRetVal<RecoveryChange>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 4:
        final lifted = RefusedRecoveryChange.read(subview);
        return LiftRetVal<RecoveryChange>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(RecoveryChange value) {
    return value.lower();
  }

  static int allocationSize(RecoveryChange value) {
    return value.allocationSize();
  }

  static int write(RecoveryChange value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class StretchingRecoveryChange extends RecoveryChange {
  const StretchingRecoveryChange();
  StretchingRecoveryChange._();
  static LiftRetVal<StretchingRecoveryChange> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(StretchingRecoveryChange._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is StretchingRecoveryChange;
  @override
  get hashCode => 0;
}

class ShowingRecoveryChange extends RecoveryChange {
  final Secret code;
  final ErrorView? error;
  final bool maybeTaken;
  const ShowingRecoveryChange({
    required this.code,
    this.error,
    required this.maybeTaken,
  });
  ShowingRecoveryChange._(
    Secret this.code,
    ErrorView? this.error,
    bool this.maybeTaken,
  );
  static LiftRetVal<ShowingRecoveryChange> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final code_lifted = FfiConverterSecret.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final code = code_lifted.value;
    new_offset += code_lifted.bytesRead;
    final error_lifted = FfiConverterOptionalErrorView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final error = error_lifted.value;
    new_offset += error_lifted.bytesRead;
    final maybeTaken_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final maybeTaken = maybeTaken_lifted.value;
    new_offset += maybeTaken_lifted.bytesRead;
    return LiftRetVal(
      ShowingRecoveryChange._(code, error, maybeTaken),
      new_offset,
    );
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSecret.allocationSize(code) +
        FfiConverterOptionalErrorView.allocationSize(error) +
        FfiConverterBool.allocationSize(maybeTaken) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSecret.write(
      code,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalErrorView.write(
      error,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      maybeTaken,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ShowingRecoveryChange &&
          code == other.code &&
          error == other.error &&
          maybeTaken == other.maybeTaken;
  @override
  get hashCode => (code, error, maybeTaken).hashCode;
}

class SendingRecoveryChange extends RecoveryChange {
  final Secret code;
  const SendingRecoveryChange({required this.code});
  SendingRecoveryChange._(Secret this.code);
  static LiftRetVal<SendingRecoveryChange> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final code_lifted = FfiConverterSecret.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final code = code_lifted.value;
    new_offset += code_lifted.bytesRead;
    return LiftRetVal(SendingRecoveryChange._(code), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterSecret.allocationSize(code) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterSecret.write(
      code,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is SendingRecoveryChange && code == other.code;
  @override
  get hashCode => code.hashCode;
}

class RefusedRecoveryChange extends RecoveryChange {
  final ErrorView error;
  const RefusedRecoveryChange({required this.error});
  RefusedRecoveryChange._(ErrorView this.error);
  static LiftRetVal<RefusedRecoveryChange> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final error_lifted = FfiConverterErrorView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final error = error_lifted.value;
    new_offset += error_lifted.bytesRead;
    return LiftRetVal(RefusedRecoveryChange._(error), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterErrorView.allocationSize(error) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 4);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterErrorView.write(
      error,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is RefusedRecoveryChange && error == other.error;
  @override
  get hashCode => error.hashCode;
}

enum RenewsBy { card, wallet }

class FfiConverterRenewsBy {
  static LiftRetVal<RenewsBy> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(RenewsBy.card, 4);
      case 2:
        return LiftRetVal(RenewsBy.wallet, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RenewsBy lift(RustBuffer buffer) {
    return FfiConverterRenewsBy.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(RenewsBy input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(RenewsBy _value) {
    return 4;
  }

  static int write(RenewsBy value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

enum RunView { idle, queued, thinking, tool, waitingApproval, waking, halted }

class FfiConverterRunView {
  static LiftRetVal<RunView> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(RunView.idle, 4);
      case 2:
        return LiftRetVal(RunView.queued, 4);
      case 3:
        return LiftRetVal(RunView.thinking, 4);
      case 4:
        return LiftRetVal(RunView.tool, 4);
      case 5:
        return LiftRetVal(RunView.waitingApproval, 4);
      case 6:
        return LiftRetVal(RunView.waking, 4);
      case 7:
        return LiftRetVal(RunView.halted, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RunView lift(RustBuffer buffer) {
    return FfiConverterRunView.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(RunView input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(RunView _value) {
    return 4;
  }

  static int write(RunView value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

sealed class SandboxView {
  const SandboxView();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterSandboxView {
  static SandboxView lift(RustBuffer buffer) {
    return FfiConverterSandboxView.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<SandboxView> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = InForceSandboxView.read(subview);
        return LiftRetVal<SandboxView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = OffSandboxView.read(subview);
        return LiftRetVal<SandboxView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = UnknownSandboxView.read(subview);
        return LiftRetVal<SandboxView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(SandboxView value) {
    return value.lower();
  }

  static int allocationSize(SandboxView value) {
    return value.allocationSize();
  }

  static int write(SandboxView value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class InForceSandboxView extends SandboxView {
  const InForceSandboxView();
  InForceSandboxView._();
  static LiftRetVal<InForceSandboxView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(InForceSandboxView._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is InForceSandboxView;
  @override
  get hashCode => 0;
}

class OffSandboxView extends SandboxView {
  final String why;
  final List<String> asks;
  const OffSandboxView({required this.why, required this.asks});
  OffSandboxView._(String this.why, List<String> this.asks);
  static LiftRetVal<OffSandboxView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final why_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final why = why_lifted.value;
    new_offset += why_lifted.bytesRead;
    final asks_lifted = FfiConverterSequenceString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final asks = asks_lifted.value;
    new_offset += asks_lifted.bytesRead;
    return LiftRetVal(OffSandboxView._(why, asks), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(why) +
        FfiConverterSequenceString.allocationSize(asks) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      why,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceString.write(
      asks,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is OffSandboxView &&
          why == other.why &&
          _uniffiDeepEquals(asks, other.asks);
  @override
  get hashCode => (why, _uniffiDeepHash(asks)).hashCode;
}

class UnknownSandboxView extends SandboxView {
  const UnknownSandboxView();
  UnknownSandboxView._();
  static LiftRetVal<UnknownSandboxView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(UnknownSandboxView._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is UnknownSandboxView;
  @override
  get hashCode => 0;
}

sealed class ScheduleView {
  const ScheduleView();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterScheduleView {
  static ScheduleView lift(RustBuffer buffer) {
    return FfiConverterScheduleView.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<ScheduleView> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = AtScheduleView.read(subview);
        return LiftRetVal<ScheduleView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = CronScheduleView.read(subview);
        return LiftRetVal<ScheduleView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = UnknownScheduleView.read(subview);
        return LiftRetVal<ScheduleView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(ScheduleView value) {
    return value.lower();
  }

  static int allocationSize(ScheduleView value) {
    return value.allocationSize();
  }

  static int write(ScheduleView value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class AtScheduleView extends ScheduleView {
  final int at;
  const AtScheduleView({required this.at});
  AtScheduleView._(int this.at);
  static LiftRetVal<AtScheduleView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final at_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final at = at_lifted.value;
    new_offset += at_lifted.bytesRead;
    return LiftRetVal(AtScheduleView._(at), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterUInt64.allocationSize(at) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterUInt64.write(
      at,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is AtScheduleView && at == other.at;
  @override
  get hashCode => at.hashCode;
}

class CronScheduleView extends ScheduleView {
  final String expr;
  final String tz;
  const CronScheduleView({required this.expr, required this.tz});
  CronScheduleView._(String this.expr, String this.tz);
  static LiftRetVal<CronScheduleView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final expr_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final expr = expr_lifted.value;
    new_offset += expr_lifted.bytesRead;
    final tz_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final tz = tz_lifted.value;
    new_offset += tz_lifted.bytesRead;
    return LiftRetVal(CronScheduleView._(expr, tz), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(expr) +
        FfiConverterString.allocationSize(tz) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      expr,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterString.write(
      tz,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is CronScheduleView && expr == other.expr && tz == other.tz;
  @override
  get hashCode => (expr, tz).hashCode;
}

class UnknownScheduleView extends ScheduleView {
  const UnknownScheduleView();
  UnknownScheduleView._();
  static LiftRetVal<UnknownScheduleView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(UnknownScheduleView._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is UnknownScheduleView;
  @override
  get hashCode => 0;
}

sealed class SearchView {
  const SearchView();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterSearchView {
  static SearchView lift(RustBuffer buffer) {
    return FfiConverterSearchView.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<SearchView> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = OffSearchView.read(subview);
        return LiftRetVal<SearchView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = SearchingSearchView.read(subview);
        return LiftRetVal<SearchView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = HitsSearchView.read(subview);
        return LiftRetVal<SearchView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(SearchView value) {
    return value.lower();
  }

  static int allocationSize(SearchView value) {
    return value.allocationSize();
  }

  static int write(SearchView value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class OffSearchView extends SearchView {
  const OffSearchView();
  OffSearchView._();
  static LiftRetVal<OffSearchView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(OffSearchView._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is OffSearchView;
  @override
  get hashCode => 0;
}

class SearchingSearchView extends SearchView {
  final String query;
  final List<SearchHit> hits;
  const SearchingSearchView({required this.query, required this.hits});
  SearchingSearchView._(String this.query, List<SearchHit> this.hits);
  static LiftRetVal<SearchingSearchView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final query_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final query = query_lifted.value;
    new_offset += query_lifted.bytesRead;
    final hits_lifted = FfiConverterSequenceSearchHit.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final hits = hits_lifted.value;
    new_offset += hits_lifted.bytesRead;
    return LiftRetVal(SearchingSearchView._(query, hits), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(query) +
        FfiConverterSequenceSearchHit.allocationSize(hits) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      query,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceSearchHit.write(
      hits,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is SearchingSearchView &&
          query == other.query &&
          _uniffiDeepEquals(hits, other.hits);
  @override
  get hashCode => (query, _uniffiDeepHash(hits)).hashCode;
}

class HitsSearchView extends SearchView {
  final String query;
  final List<SearchHit> hits;
  final bool more;
  const HitsSearchView({
    required this.query,
    required this.hits,
    required this.more,
  });
  HitsSearchView._(
    String this.query,
    List<SearchHit> this.hits,
    bool this.more,
  );
  static LiftRetVal<HitsSearchView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final query_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final query = query_lifted.value;
    new_offset += query_lifted.bytesRead;
    final hits_lifted = FfiConverterSequenceSearchHit.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final hits = hits_lifted.value;
    new_offset += hits_lifted.bytesRead;
    final more_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final more = more_lifted.value;
    new_offset += more_lifted.bytesRead;
    return LiftRetVal(HitsSearchView._(query, hits, more), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(query) +
        FfiConverterSequenceSearchHit.allocationSize(hits) +
        FfiConverterBool.allocationSize(more) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      query,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequenceSearchHit.write(
      hits,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      more,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is HitsSearchView &&
          query == other.query &&
          _uniffiDeepEquals(hits, other.hits) &&
          more == other.more;
  @override
  get hashCode => (query, _uniffiDeepHash(hits), more).hashCode;
}

enum SendMode { ask, auto }

class FfiConverterSendMode {
  static LiftRetVal<SendMode> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(SendMode.ask, 4);
      case 2:
        return LiftRetVal(SendMode.auto, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static SendMode lift(RustBuffer buffer) {
    return FfiConverterSendMode.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(SendMode input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(SendMode _value) {
    return 4;
  }

  static int write(SendMode value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

enum SessionStep { contacting, stretching, unlocking, syncing, clearing }

class FfiConverterSessionStep {
  static LiftRetVal<SessionStep> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(SessionStep.contacting, 4);
      case 2:
        return LiftRetVal(SessionStep.stretching, 4);
      case 3:
        return LiftRetVal(SessionStep.unlocking, 4);
      case 4:
        return LiftRetVal(SessionStep.syncing, 4);
      case 5:
        return LiftRetVal(SessionStep.clearing, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static SessionStep lift(RustBuffer buffer) {
    return FfiConverterSessionStep.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(SessionStep input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(SessionStep _value) {
    return 4;
  }

  static int write(SessionStep value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

enum SessionTask { signUp, signIn, recover, unlock, signOut }

class FfiConverterSessionTask {
  static LiftRetVal<SessionTask> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(SessionTask.signUp, 4);
      case 2:
        return LiftRetVal(SessionTask.signIn, 4);
      case 3:
        return LiftRetVal(SessionTask.recover, 4);
      case 4:
        return LiftRetVal(SessionTask.unlock, 4);
      case 5:
        return LiftRetVal(SessionTask.signOut, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static SessionTask lift(RustBuffer buffer) {
    return FfiConverterSessionTask.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(SessionTask input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(SessionTask _value) {
    return 4;
  }

  static int write(SessionTask value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

sealed class SessionView {
  const SessionView();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterSessionView {
  static SessionView lift(RustBuffer buffer) {
    return FfiConverterSessionView.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<SessionView> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = StartingSessionView.read(subview);
        return LiftRetVal<SessionView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = SignedOutSessionView.read(subview);
        return LiftRetVal<SessionView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = WorkingSessionView.read(subview);
        return LiftRetVal<SessionView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 4:
        final lifted = AwaitingCodeSessionView.read(subview);
        return LiftRetVal<SessionView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 5:
        final lifted = RecoveryCodeSessionView.read(subview);
        return LiftRetVal<SessionView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 6:
        final lifted = ReadySessionView.read(subview);
        return LiftRetVal<SessionView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 7:
        final lifted = OpenElsewhereSessionView.read(subview);
        return LiftRetVal<SessionView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 8:
        final lifted = FailedSessionView.read(subview);
        return LiftRetVal<SessionView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 9:
        final lifted = LockedSessionView.read(subview);
        return LiftRetVal<SessionView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 10:
        final lifted = UpdateRequiredSessionView.read(subview);
        return LiftRetVal<SessionView>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(SessionView value) {
    return value.lower();
  }

  static int allocationSize(SessionView value) {
    return value.allocationSize();
  }

  static int write(SessionView value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class StartingSessionView extends SessionView {
  const StartingSessionView();
  StartingSessionView._();
  static LiftRetVal<StartingSessionView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(StartingSessionView._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is StartingSessionView;
  @override
  get hashCode => 0;
}

class SignedOutSessionView extends SessionView {
  final ErrorView? error;
  final bool signUpUnfinished;
  final bool? keepUnlocked;
  const SignedOutSessionView({
    this.error,
    required this.signUpUnfinished,
    this.keepUnlocked,
  });
  SignedOutSessionView._(
    ErrorView? this.error,
    bool this.signUpUnfinished,
    bool? this.keepUnlocked,
  );
  static LiftRetVal<SignedOutSessionView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final error_lifted = FfiConverterOptionalErrorView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final error = error_lifted.value;
    new_offset += error_lifted.bytesRead;
    final signUpUnfinished_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final signUpUnfinished = signUpUnfinished_lifted.value;
    new_offset += signUpUnfinished_lifted.bytesRead;
    final keepUnlocked_lifted = FfiConverterOptionalBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final keepUnlocked = keepUnlocked_lifted.value;
    new_offset += keepUnlocked_lifted.bytesRead;
    return LiftRetVal(
      SignedOutSessionView._(error, signUpUnfinished, keepUnlocked),
      new_offset,
    );
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterOptionalErrorView.allocationSize(error) +
        FfiConverterBool.allocationSize(signUpUnfinished) +
        FfiConverterOptionalBool.allocationSize(keepUnlocked) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterOptionalErrorView.write(
      error,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      signUpUnfinished,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalBool.write(
      keepUnlocked,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is SignedOutSessionView &&
          error == other.error &&
          signUpUnfinished == other.signUpUnfinished &&
          keepUnlocked == other.keepUnlocked;
  @override
  get hashCode => (error, signUpUnfinished, keepUnlocked).hashCode;
}

class WorkingSessionView extends SessionView {
  final SessionTask task;
  final SessionStep step;
  final List<SessionStep> steps;
  const WorkingSessionView({
    required this.task,
    required this.step,
    required this.steps,
  });
  WorkingSessionView._(
    SessionTask this.task,
    SessionStep this.step,
    List<SessionStep> this.steps,
  );
  static LiftRetVal<WorkingSessionView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final task_int = buf.buffer.asByteData(new_offset).getInt32(0);
    final task = FfiConverterSessionTask.lift(
      toRustBuffer(createUint8ListFromInt(task_int)),
    );
    new_offset += 4;
    final step_int = buf.buffer.asByteData(new_offset).getInt32(0);
    final step = FfiConverterSessionStep.lift(
      toRustBuffer(createUint8ListFromInt(step_int)),
    );
    new_offset += 4;
    final steps_lifted = FfiConverterSequenceSessionStep.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final steps = steps_lifted.value;
    new_offset += steps_lifted.bytesRead;
    return LiftRetVal(WorkingSessionView._(task, step, steps), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4 + 4 + FfiConverterSequenceSessionStep.allocationSize(steps) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    final task_buffer = FfiConverterSessionTask.lower(task);
    final task_int = task_buffer.asUint8List().buffer.asByteData().getInt32(0);
    buf.buffer.asByteData(new_offset).setInt32(0, task_int);
    new_offset += 4;
    final step_buffer = FfiConverterSessionStep.lower(step);
    final step_int = step_buffer.asUint8List().buffer.asByteData().getInt32(0);
    buf.buffer.asByteData(new_offset).setInt32(0, step_int);
    new_offset += 4;
    new_offset += FfiConverterSequenceSessionStep.write(
      steps,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is WorkingSessionView &&
          task == other.task &&
          step == other.step &&
          _uniffiDeepEquals(steps, other.steps);
  @override
  get hashCode => (task, step, _uniffiDeepHash(steps)).hashCode;
}

class AwaitingCodeSessionView extends SessionView {
  final CodeTask task;
  final String email;
  final bool mailKept;
  final ErrorView? error;
  final Secret flow;
  final String? invite;
  final int inviteMonths;
  final int mailedAt;
  final bool passwordNeeded;
  const AwaitingCodeSessionView({
    required this.task,
    required this.email,
    required this.mailKept,
    this.error,
    required this.flow,
    this.invite,
    required this.inviteMonths,
    required this.mailedAt,
    required this.passwordNeeded,
  });
  AwaitingCodeSessionView._(
    CodeTask this.task,
    String this.email,
    bool this.mailKept,
    ErrorView? this.error,
    Secret this.flow,
    String? this.invite,
    int this.inviteMonths,
    int this.mailedAt,
    bool this.passwordNeeded,
  );
  static LiftRetVal<AwaitingCodeSessionView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final task_int = buf.buffer.asByteData(new_offset).getInt32(0);
    final task = FfiConverterCodeTask.lift(
      toRustBuffer(createUint8ListFromInt(task_int)),
    );
    new_offset += 4;
    final email_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final email = email_lifted.value;
    new_offset += email_lifted.bytesRead;
    final mailKept_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final mailKept = mailKept_lifted.value;
    new_offset += mailKept_lifted.bytesRead;
    final error_lifted = FfiConverterOptionalErrorView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final error = error_lifted.value;
    new_offset += error_lifted.bytesRead;
    final flow_lifted = FfiConverterSecret.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final flow = flow_lifted.value;
    new_offset += flow_lifted.bytesRead;
    final invite_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final invite = invite_lifted.value;
    new_offset += invite_lifted.bytesRead;
    final inviteMonths_lifted = FfiConverterUInt32.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final inviteMonths = inviteMonths_lifted.value;
    new_offset += inviteMonths_lifted.bytesRead;
    final mailedAt_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final mailedAt = mailedAt_lifted.value;
    new_offset += mailedAt_lifted.bytesRead;
    final passwordNeeded_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final passwordNeeded = passwordNeeded_lifted.value;
    new_offset += passwordNeeded_lifted.bytesRead;
    return LiftRetVal(
      AwaitingCodeSessionView._(
        task,
        email,
        mailKept,
        error,
        flow,
        invite,
        inviteMonths,
        mailedAt,
        passwordNeeded,
      ),
      new_offset,
    );
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4 +
        FfiConverterString.allocationSize(email) +
        FfiConverterBool.allocationSize(mailKept) +
        FfiConverterOptionalErrorView.allocationSize(error) +
        FfiConverterSecret.allocationSize(flow) +
        FfiConverterOptionalString.allocationSize(invite) +
        FfiConverterUInt32.allocationSize(inviteMonths) +
        FfiConverterUInt64.allocationSize(mailedAt) +
        FfiConverterBool.allocationSize(passwordNeeded) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 4);
    int new_offset = buf.offsetInBytes + 4;
    final task_buffer = FfiConverterCodeTask.lower(task);
    final task_int = task_buffer.asUint8List().buffer.asByteData().getInt32(0);
    buf.buffer.asByteData(new_offset).setInt32(0, task_int);
    new_offset += 4;
    new_offset += FfiConverterString.write(
      email,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      mailKept,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalErrorView.write(
      error,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSecret.write(
      flow,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      invite,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt32.write(
      inviteMonths,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt64.write(
      mailedAt,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      passwordNeeded,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is AwaitingCodeSessionView &&
          task == other.task &&
          email == other.email &&
          mailKept == other.mailKept &&
          error == other.error &&
          flow == other.flow &&
          invite == other.invite &&
          inviteMonths == other.inviteMonths &&
          mailedAt == other.mailedAt &&
          passwordNeeded == other.passwordNeeded;
  @override
  get hashCode => (
    task,
    email,
    mailKept,
    error,
    flow,
    invite,
    inviteMonths,
    mailedAt,
    passwordNeeded,
  ).hashCode;
}

class RecoveryCodeSessionView extends SessionView {
  final String account;
  final Secret code;
  final String? email;
  const RecoveryCodeSessionView({
    required this.account,
    required this.code,
    this.email,
  });
  RecoveryCodeSessionView._(
    String this.account,
    Secret this.code,
    String? this.email,
  );
  static LiftRetVal<RecoveryCodeSessionView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final account_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final account = account_lifted.value;
    new_offset += account_lifted.bytesRead;
    final code_lifted = FfiConverterSecret.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final code = code_lifted.value;
    new_offset += code_lifted.bytesRead;
    final email_lifted = FfiConverterOptionalString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final email = email_lifted.value;
    new_offset += email_lifted.bytesRead;
    return LiftRetVal(
      RecoveryCodeSessionView._(account, code, email),
      new_offset,
    );
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(account) +
        FfiConverterSecret.allocationSize(code) +
        FfiConverterOptionalString.allocationSize(email) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 5);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      account,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSecret.write(
      code,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalString.write(
      email,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is RecoveryCodeSessionView &&
          account == other.account &&
          code == other.code &&
          email == other.email;
  @override
  get hashCode => (account, code, email).hashCode;
}

class ReadySessionView extends SessionView {
  final AccountView account;
  const ReadySessionView({required this.account});
  ReadySessionView._(AccountView this.account);
  static LiftRetVal<ReadySessionView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final account_lifted = FfiConverterAccountView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final account = account_lifted.value;
    new_offset += account_lifted.bytesRead;
    return LiftRetVal(ReadySessionView._(account), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterAccountView.allocationSize(account) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 6);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterAccountView.write(
      account,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ReadySessionView && account == other.account;
  @override
  get hashCode => account.hashCode;
}

class OpenElsewhereSessionView extends SessionView {
  final ErrorView? error;
  const OpenElsewhereSessionView({this.error});
  OpenElsewhereSessionView._(ErrorView? this.error);
  static LiftRetVal<OpenElsewhereSessionView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final error_lifted = FfiConverterOptionalErrorView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final error = error_lifted.value;
    new_offset += error_lifted.bytesRead;
    return LiftRetVal(OpenElsewhereSessionView._(error), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterOptionalErrorView.allocationSize(error) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 7);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterOptionalErrorView.write(
      error,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is OpenElsewhereSessionView && error == other.error;
  @override
  get hashCode => error.hashCode;
}

class FailedSessionView extends SessionView {
  final ErrorView error;
  final bool unreadable;
  const FailedSessionView({required this.error, required this.unreadable});
  FailedSessionView._(ErrorView this.error, bool this.unreadable);
  static LiftRetVal<FailedSessionView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final error_lifted = FfiConverterErrorView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final error = error_lifted.value;
    new_offset += error_lifted.bytesRead;
    final unreadable_lifted = FfiConverterBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final unreadable = unreadable_lifted.value;
    new_offset += unreadable_lifted.bytesRead;
    return LiftRetVal(FailedSessionView._(error, unreadable), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterErrorView.allocationSize(error) +
        FfiConverterBool.allocationSize(unreadable) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 8);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterErrorView.write(
      error,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterBool.write(
      unreadable,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is FailedSessionView &&
          error == other.error &&
          unreadable == other.unreadable;
  @override
  get hashCode => (error, unreadable).hashCode;
}

class LockedSessionView extends SessionView {
  final String account;
  final ErrorView? error;
  final bool? keepUnlocked;
  const LockedSessionView({
    required this.account,
    this.error,
    this.keepUnlocked,
  });
  LockedSessionView._(
    String this.account,
    ErrorView? this.error,
    bool? this.keepUnlocked,
  );
  static LiftRetVal<LockedSessionView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final account_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final account = account_lifted.value;
    new_offset += account_lifted.bytesRead;
    final error_lifted = FfiConverterOptionalErrorView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final error = error_lifted.value;
    new_offset += error_lifted.bytesRead;
    final keepUnlocked_lifted = FfiConverterOptionalBool.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final keepUnlocked = keepUnlocked_lifted.value;
    new_offset += keepUnlocked_lifted.bytesRead;
    return LiftRetVal(
      LockedSessionView._(account, error, keepUnlocked),
      new_offset,
    );
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(account) +
        FfiConverterOptionalErrorView.allocationSize(error) +
        FfiConverterOptionalBool.allocationSize(keepUnlocked) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 9);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      account,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalErrorView.write(
      error,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterOptionalBool.write(
      keepUnlocked,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is LockedSessionView &&
          account == other.account &&
          error == other.error &&
          keepUnlocked == other.keepUnlocked;
  @override
  get hashCode => (account, error, keepUnlocked).hashCode;
}

class UpdateRequiredSessionView extends SessionView {
  final String message;
  const UpdateRequiredSessionView({required this.message});
  UpdateRequiredSessionView._(String this.message);
  static LiftRetVal<UpdateRequiredSessionView> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final message_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final message = message_lifted.value;
    new_offset += message_lifted.bytesRead;
    return LiftRetVal(UpdateRequiredSessionView._(message), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(message) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 10);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      message,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is UpdateRequiredSessionView && message == other.message;
  @override
  get hashCode => message.hashCode;
}

enum SignupPolicy { open, inviteOnly }

class FfiConverterSignupPolicy {
  static LiftRetVal<SignupPolicy> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(SignupPolicy.open, 4);
      case 2:
        return LiftRetVal(SignupPolicy.inviteOnly, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static SignupPolicy lift(RustBuffer buffer) {
    return FfiConverterSignupPolicy.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(SignupPolicy input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(SignupPolicy _value) {
    return 4;
  }

  static int write(SignupPolicy value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

sealed class SyncState {
  const SyncState();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterSyncState {
  static SyncState lift(RustBuffer buffer) {
    return FfiConverterSyncState.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<SyncState> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = ConnectingSyncState.read(subview);
        return LiftRetVal<SyncState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = LiveSyncState.read(subview);
        return LiftRetVal<SyncState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = OfflineSyncState.read(subview);
        return LiftRetVal<SyncState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 4:
        final lifted = RefusedSyncState.read(subview);
        return LiftRetVal<SyncState>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(SyncState value) {
    return value.lower();
  }

  static int allocationSize(SyncState value) {
    return value.allocationSize();
  }

  static int write(SyncState value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class ConnectingSyncState extends SyncState {
  const ConnectingSyncState();
  ConnectingSyncState._();
  static LiftRetVal<ConnectingSyncState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(ConnectingSyncState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is ConnectingSyncState;
  @override
  get hashCode => 0;
}

class LiveSyncState extends SyncState {
  const LiveSyncState();
  LiveSyncState._();
  static LiftRetVal<LiveSyncState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(LiveSyncState._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is LiveSyncState;
  @override
  get hashCode => 0;
}

class OfflineSyncState extends SyncState {
  final ErrorView error;
  const OfflineSyncState({required this.error});
  OfflineSyncState._(ErrorView this.error);
  static LiftRetVal<OfflineSyncState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final error_lifted = FfiConverterErrorView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final error = error_lifted.value;
    new_offset += error_lifted.bytesRead;
    return LiftRetVal(OfflineSyncState._(error), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterErrorView.allocationSize(error) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterErrorView.write(
      error,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is OfflineSyncState && error == other.error;
  @override
  get hashCode => error.hashCode;
}

class RefusedSyncState extends SyncState {
  final ErrorView error;
  const RefusedSyncState({required this.error});
  RefusedSyncState._(ErrorView this.error);
  static LiftRetVal<RefusedSyncState> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final error_lifted = FfiConverterErrorView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final error = error_lifted.value;
    new_offset += error_lifted.bytesRead;
    return LiftRetVal(RefusedSyncState._(error), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterErrorView.allocationSize(error) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 4);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterErrorView.write(
      error,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is RefusedSyncState && error == other.error;
  @override
  get hashCode => error.hashCode;
}

enum ToolStatus { writing, waiting, denied, running, done, failed }

class FfiConverterToolStatus {
  static LiftRetVal<ToolStatus> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(ToolStatus.writing, 4);
      case 2:
        return LiftRetVal(ToolStatus.waiting, 4);
      case 3:
        return LiftRetVal(ToolStatus.denied, 4);
      case 4:
        return LiftRetVal(ToolStatus.running, 4);
      case 5:
        return LiftRetVal(ToolStatus.done, 4);
      case 6:
        return LiftRetVal(ToolStatus.failed, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static ToolStatus lift(RustBuffer buffer) {
    return FfiConverterToolStatus.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(ToolStatus input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(ToolStatus _value) {
    return 4;
  }

  static int write(ToolStatus value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

sealed class TurnOutcome {
  const TurnOutcome();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterTurnOutcome {
  static TurnOutcome lift(RustBuffer buffer) {
    return FfiConverterTurnOutcome.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<TurnOutcome> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = StoppedTurnOutcome.read(subview);
        return LiftRetVal<TurnOutcome>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = FailedTurnOutcome.read(subview);
        return LiftRetVal<TurnOutcome>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = NoCreditTurnOutcome.read(subview);
        return LiftRetVal<TurnOutcome>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 4:
        final lifted = StepsTurnOutcome.read(subview);
        return LiftRetVal<TurnOutcome>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 5:
        final lifted = NoAnswerTurnOutcome.read(subview);
        return LiftRetVal<TurnOutcome>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(TurnOutcome value) {
    return value.lower();
  }

  static int allocationSize(TurnOutcome value) {
    return value.allocationSize();
  }

  static int write(TurnOutcome value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class StoppedTurnOutcome extends TurnOutcome {
  const StoppedTurnOutcome();
  StoppedTurnOutcome._();
  static LiftRetVal<StoppedTurnOutcome> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(StoppedTurnOutcome._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is StoppedTurnOutcome;
  @override
  get hashCode => 0;
}

class FailedTurnOutcome extends TurnOutcome {
  final String message;
  const FailedTurnOutcome({required this.message});
  FailedTurnOutcome._(String this.message);
  static LiftRetVal<FailedTurnOutcome> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final message_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final message = message_lifted.value;
    new_offset += message_lifted.bytesRead;
    return LiftRetVal(FailedTurnOutcome._(message), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(message) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      message,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is FailedTurnOutcome && message == other.message;
  @override
  get hashCode => message.hashCode;
}

class NoCreditTurnOutcome extends TurnOutcome {
  final String message;
  const NoCreditTurnOutcome({required this.message});
  NoCreditTurnOutcome._(String this.message);
  static LiftRetVal<NoCreditTurnOutcome> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final message_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final message = message_lifted.value;
    new_offset += message_lifted.bytesRead;
    return LiftRetVal(NoCreditTurnOutcome._(message), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(message) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      message,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is NoCreditTurnOutcome && message == other.message;
  @override
  get hashCode => message.hashCode;
}

class StepsTurnOutcome extends TurnOutcome {
  final int steps;
  const StepsTurnOutcome({required this.steps});
  StepsTurnOutcome._(int this.steps);
  static LiftRetVal<StepsTurnOutcome> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final steps_lifted = FfiConverterUInt32.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final steps = steps_lifted.value;
    new_offset += steps_lifted.bytesRead;
    return LiftRetVal(StepsTurnOutcome._(steps), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterUInt32.allocationSize(steps) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 4);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterUInt32.write(
      steps,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is StepsTurnOutcome && steps == other.steps;
  @override
  get hashCode => steps.hashCode;
}

class NoAnswerTurnOutcome extends TurnOutcome {
  const NoAnswerTurnOutcome();
  NoAnswerTurnOutcome._();
  static LiftRetVal<NoAnswerTurnOutcome> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(NoAnswerTurnOutcome._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 5);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is NoAnswerTurnOutcome;
  @override
  get hashCode => 0;
}

enum WakeStep { placing, booting, verifying, provisioning, starting }

class FfiConverterWakeStep {
  static LiftRetVal<WakeStep> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(WakeStep.placing, 4);
      case 2:
        return LiftRetVal(WakeStep.booting, 4);
      case 3:
        return LiftRetVal(WakeStep.verifying, 4);
      case 4:
        return LiftRetVal(WakeStep.provisioning, 4);
      case 5:
        return LiftRetVal(WakeStep.starting, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static WakeStep lift(RustBuffer buffer) {
    return FfiConverterWakeStep.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(WakeStep input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(WakeStep _value) {
    return 4;
  }

  static int write(WakeStep value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

enum WalletKind { lexe, nwc, other }

class FfiConverterWalletKind {
  static LiftRetVal<WalletKind> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(WalletKind.lexe, 4);
      case 2:
        return LiftRetVal(WalletKind.nwc, 4);
      case 3:
        return LiftRetVal(WalletKind.other, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static WalletKind lift(RustBuffer buffer) {
    return FfiConverterWalletKind.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(WalletKind input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(WalletKind _value) {
    return 4;
  }

  static int write(WalletKind value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

sealed class WalletStanding {
  const WalletStanding();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterWalletStanding {
  static WalletStanding lift(RustBuffer buffer) {
    return FfiConverterWalletStanding.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<WalletStanding> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = ReadyWalletStanding.read(subview);
        return LiftRetVal<WalletStanding>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = RetryingWalletStanding.read(subview);
        return LiftRetVal<WalletStanding>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 3:
        final lifted = RevokedWalletStanding.read(subview);
        return LiftRetVal<WalletStanding>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 4:
        final lifted = ExpiredWalletStanding.read(subview);
        return LiftRetVal<WalletStanding>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 5:
        final lifted = ReadOnlyWalletStanding.read(subview);
        return LiftRetVal<WalletStanding>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 6:
        final lifted = UnknownWalletStanding.read(subview);
        return LiftRetVal<WalletStanding>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(WalletStanding value) {
    return value.lower();
  }

  static int allocationSize(WalletStanding value) {
    return value.allocationSize();
  }

  static int write(WalletStanding value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class ReadyWalletStanding extends WalletStanding {
  const ReadyWalletStanding();
  ReadyWalletStanding._();
  static LiftRetVal<ReadyWalletStanding> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(ReadyWalletStanding._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) => identical(this, other) || other is ReadyWalletStanding;
  @override
  get hashCode => 0;
}

class RetryingWalletStanding extends WalletStanding {
  final String why;
  final int at;
  const RetryingWalletStanding({required this.why, required this.at});
  RetryingWalletStanding._(String this.why, int this.at);
  static LiftRetVal<RetryingWalletStanding> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final why_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final why = why_lifted.value;
    new_offset += why_lifted.bytesRead;
    final at_lifted = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final at = at_lifted.value;
    new_offset += at_lifted.bytesRead;
    return LiftRetVal(RetryingWalletStanding._(why, at), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(why) +
        FfiConverterUInt64.allocationSize(at) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      why,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUInt64.write(
      at,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is RetryingWalletStanding && why == other.why && at == other.at;
  @override
  get hashCode => (why, at).hashCode;
}

class RevokedWalletStanding extends WalletStanding {
  final String why;
  const RevokedWalletStanding({required this.why});
  RevokedWalletStanding._(String this.why);
  static LiftRetVal<RevokedWalletStanding> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final why_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final why = why_lifted.value;
    new_offset += why_lifted.bytesRead;
    return LiftRetVal(RevokedWalletStanding._(why), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(why) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 3);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      why,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is RevokedWalletStanding && why == other.why;
  @override
  get hashCode => why.hashCode;
}

class ExpiredWalletStanding extends WalletStanding {
  const ExpiredWalletStanding();
  ExpiredWalletStanding._();
  static LiftRetVal<ExpiredWalletStanding> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(ExpiredWalletStanding._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 4);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is ExpiredWalletStanding;
  @override
  get hashCode => 0;
}

class ReadOnlyWalletStanding extends WalletStanding {
  const ReadOnlyWalletStanding();
  ReadOnlyWalletStanding._();
  static LiftRetVal<ReadOnlyWalletStanding> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(ReadOnlyWalletStanding._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 5);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is ReadOnlyWalletStanding;
  @override
  get hashCode => 0;
}

class UnknownWalletStanding extends WalletStanding {
  const UnknownWalletStanding();
  UnknownWalletStanding._();
  static LiftRetVal<UnknownWalletStanding> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    return LiftRetVal(UnknownWalletStanding._(), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 6);
    int new_offset = buf.offsetInBytes + 4;
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is UnknownWalletStanding;
  @override
  get hashCode => 0;
}

enum WhyOut { noPlan, lapsed, broken, usedUp, belowZero, unknown }

class FfiConverterWhyOut {
  static LiftRetVal<WhyOut> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    switch (index) {
      case 1:
        return LiftRetVal(WhyOut.noPlan, 4);
      case 2:
        return LiftRetVal(WhyOut.lapsed, 4);
      case 3:
        return LiftRetVal(WhyOut.broken, 4);
      case 4:
        return LiftRetVal(WhyOut.usedUp, 4);
      case 5:
        return LiftRetVal(WhyOut.belowZero, 4);
      case 6:
        return LiftRetVal(WhyOut.unknown, 4);
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static WhyOut lift(RustBuffer buffer) {
    return FfiConverterWhyOut.read(buffer.asUint8List()).value;
  }

  static RustBuffer lower(WhyOut input) {
    return toRustBuffer(createUint8ListFromInt(input.index + 1));
  }

  static int allocationSize(WhyOut _value) {
    return 4;
  }

  static int write(WhyOut value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.index + 1);
    return 4;
  }
}

sealed class CountryZones {
  const CountryZones();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterCountryZones {
  static CountryZones lift(RustBuffer buffer) {
    return FfiConverterCountryZones.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<CountryZones> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = OneCountryZones.read(subview);
        return LiftRetVal<CountryZones>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      case 2:
        final lifted = SeveralCountryZones.read(subview);
        return LiftRetVal<CountryZones>(
          lifted.value,
          lifted.bytesRead - subview.offsetInBytes + 4,
        );
      default:
        throw UniffiInternalError(
          UniffiInternalError.unexpectedEnumCase,
          "Unable to determine enum variant",
        );
    }
  }

  static RustBuffer lower(CountryZones value) {
    return value.lower();
  }

  static int allocationSize(CountryZones value) {
    return value.allocationSize();
  }

  static int write(CountryZones value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class OneCountryZones extends CountryZones {
  final String zone;
  const OneCountryZones({required this.zone});
  OneCountryZones._(String this.zone);
  static LiftRetVal<OneCountryZones> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final zone_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final zone = zone_lifted.value;
    new_offset += zone_lifted.bytesRead;
    return LiftRetVal(OneCountryZones._(zone), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(zone) + 4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      zone,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) || other is OneCountryZones && zone == other.zone;
  @override
  get hashCode => zone.hashCode;
}

class SeveralCountryZones extends CountryZones {
  final String label;
  final List<PlaceView> common;
  final List<PlaceView> places;
  const SeveralCountryZones({
    required this.label,
    required this.common,
    required this.places,
  });
  SeveralCountryZones._(
    String this.label,
    List<PlaceView> this.common,
    List<PlaceView> this.places,
  );
  static LiftRetVal<SeveralCountryZones> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final label_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final label = label_lifted.value;
    new_offset += label_lifted.bytesRead;
    final common_lifted = FfiConverterSequencePlaceView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final common = common_lifted.value;
    new_offset += common_lifted.bytesRead;
    final places_lifted = FfiConverterSequencePlaceView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final places = places_lifted.value;
    new_offset += places_lifted.bytesRead;
    return LiftRetVal(SeveralCountryZones._(label, common, places), new_offset);
  }

  @override
  RustBuffer lower() {
    final buf = Uint8List(allocationSize());
    write(buf);
    return toRustBuffer(buf);
  }

  @override
  int allocationSize() {
    return FfiConverterString.allocationSize(label) +
        FfiConverterSequencePlaceView.allocationSize(common) +
        FfiConverterSequencePlaceView.allocationSize(places) +
        4;
  }

  @override
  int write(Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 2);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterString.write(
      label,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequencePlaceView.write(
      common,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterSequencePlaceView.write(
      places,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is SeveralCountryZones &&
          label == other.label &&
          _uniffiDeepEquals(common, other.common) &&
          _uniffiDeepEquals(places, other.places);
  @override
  get hashCode =>
      (label, _uniffiDeepHash(common), _uniffiDeepHash(places)).hashCode;
}

class UniffiInternalError implements Exception {
  static const int bufferOverflow = 0;
  static const int incompleteData = 1;
  static const int unexpectedOptionalTag = 2;
  static const int unexpectedEnumCase = 3;
  static const int unexpectedNullPointer = 4;
  static const int unexpectedRustCallStatusCode = 5;
  static const int unexpectedRustCallError = 6;
  static const int unexpectedStaleHandle = 7;
  static const int rustPanic = 8;
  final int errorCode;
  final String? panicMessage;
  const UniffiInternalError(this.errorCode, this.panicMessage);
  static UniffiInternalError panicked(String message) {
    return UniffiInternalError(rustPanic, message);
  }

  @override
  String toString() {
    switch (errorCode) {
      case bufferOverflow:
        return "UniFfi::BufferOverflow";
      case incompleteData:
        return "UniFfi::IncompleteData";
      case unexpectedOptionalTag:
        return "UniFfi::UnexpectedOptionalTag";
      case unexpectedEnumCase:
        return "UniFfi::UnexpectedEnumCase";
      case unexpectedNullPointer:
        return "UniFfi::UnexpectedNullPointer";
      case unexpectedRustCallStatusCode:
        return "UniFfi::UnexpectedRustCallStatusCode";
      case unexpectedRustCallError:
        return "UniFfi::UnexpectedRustCallError";
      case unexpectedStaleHandle:
        return "UniFfi::UnexpectedStaleHandle";
      case rustPanic:
        return "UniFfi::rustPanic: $panicMessage";
      default:
        return "UniFfi::UnknownError: $errorCode";
    }
  }
}

const int CALL_SUCCESS = 0;
const int CALL_ERROR = 1;
const int CALL_UNEXPECTED_ERROR = 2;

final class RustCallStatus extends Struct {
  @Int8()
  external int code;
  external RustBuffer errorBuf;
}

void checkCallStatus(
  UniffiRustCallStatusErrorHandler errorHandler,
  Pointer<RustCallStatus> status,
) {
  if (status.ref.code == CALL_SUCCESS) {
    return;
  } else if (status.ref.code == CALL_ERROR) {
    throw errorHandler.lift(status.ref.errorBuf);
  } else if (status.ref.code == CALL_UNEXPECTED_ERROR) {
    if (status.ref.errorBuf.len > 0) {
      throw UniffiInternalError.panicked(
        FfiConverterString.lift(status.ref.errorBuf),
      );
    } else {
      throw UniffiInternalError.panicked("Rust panic");
    }
  } else {
    throw UniffiInternalError.panicked(
      "Unexpected RustCallStatus code: \${status.ref.code}",
    );
  }
}

T rustCall<T>(
  T Function(Pointer<RustCallStatus>) callback, [
  UniffiRustCallStatusErrorHandler? errorHandler,
]) {
  final status = calloc<RustCallStatus>();
  try {
    final result = callback(status);
    checkCallStatus(errorHandler ?? NullRustCallStatusErrorHandler(), status);
    return result;
  } finally {
    calloc.free(status);
  }
}

T rustCallWithLifter<T, F>(
  F Function(Pointer<RustCallStatus>) ffiCall,
  T Function(F) lifter, [
  UniffiRustCallStatusErrorHandler? errorHandler,
]) {
  final status = calloc<RustCallStatus>();
  try {
    final rawResult = ffiCall(status);
    checkCallStatus(errorHandler ?? NullRustCallStatusErrorHandler(), status);
    return lifter(rawResult);
  } finally {
    calloc.free(status);
  }
}

class NullRustCallStatusErrorHandler extends UniffiRustCallStatusErrorHandler {
  @override
  Exception lift(RustBuffer errorBuf) {
    errorBuf.free();
    return UniffiInternalError.panicked("Unexpected CALL_ERROR");
  }
}

abstract class UniffiRustCallStatusErrorHandler {
  Exception lift(RustBuffer errorBuf);
}

final class RustBuffer extends Struct {
  @Uint64()
  external int capacity;
  @Uint64()
  external int len;
  external Pointer<Uint8> data;
  static RustBuffer alloc(int size) {
    return rustCall(
      (status) => ffi_lexe_bot_client_rustbuffer_alloc(size, status),
    );
  }

  static RustBuffer fromBytes(ForeignBytes bytes) {
    return rustCall(
      (status) => ffi_lexe_bot_client_rustbuffer_from_bytes(bytes, status),
    );
  }

  void free() {
    rustCall((status) => ffi_lexe_bot_client_rustbuffer_free(this, status));
  }

  RustBuffer reserve(int additionalCapacity) {
    return rustCall(
      (status) => ffi_lexe_bot_client_rustbuffer_reserve(
        this,
        additionalCapacity,
        status,
      ),
    );
  }

  Uint8List asUint8List() {
    final dataList = data.asTypedList(len);
    final byteData = ByteData.sublistView(dataList);
    return Uint8List.view(byteData.buffer);
  }

  @override
  String toString() {
    return "RustBuffer{capacity: \$capacity, len: \$len, data: \$data}";
  }
}

RustBuffer toRustBuffer(Uint8List data) {
  final length = data.length;
  final Pointer<Uint8> frameData = calloc<Uint8>(length);
  final pointerList = frameData.asTypedList(length);
  pointerList.setAll(0, data);
  final bytes = calloc<ForeignBytes>();
  bytes.ref.len = length;
  bytes.ref.data = frameData;
  return RustBuffer.fromBytes(bytes.ref);
}

final class ForeignBytes extends Struct {
  @Int32()
  external int len;
  external Pointer<Uint8> data;
  void free() {
    calloc.free(data);
  }
}

class LiftRetVal<T> {
  final T value;
  final int bytesRead;
  const LiftRetVal(this.value, this.bytesRead);
  LiftRetVal<T> copyWithOffset(int offset) {
    return LiftRetVal(value, bytesRead + offset);
  }
}

abstract class FfiConverter<D, F> {
  const FfiConverter();
  D lift(F value);
  F lower(D value);
  D read(ByteData buffer, int offset);
  void write(D value, ByteData buffer, int offset);
  int size(D value);
}

mixin FfiConverterPrimitive<T> on FfiConverter<T, T> {
  @override
  T lift(T value) => value;
  @override
  T lower(T value) => value;
}
Uint8List createUint8ListFromInt(int value) {
  int length = value.bitLength ~/ 8 + 1;
  if (length != 4 && length != 8) {
    length = (value < 0x100000000) ? 4 : 8;
  }
  Uint8List uint8List = Uint8List(length);
  for (int i = length - 1; i >= 0; i--) {
    uint8List[i] = value & 0xFF;
    value >>= 8;
  }
  return uint8List;
}

class FfiConverterBool {
  static bool lift(int value) {
    return value == 1;
  }

  static int lower(bool value) {
    return value ? 1 : 0;
  }

  static LiftRetVal<bool> read(Uint8List buf) {
    return LiftRetVal(FfiConverterBool.lift(buf.first), 1);
  }

  static RustBuffer lowerIntoRustBuffer(bool value) {
    return toRustBuffer(Uint8List.fromList([FfiConverterBool.lower(value)]));
  }

  static int allocationSize([bool value = false]) {
    return 1;
  }

  static int write(bool value, Uint8List buf) {
    buf.setAll(0, [value ? 1 : 0]);
    return allocationSize();
  }
}

class FfiConverterDouble64 {
  static double lift(double value) => value;
  static LiftRetVal<double> read(Uint8List buf) {
    return LiftRetVal(
      buf.buffer.asByteData(buf.offsetInBytes).getFloat64(0),
      8,
    );
  }

  static double lower(double value) => value;
  static int allocationSize([double value = 0]) {
    return 8;
  }

  static int write(double value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setFloat64(0, value);
    return FfiConverterDouble64.allocationSize();
  }
}

class FfiConverterInt32 {
  static int lift(int value) => value;
  static LiftRetVal<int> read(Uint8List buf) {
    return LiftRetVal(buf.buffer.asByteData(buf.offsetInBytes).getInt32(0), 4);
  }

  static int lower(int value) {
    if (value < -2147483648 || value > 2147483647) {
      throw ArgumentError("Value out of range for i32: " + value.toString());
    }
    return value;
  }

  static int allocationSize([int value = 0]) {
    return 4;
  }

  static int write(int value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, lower(value));
    return 4;
  }
}

class FfiConverterInt64 {
  static int lift(int value) => value;
  static LiftRetVal<int> read(Uint8List buf) {
    return LiftRetVal(buf.buffer.asByteData(buf.offsetInBytes).getInt64(0), 8);
  }

  static int lower(int value) {
    if (value < -9223372036854775808 || value > 9223372036854775807) {
      throw ArgumentError("Value out of range for i64: " + value.toString());
    }
    return value;
  }

  static int allocationSize([int value = 0]) {
    return 8;
  }

  static int write(int value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt64(0, lower(value));
    return 8;
  }
}

class FfiConverterOptionalAccountDeletion {
  static AccountDeletion? lift(RustBuffer buf) {
    return FfiConverterOptionalAccountDeletion.read(buf.asUint8List()).value;
  }

  static LiftRetVal<AccountDeletion?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterAccountDeletion.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<AccountDeletion?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([AccountDeletion? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterAccountDeletion.allocationSize(value) + 1;
  }

  static RustBuffer lower(AccountDeletion? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalAccountDeletion.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalAccountDeletion.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(AccountDeletion? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterAccountDeletion.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalAllowanceView {
  static AllowanceView? lift(RustBuffer buf) {
    return FfiConverterOptionalAllowanceView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<AllowanceView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterAllowanceView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<AllowanceView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([AllowanceView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterAllowanceView.allocationSize(value) + 1;
  }

  static RustBuffer lower(AllowanceView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalAllowanceView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalAllowanceView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(AllowanceView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterAllowanceView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalAttachState {
  static AttachState? lift(RustBuffer buf) {
    return FfiConverterOptionalAttachState.read(buf.asUint8List()).value;
  }

  static LiftRetVal<AttachState?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterAttachState.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<AttachState?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([AttachState? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterAttachState.allocationSize(value) + 1;
  }

  static RustBuffer lower(AttachState? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalAttachState.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalAttachState.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(AttachState? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterAttachState.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalAttachmentView {
  static AttachmentView? lift(RustBuffer buf) {
    return FfiConverterOptionalAttachmentView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<AttachmentView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterAttachmentView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<AttachmentView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([AttachmentView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterAttachmentView.allocationSize(value) + 1;
  }

  static RustBuffer lower(AttachmentView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalAttachmentView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalAttachmentView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(AttachmentView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterAttachmentView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalBool {
  static bool? lift(RustBuffer buf) {
    return FfiConverterOptionalBool.read(buf.asUint8List()).value;
  }

  static LiftRetVal<bool?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterBool.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<bool?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([bool? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterBool.allocationSize(value) + 1;
  }

  static RustBuffer lower(bool? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalBool.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalBool.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(bool? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterBool.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalBranches {
  static Branches? lift(RustBuffer buf) {
    return FfiConverterOptionalBranches.read(buf.asUint8List()).value;
  }

  static LiftRetVal<Branches?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterBranches.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<Branches?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([Branches? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterBranches.allocationSize(value) + 1;
  }

  static RustBuffer lower(Branches? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalBranches.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalBranches.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(Branches? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterBranches.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalChangeView {
  static ChangeView? lift(RustBuffer buf) {
    return FfiConverterOptionalChangeView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ChangeView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterChangeView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<ChangeView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([ChangeView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterChangeView.allocationSize(value) + 1;
  }

  static RustBuffer lower(ChangeView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalChangeView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalChangeView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(ChangeView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterChangeView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalChatView {
  static ChatView? lift(RustBuffer buf) {
    return FfiConverterOptionalChatView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ChatView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterChatView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<ChatView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([ChatView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterChatView.allocationSize(value) + 1;
  }

  static RustBuffer lower(ChatView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalChatView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalChatView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(ChatView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterChatView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalComebackView {
  static ComebackView? lift(RustBuffer buf) {
    return FfiConverterOptionalComebackView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ComebackView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterComebackView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<ComebackView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([ComebackView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterComebackView.allocationSize(value) + 1;
  }

  static RustBuffer lower(ComebackView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalComebackView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalComebackView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(ComebackView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterComebackView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalConnectFlowView {
  static ConnectFlowView? lift(RustBuffer buf) {
    return FfiConverterOptionalConnectFlowView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ConnectFlowView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterConnectFlowView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<ConnectFlowView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([ConnectFlowView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterConnectFlowView.allocationSize(value) + 1;
  }

  static RustBuffer lower(ConnectFlowView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalConnectFlowView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalConnectFlowView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(ConnectFlowView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterConnectFlowView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalConnectView {
  static ConnectView? lift(RustBuffer buf) {
    return FfiConverterOptionalConnectView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ConnectView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterConnectView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<ConnectView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([ConnectView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterConnectView.allocationSize(value) + 1;
  }

  static RustBuffer lower(ConnectView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalConnectView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalConnectView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(ConnectView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterConnectView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalConnectableView {
  static ConnectableView? lift(RustBuffer buf) {
    return FfiConverterOptionalConnectableView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ConnectableView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterConnectableView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<ConnectableView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([ConnectableView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterConnectableView.allocationSize(value) + 1;
  }

  static RustBuffer lower(ConnectableView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalConnectableView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalConnectableView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(ConnectableView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterConnectableView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalConnectionProvider {
  static ConnectionProvider? lift(RustBuffer buf) {
    return FfiConverterOptionalConnectionProvider.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ConnectionProvider?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterConnectionProvider.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<ConnectionProvider?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([ConnectionProvider? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterConnectionProvider.allocationSize(value) + 1;
  }

  static RustBuffer lower(ConnectionProvider? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalConnectionProvider.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalConnectionProvider.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(ConnectionProvider? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterConnectionProvider.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalCreditHistoryView {
  static CreditHistoryView? lift(RustBuffer buf) {
    return FfiConverterOptionalCreditHistoryView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<CreditHistoryView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterCreditHistoryView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<CreditHistoryView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([CreditHistoryView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterCreditHistoryView.allocationSize(value) + 1;
  }

  static RustBuffer lower(CreditHistoryView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalCreditHistoryView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalCreditHistoryView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(CreditHistoryView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterCreditHistoryView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalCreditsView {
  static CreditsView? lift(RustBuffer buf) {
    return FfiConverterOptionalCreditsView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<CreditsView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterCreditsView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<CreditsView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([CreditsView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterCreditsView.allocationSize(value) + 1;
  }

  static RustBuffer lower(CreditsView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalCreditsView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalCreditsView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(CreditsView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterCreditsView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalDeletionState {
  static DeletionState? lift(RustBuffer buf) {
    return FfiConverterOptionalDeletionState.read(buf.asUint8List()).value;
  }

  static LiftRetVal<DeletionState?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterDeletionState.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<DeletionState?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([DeletionState? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterDeletionState.allocationSize(value) + 1;
  }

  static RustBuffer lower(DeletionState? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalDeletionState.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalDeletionState.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(DeletionState? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterDeletionState.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalDeletionView {
  static DeletionView? lift(RustBuffer buf) {
    return FfiConverterOptionalDeletionView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<DeletionView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterDeletionView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<DeletionView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([DeletionView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterDeletionView.allocationSize(value) + 1;
  }

  static RustBuffer lower(DeletionView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalDeletionView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalDeletionView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(DeletionView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterDeletionView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalDiskView {
  static DiskView? lift(RustBuffer buf) {
    return FfiConverterOptionalDiskView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<DiskView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterDiskView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<DiskView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([DiskView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterDiskView.allocationSize(value) + 1;
  }

  static RustBuffer lower(DiskView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalDiskView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalDiskView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(DiskView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterDiskView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalDiskWarningView {
  static DiskWarningView? lift(RustBuffer buf) {
    return FfiConverterOptionalDiskWarningView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<DiskWarningView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterDiskWarningView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<DiskWarningView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([DiskWarningView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterDiskWarningView.allocationSize(value) + 1;
  }

  static RustBuffer lower(DiskWarningView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalDiskWarningView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalDiskWarningView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(DiskWarningView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterDiskWarningView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalDouble64 {
  static double? lift(RustBuffer buf) {
    return FfiConverterOptionalDouble64.read(buf.asUint8List()).value;
  }

  static LiftRetVal<double?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterDouble64.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<double?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([double? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterDouble64.allocationSize(value) + 1;
  }

  static RustBuffer lower(double? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalDouble64.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalDouble64.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(double? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterDouble64.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalDrawnFrom {
  static DrawnFrom? lift(RustBuffer buf) {
    return FfiConverterOptionalDrawnFrom.read(buf.asUint8List()).value;
  }

  static LiftRetVal<DrawnFrom?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterDrawnFrom.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<DrawnFrom?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([DrawnFrom? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterDrawnFrom.allocationSize(value) + 1;
  }

  static RustBuffer lower(DrawnFrom? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalDrawnFrom.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalDrawnFrom.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(DrawnFrom? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterDrawnFrom.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalEmailChange {
  static EmailChange? lift(RustBuffer buf) {
    return FfiConverterOptionalEmailChange.read(buf.asUint8List()).value;
  }

  static LiftRetVal<EmailChange?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterEmailChange.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<EmailChange?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([EmailChange? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterEmailChange.allocationSize(value) + 1;
  }

  static RustBuffer lower(EmailChange? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalEmailChange.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalEmailChange.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(EmailChange? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterEmailChange.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalEnclaveCheckView {
  static EnclaveCheckView? lift(RustBuffer buf) {
    return FfiConverterOptionalEnclaveCheckView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<EnclaveCheckView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterEnclaveCheckView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<EnclaveCheckView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([EnclaveCheckView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterEnclaveCheckView.allocationSize(value) + 1;
  }

  static RustBuffer lower(EnclaveCheckView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalEnclaveCheckView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalEnclaveCheckView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(EnclaveCheckView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterEnclaveCheckView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalEnclavesView {
  static EnclavesView? lift(RustBuffer buf) {
    return FfiConverterOptionalEnclavesView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<EnclavesView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterEnclavesView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<EnclavesView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([EnclavesView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterEnclavesView.allocationSize(value) + 1;
  }

  static RustBuffer lower(EnclavesView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalEnclavesView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalEnclavesView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(EnclavesView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterEnclavesView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalErrorView {
  static ErrorView? lift(RustBuffer buf) {
    return FfiConverterOptionalErrorView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ErrorView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterErrorView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<ErrorView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([ErrorView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterErrorView.allocationSize(value) + 1;
  }

  static RustBuffer lower(ErrorView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalErrorView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalErrorView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(ErrorView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterErrorView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalFailedCheckView {
  static FailedCheckView? lift(RustBuffer buf) {
    return FfiConverterOptionalFailedCheckView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<FailedCheckView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterFailedCheckView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<FailedCheckView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([FailedCheckView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterFailedCheckView.allocationSize(value) + 1;
  }

  static RustBuffer lower(FailedCheckView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalFailedCheckView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalFailedCheckView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(FailedCheckView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterFailedCheckView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalFileView {
  static FileView? lift(RustBuffer buf) {
    return FfiConverterOptionalFileView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<FileView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterFileView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<FileView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([FileView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterFileView.allocationSize(value) + 1;
  }

  static RustBuffer lower(FileView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalFileView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalFileView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(FileView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterFileView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalFolderView {
  static FolderView? lift(RustBuffer buf) {
    return FfiConverterOptionalFolderView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<FolderView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterFolderView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<FolderView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([FolderView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterFolderView.allocationSize(value) + 1;
  }

  static RustBuffer lower(FolderView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalFolderView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalFolderView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(FolderView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterFolderView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalHomeUpdate {
  static HomeUpdate? lift(RustBuffer buf) {
    return FfiConverterOptionalHomeUpdate.read(buf.asUint8List()).value;
  }

  static LiftRetVal<HomeUpdate?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterHomeUpdate.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<HomeUpdate?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([HomeUpdate? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterHomeUpdate.allocationSize(value) + 1;
  }

  static RustBuffer lower(HomeUpdate? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalHomeUpdate.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalHomeUpdate.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(HomeUpdate? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterHomeUpdate.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalInt32 {
  static int? lift(RustBuffer buf) {
    return FfiConverterOptionalInt32.read(buf.asUint8List()).value;
  }

  static LiftRetVal<int?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterInt32.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<int?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([int? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterInt32.allocationSize(value) + 1;
  }

  static RustBuffer lower(int? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalInt32.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalInt32.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(int? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterInt32.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalMissedView {
  static MissedView? lift(RustBuffer buf) {
    return FfiConverterOptionalMissedView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<MissedView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterMissedView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<MissedView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([MissedView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterMissedView.allocationSize(value) + 1;
  }

  static RustBuffer lower(MissedView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalMissedView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalMissedView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(MissedView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterMissedView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalModelPriceView {
  static ModelPriceView? lift(RustBuffer buf) {
    return FfiConverterOptionalModelPriceView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ModelPriceView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterModelPriceView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<ModelPriceView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([ModelPriceView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterModelPriceView.allocationSize(value) + 1;
  }

  static RustBuffer lower(ModelPriceView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalModelPriceView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalModelPriceView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(ModelPriceView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterModelPriceView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalNwcWallet {
  static NwcWallet? lift(RustBuffer buf) {
    return FfiConverterOptionalNwcWallet.read(buf.asUint8List()).value;
  }

  static LiftRetVal<NwcWallet?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterNwcWallet.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<NwcWallet?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([NwcWallet? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterNwcWallet.allocationSize(value) + 1;
  }

  static RustBuffer lower(NwcWallet? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalNwcWallet.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalNwcWallet.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(NwcWallet? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterNwcWallet.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalPassedCheckView {
  static PassedCheckView? lift(RustBuffer buf) {
    return FfiConverterOptionalPassedCheckView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<PassedCheckView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterPassedCheckView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<PassedCheckView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([PassedCheckView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterPassedCheckView.allocationSize(value) + 1;
  }

  static RustBuffer lower(PassedCheckView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalPassedCheckView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalPassedCheckView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(PassedCheckView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterPassedCheckView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalPaymentView {
  static PaymentView? lift(RustBuffer buf) {
    return FfiConverterOptionalPaymentView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<PaymentView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterPaymentView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<PaymentView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([PaymentView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterPaymentView.allocationSize(value) + 1;
  }

  static RustBuffer lower(PaymentView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalPaymentView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalPaymentView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(PaymentView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterPaymentView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalPeriodView {
  static PeriodView? lift(RustBuffer buf) {
    return FfiConverterOptionalPeriodView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<PeriodView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterPeriodView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<PeriodView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([PeriodView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterPeriodView.allocationSize(value) + 1;
  }

  static RustBuffer lower(PeriodView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalPeriodView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalPeriodView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(PeriodView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterPeriodView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalPlanRenewal {
  static PlanRenewal? lift(RustBuffer buf) {
    return FfiConverterOptionalPlanRenewal.read(buf.asUint8List()).value;
  }

  static LiftRetVal<PlanRenewal?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterPlanRenewal.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<PlanRenewal?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([PlanRenewal? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterPlanRenewal.allocationSize(value) + 1;
  }

  static RustBuffer lower(PlanRenewal? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalPlanRenewal.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalPlanRenewal.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(PlanRenewal? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterPlanRenewal.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalPlanView {
  static PlanView? lift(RustBuffer buf) {
    return FfiConverterOptionalPlanView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<PlanView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterPlanView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<PlanView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([PlanView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterPlanView.allocationSize(value) + 1;
  }

  static RustBuffer lower(PlanView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalPlanView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalPlanView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(PlanView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterPlanView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalPortalView {
  static PortalView? lift(RustBuffer buf) {
    return FfiConverterOptionalPortalView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<PortalView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterPortalView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<PortalView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([PortalView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterPortalView.allocationSize(value) + 1;
  }

  static RustBuffer lower(PortalView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalPortalView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalPortalView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(PortalView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterPortalView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalProofView {
  static ProofView? lift(RustBuffer buf) {
    return FfiConverterOptionalProofView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ProofView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterProofView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<ProofView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([ProofView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterProofView.allocationSize(value) + 1;
  }

  static RustBuffer lower(ProofView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalProofView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalProofView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(ProofView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterProofView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalQrCode {
  static QrCode? lift(RustBuffer buf) {
    return FfiConverterOptionalQrCode.read(buf.asUint8List()).value;
  }

  static LiftRetVal<QrCode?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterQrCode.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<QrCode?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([QrCode? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterQrCode.allocationSize(value) + 1;
  }

  static RustBuffer lower(QrCode? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalQrCode.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalQrCode.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(QrCode? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterQrCode.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalRecoveryChange {
  static RecoveryChange? lift(RustBuffer buf) {
    return FfiConverterOptionalRecoveryChange.read(buf.asUint8List()).value;
  }

  static LiftRetVal<RecoveryChange?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterRecoveryChange.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<RecoveryChange?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([RecoveryChange? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterRecoveryChange.allocationSize(value) + 1;
  }

  static RustBuffer lower(RecoveryChange? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalRecoveryChange.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalRecoveryChange.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(RecoveryChange? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterRecoveryChange.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalReleaseLogView {
  static ReleaseLogView? lift(RustBuffer buf) {
    return FfiConverterOptionalReleaseLogView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ReleaseLogView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterReleaseLogView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<ReleaseLogView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([ReleaseLogView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterReleaseLogView.allocationSize(value) + 1;
  }

  static RustBuffer lower(ReleaseLogView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalReleaseLogView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalReleaseLogView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(ReleaseLogView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterReleaseLogView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalReleaseView {
  static ReleaseView? lift(RustBuffer buf) {
    return FfiConverterOptionalReleaseView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ReleaseView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterReleaseView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<ReleaseView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([ReleaseView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterReleaseView.allocationSize(value) + 1;
  }

  static RustBuffer lower(ReleaseView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalReleaseView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalReleaseView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(ReleaseView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterReleaseView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalRenewsBy {
  static RenewsBy? lift(RustBuffer buf) {
    return FfiConverterOptionalRenewsBy.read(buf.asUint8List()).value;
  }

  static LiftRetVal<RenewsBy?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterRenewsBy.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<RenewsBy?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([RenewsBy? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterRenewsBy.allocationSize(value) + 1;
  }

  static RustBuffer lower(RenewsBy? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalRenewsBy.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalRenewsBy.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(RenewsBy? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterRenewsBy.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalRoutineRef {
  static RoutineRef? lift(RustBuffer buf) {
    return FfiConverterOptionalRoutineRef.read(buf.asUint8List()).value;
  }

  static LiftRetVal<RoutineRef?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterRoutineRef.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<RoutineRef?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([RoutineRef? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterRoutineRef.allocationSize(value) + 1;
  }

  static RustBuffer lower(RoutineRef? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalRoutineRef.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalRoutineRef.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(RoutineRef? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterRoutineRef.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalSandboxView {
  static SandboxView? lift(RustBuffer buf) {
    return FfiConverterOptionalSandboxView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<SandboxView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterSandboxView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<SandboxView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([SandboxView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterSandboxView.allocationSize(value) + 1;
  }

  static RustBuffer lower(SandboxView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalSandboxView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalSandboxView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(SandboxView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterSandboxView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalSecret {
  static Secret? lift(RustBuffer buf) {
    return FfiConverterOptionalSecret.read(buf.asUint8List()).value;
  }

  static LiftRetVal<Secret?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterSecret.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<Secret?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([Secret? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterSecret.allocationSize(value) + 1;
  }

  static RustBuffer lower(Secret? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalSecret.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalSecret.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(Secret? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterSecret.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalSecretChangeView {
  static SecretChangeView? lift(RustBuffer buf) {
    return FfiConverterOptionalSecretChangeView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<SecretChangeView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterSecretChangeView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<SecretChangeView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([SecretChangeView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterSecretChangeView.allocationSize(value) + 1;
  }

  static RustBuffer lower(SecretChangeView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalSecretChangeView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalSecretChangeView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(SecretChangeView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterSecretChangeView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalSecretFieldView {
  static SecretFieldView? lift(RustBuffer buf) {
    return FfiConverterOptionalSecretFieldView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<SecretFieldView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterSecretFieldView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<SecretFieldView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([SecretFieldView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterSecretFieldView.allocationSize(value) + 1;
  }

  static RustBuffer lower(SecretFieldView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalSecretFieldView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalSecretFieldView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(SecretFieldView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterSecretFieldView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalSequenceExcerptSpan {
  static List<ExcerptSpan>? lift(RustBuffer buf) {
    return FfiConverterOptionalSequenceExcerptSpan.read(
      buf.asUint8List(),
    ).value;
  }

  static LiftRetVal<List<ExcerptSpan>?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterSequenceExcerptSpan.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<List<ExcerptSpan>?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([List<ExcerptSpan>? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterSequenceExcerptSpan.allocationSize(value) + 1;
  }

  static RustBuffer lower(List<ExcerptSpan>? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalSequenceExcerptSpan.allocationSize(
      value,
    );
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalSequenceExcerptSpan.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(List<ExcerptSpan>? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterSequenceExcerptSpan.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalSequenceMdBlock {
  static List<MdBlock>? lift(RustBuffer buf) {
    return FfiConverterOptionalSequenceMdBlock.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<MdBlock>?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterSequenceMdBlock.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<List<MdBlock>?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([List<MdBlock>? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterSequenceMdBlock.allocationSize(value) + 1;
  }

  static RustBuffer lower(List<MdBlock>? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalSequenceMdBlock.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalSequenceMdBlock.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(List<MdBlock>? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterSequenceMdBlock.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalSequenceString {
  static List<String>? lift(RustBuffer buf) {
    return FfiConverterOptionalSequenceString.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<String>?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterSequenceString.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<List<String>?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([List<String>? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterSequenceString.allocationSize(value) + 1;
  }

  static RustBuffer lower(List<String>? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalSequenceString.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalSequenceString.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(List<String>? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterSequenceString.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalSettingsView {
  static SettingsView? lift(RustBuffer buf) {
    return FfiConverterOptionalSettingsView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<SettingsView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterSettingsView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<SettingsView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([SettingsView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterSettingsView.allocationSize(value) + 1;
  }

  static RustBuffer lower(SettingsView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalSettingsView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalSettingsView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(SettingsView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterSettingsView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalString {
  static String? lift(RustBuffer buf) {
    return FfiConverterOptionalString.read(buf.asUint8List()).value;
  }

  static LiftRetVal<String?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterString.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<String?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([String? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterString.allocationSize(value) + 1;
  }

  static RustBuffer lower(String? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalString.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalString.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(String? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterString.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalUInt32 {
  static int? lift(RustBuffer buf) {
    return FfiConverterOptionalUInt32.read(buf.asUint8List()).value;
  }

  static LiftRetVal<int?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterUInt32.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<int?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([int? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterUInt32.allocationSize(value) + 1;
  }

  static RustBuffer lower(int? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalUInt32.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalUInt32.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(int? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterUInt32.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalUInt64 {
  static int? lift(RustBuffer buf) {
    return FfiConverterOptionalUInt64.read(buf.asUint8List()).value;
  }

  static LiftRetVal<int?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterUInt64.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<int?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([int? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterUInt64.allocationSize(value) + 1;
  }

  static RustBuffer lower(int? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalUInt64.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalUInt64.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(int? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterUInt64.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalWaitingView {
  static WaitingView? lift(RustBuffer buf) {
    return FfiConverterOptionalWaitingView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<WaitingView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterWaitingView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<WaitingView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([WaitingView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterWaitingView.allocationSize(value) + 1;
  }

  static RustBuffer lower(WaitingView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalWaitingView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalWaitingView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(WaitingView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterWaitingView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalWalletView {
  static WalletView? lift(RustBuffer buf) {
    return FfiConverterOptionalWalletView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<WalletView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterWalletView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<WalletView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([WalletView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterWalletView.allocationSize(value) + 1;
  }

  static RustBuffer lower(WalletView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalWalletView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalWalletView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(WalletView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterWalletView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalWhyOut {
  static WhyOut? lift(RustBuffer buf) {
    return FfiConverterOptionalWhyOut.read(buf.asUint8List()).value;
  }

  static LiftRetVal<WhyOut?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterWhyOut.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<WhyOut?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([WhyOut? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterWhyOut.allocationSize(value) + 1;
  }

  static RustBuffer lower(WhyOut? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalWhyOut.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalWhyOut.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(WhyOut? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterWhyOut.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

class FfiConverterOptionalZoneView {
  static ZoneView? lift(RustBuffer buf) {
    return FfiConverterOptionalZoneView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ZoneView?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterZoneView.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<ZoneView?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([ZoneView? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterZoneView.allocationSize(value) + 1;
  }

  static RustBuffer lower(ZoneView? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalZoneView.allocationSize(value);
    final Pointer<Uint8> frameData = calloc<Uint8>(length);
    final buf = frameData.asTypedList(length);
    FfiConverterOptionalZoneView.write(value, buf);
    final bytes = calloc<ForeignBytes>();
    bytes.ref.len = length;
    bytes.ref.data = frameData;
    return RustBuffer.fromBytes(bytes.ref);
  }

  static int write(ZoneView? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterZoneView.write(
          value,
          Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
        ) +
        1;
  }
}

typedef Secret = String;
typedef FfiConverterSecret = FfiConverterString;

class FfiConverterSequenceAlign {
  static List<Align> lift(RustBuffer buf) {
    return FfiConverterSequenceAlign.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<Align>> read(Uint8List buf) {
    List<Align> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterAlign.read(Uint8List.view(buf.buffer, offset));
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<Align> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterAlign.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<Align> value) {
    return value
            .map((l) => FfiConverterAlign.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<Align> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceAttachmentView {
  static List<AttachmentView> lift(RustBuffer buf) {
    return FfiConverterSequenceAttachmentView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<AttachmentView>> read(Uint8List buf) {
    List<AttachmentView> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterAttachmentView.read(
        Uint8List.view(buf.buffer, offset),
      );
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<AttachmentView> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterAttachmentView.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<AttachmentView> value) {
    return value
            .map((l) => FfiConverterAttachmentView.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<AttachmentView> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceBlock {
  static List<Block> lift(RustBuffer buf) {
    return FfiConverterSequenceBlock.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<Block>> read(Uint8List buf) {
    List<Block> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterBlock.read(Uint8List.view(buf.buffer, offset));
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<Block> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterBlock.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<Block> value) {
    return value
            .map((l) => FfiConverterBlock.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<Block> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceBool {
  static List<bool> lift(RustBuffer buf) {
    return FfiConverterSequenceBool.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<bool>> read(Uint8List buf) {
    List<bool> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterBool.read(Uint8List.view(buf.buffer, offset));
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<bool> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterBool.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<bool> value) {
    return value
            .map((l) => FfiConverterBool.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<bool> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceChatSummary {
  static List<ChatSummary> lift(RustBuffer buf) {
    return FfiConverterSequenceChatSummary.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<ChatSummary>> read(Uint8List buf) {
    List<ChatSummary> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterChatSummary.read(
        Uint8List.view(buf.buffer, offset),
      );
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<ChatSummary> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterChatSummary.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<ChatSummary> value) {
    return value
            .map((l) => FfiConverterChatSummary.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<ChatSummary> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceConnectableProvider {
  static List<ConnectableProvider> lift(RustBuffer buf) {
    return FfiConverterSequenceConnectableProvider.read(
      buf.asUint8List(),
    ).value;
  }

  static LiftRetVal<List<ConnectableProvider>> read(Uint8List buf) {
    List<ConnectableProvider> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterConnectableProvider.read(
        Uint8List.view(buf.buffer, offset),
      );
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<ConnectableProvider> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterConnectableProvider.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<ConnectableProvider> value) {
    return value
            .map((l) => FfiConverterConnectableProvider.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<ConnectableProvider> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceConnectionView {
  static List<ConnectionView> lift(RustBuffer buf) {
    return FfiConverterSequenceConnectionView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<ConnectionView>> read(Uint8List buf) {
    List<ConnectionView> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterConnectionView.read(
        Uint8List.view(buf.buffer, offset),
      );
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<ConnectionView> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterConnectionView.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<ConnectionView> value) {
    return value
            .map((l) => FfiConverterConnectionView.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<ConnectionView> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceCountryView {
  static List<CountryView> lift(RustBuffer buf) {
    return FfiConverterSequenceCountryView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<CountryView>> read(Uint8List buf) {
    List<CountryView> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterCountryView.read(
        Uint8List.view(buf.buffer, offset),
      );
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<CountryView> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterCountryView.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<CountryView> value) {
    return value
            .map((l) => FfiConverterCountryView.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<CountryView> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceCreditEntryView {
  static List<CreditEntryView> lift(RustBuffer buf) {
    return FfiConverterSequenceCreditEntryView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<CreditEntryView>> read(Uint8List buf) {
    List<CreditEntryView> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterCreditEntryView.read(
        Uint8List.view(buf.buffer, offset),
      );
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<CreditEntryView> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterCreditEntryView.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<CreditEntryView> value) {
    return value
            .map((l) => FfiConverterCreditEntryView.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<CreditEntryView> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceEarlierDepositView {
  static List<EarlierDepositView> lift(RustBuffer buf) {
    return FfiConverterSequenceEarlierDepositView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<EarlierDepositView>> read(Uint8List buf) {
    List<EarlierDepositView> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterEarlierDepositView.read(
        Uint8List.view(buf.buffer, offset),
      );
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<EarlierDepositView> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterEarlierDepositView.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<EarlierDepositView> value) {
    return value
            .map((l) => FfiConverterEarlierDepositView.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<EarlierDepositView> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceExcerptSpan {
  static List<ExcerptSpan> lift(RustBuffer buf) {
    return FfiConverterSequenceExcerptSpan.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<ExcerptSpan>> read(Uint8List buf) {
    List<ExcerptSpan> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterExcerptSpan.read(
        Uint8List.view(buf.buffer, offset),
      );
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<ExcerptSpan> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterExcerptSpan.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<ExcerptSpan> value) {
    return value
            .map((l) => FfiConverterExcerptSpan.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<ExcerptSpan> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceFileEntryView {
  static List<FileEntryView> lift(RustBuffer buf) {
    return FfiConverterSequenceFileEntryView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<FileEntryView>> read(Uint8List buf) {
    List<FileEntryView> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterFileEntryView.read(
        Uint8List.view(buf.buffer, offset),
      );
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<FileEntryView> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterFileEntryView.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<FileEntryView> value) {
    return value
            .map((l) => FfiConverterFileEntryView.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<FileEntryView> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceGrant {
  static List<Grant> lift(RustBuffer buf) {
    return FfiConverterSequenceGrant.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<Grant>> read(Uint8List buf) {
    List<Grant> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterGrant.read(Uint8List.view(buf.buffer, offset));
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<Grant> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterGrant.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<Grant> value) {
    return value
            .map((l) => FfiConverterGrant.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<Grant> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceHomeView {
  static List<HomeView> lift(RustBuffer buf) {
    return FfiConverterSequenceHomeView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<HomeView>> read(Uint8List buf) {
    List<HomeView> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterHomeView.read(Uint8List.view(buf.buffer, offset));
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<HomeView> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterHomeView.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<HomeView> value) {
    return value
            .map((l) => FfiConverterHomeView.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<HomeView> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceInline {
  static List<Inline> lift(RustBuffer buf) {
    return FfiConverterSequenceInline.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<Inline>> read(Uint8List buf) {
    List<Inline> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterInline.read(Uint8List.view(buf.buffer, offset));
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<Inline> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterInline.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<Inline> value) {
    return value
            .map((l) => FfiConverterInline.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<Inline> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceListItem {
  static List<ListItem> lift(RustBuffer buf) {
    return FfiConverterSequenceListItem.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<ListItem>> read(Uint8List buf) {
    List<ListItem> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterListItem.read(Uint8List.view(buf.buffer, offset));
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<ListItem> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterListItem.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<ListItem> value) {
    return value
            .map((l) => FfiConverterListItem.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<ListItem> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceMdBlock {
  static List<MdBlock> lift(RustBuffer buf) {
    return FfiConverterSequenceMdBlock.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<MdBlock>> read(Uint8List buf) {
    List<MdBlock> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterMdBlock.read(Uint8List.view(buf.buffer, offset));
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<MdBlock> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterMdBlock.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<MdBlock> value) {
    return value
            .map((l) => FfiConverterMdBlock.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<MdBlock> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceMeasurementView {
  static List<MeasurementView> lift(RustBuffer buf) {
    return FfiConverterSequenceMeasurementView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<MeasurementView>> read(Uint8List buf) {
    List<MeasurementView> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterMeasurementView.read(
        Uint8List.view(buf.buffer, offset),
      );
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<MeasurementView> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterMeasurementView.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<MeasurementView> value) {
    return value
            .map((l) => FfiConverterMeasurementView.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<MeasurementView> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceModelView {
  static List<ModelView> lift(RustBuffer buf) {
    return FfiConverterSequenceModelView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<ModelView>> read(Uint8List buf) {
    List<ModelView> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterModelView.read(
        Uint8List.view(buf.buffer, offset),
      );
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<ModelView> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterModelView.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<ModelView> value) {
    return value
            .map((l) => FfiConverterModelView.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<ModelView> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceOutputPart {
  static List<OutputPart> lift(RustBuffer buf) {
    return FfiConverterSequenceOutputPart.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<OutputPart>> read(Uint8List buf) {
    List<OutputPart> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterOutputPart.read(
        Uint8List.view(buf.buffer, offset),
      );
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<OutputPart> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterOutputPart.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<OutputPart> value) {
    return value
            .map((l) => FfiConverterOutputPart.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<OutputPart> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequencePayMethod {
  static List<PayMethod> lift(RustBuffer buf) {
    return FfiConverterSequencePayMethod.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<PayMethod>> read(Uint8List buf) {
    List<PayMethod> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterPayMethod.read(
        Uint8List.view(buf.buffer, offset),
      );
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<PayMethod> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterPayMethod.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<PayMethod> value) {
    return value
            .map((l) => FfiConverterPayMethod.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<PayMethod> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequencePictureView {
  static List<PictureView> lift(RustBuffer buf) {
    return FfiConverterSequencePictureView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<PictureView>> read(Uint8List buf) {
    List<PictureView> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterPictureView.read(
        Uint8List.view(buf.buffer, offset),
      );
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<PictureView> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterPictureView.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<PictureView> value) {
    return value
            .map((l) => FfiConverterPictureView.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<PictureView> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequencePlaceView {
  static List<PlaceView> lift(RustBuffer buf) {
    return FfiConverterSequencePlaceView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<PlaceView>> read(Uint8List buf) {
    List<PlaceView> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterPlaceView.read(
        Uint8List.view(buf.buffer, offset),
      );
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<PlaceView> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterPlaceView.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<PlaceView> value) {
    return value
            .map((l) => FfiConverterPlaceView.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<PlaceView> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceProductView {
  static List<ProductView> lift(RustBuffer buf) {
    return FfiConverterSequenceProductView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<ProductView>> read(Uint8List buf) {
    List<ProductView> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterProductView.read(
        Uint8List.view(buf.buffer, offset),
      );
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<ProductView> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterProductView.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<ProductView> value) {
    return value
            .map((l) => FfiConverterProductView.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<ProductView> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceRoutineView {
  static List<RoutineView> lift(RustBuffer buf) {
    return FfiConverterSequenceRoutineView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<RoutineView>> read(Uint8List buf) {
    List<RoutineView> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterRoutineView.read(
        Uint8List.view(buf.buffer, offset),
      );
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<RoutineView> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterRoutineView.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<RoutineView> value) {
    return value
            .map((l) => FfiConverterRoutineView.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<RoutineView> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceSearchHit {
  static List<SearchHit> lift(RustBuffer buf) {
    return FfiConverterSequenceSearchHit.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<SearchHit>> read(Uint8List buf) {
    List<SearchHit> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterSearchHit.read(
        Uint8List.view(buf.buffer, offset),
      );
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<SearchHit> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterSearchHit.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<SearchHit> value) {
    return value
            .map((l) => FfiConverterSearchHit.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<SearchHit> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceSecretUseView {
  static List<SecretUseView> lift(RustBuffer buf) {
    return FfiConverterSequenceSecretUseView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<SecretUseView>> read(Uint8List buf) {
    List<SecretUseView> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterSecretUseView.read(
        Uint8List.view(buf.buffer, offset),
      );
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<SecretUseView> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterSecretUseView.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<SecretUseView> value) {
    return value
            .map((l) => FfiConverterSecretUseView.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<SecretUseView> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceSecretView {
  static List<SecretView> lift(RustBuffer buf) {
    return FfiConverterSequenceSecretView.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<SecretView>> read(Uint8List buf) {
    List<SecretView> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterSecretView.read(
        Uint8List.view(buf.buffer, offset),
      );
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<SecretView> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterSecretView.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<SecretView> value) {
    return value
            .map((l) => FfiConverterSecretView.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<SecretView> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceSequenceInline {
  static List<List<Inline>> lift(RustBuffer buf) {
    return FfiConverterSequenceSequenceInline.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<List<Inline>>> read(Uint8List buf) {
    List<List<Inline>> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterSequenceInline.read(
        Uint8List.view(buf.buffer, offset),
      );
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<List<Inline>> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterSequenceInline.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<List<Inline>> value) {
    return value
            .map((l) => FfiConverterSequenceInline.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<List<Inline>> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceSequenceMdBlock {
  static List<List<MdBlock>> lift(RustBuffer buf) {
    return FfiConverterSequenceSequenceMdBlock.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<List<MdBlock>>> read(Uint8List buf) {
    List<List<MdBlock>> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterSequenceMdBlock.read(
        Uint8List.view(buf.buffer, offset),
      );
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<List<MdBlock>> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterSequenceMdBlock.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<List<MdBlock>> value) {
    return value
            .map((l) => FfiConverterSequenceMdBlock.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<List<MdBlock>> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceSequenceSequenceInline {
  static List<List<List<Inline>>> lift(RustBuffer buf) {
    return FfiConverterSequenceSequenceSequenceInline.read(
      buf.asUint8List(),
    ).value;
  }

  static LiftRetVal<List<List<List<Inline>>>> read(Uint8List buf) {
    List<List<List<Inline>>> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterSequenceSequenceInline.read(
        Uint8List.view(buf.buffer, offset),
      );
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<List<List<Inline>>> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterSequenceSequenceInline.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<List<List<Inline>>> value) {
    return value
            .map((l) => FfiConverterSequenceSequenceInline.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<List<List<Inline>>> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceSessionStep {
  static List<SessionStep> lift(RustBuffer buf) {
    return FfiConverterSequenceSessionStep.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<SessionStep>> read(Uint8List buf) {
    List<SessionStep> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterSessionStep.read(
        Uint8List.view(buf.buffer, offset),
      );
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<SessionStep> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterSessionStep.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<SessionStep> value) {
    return value
            .map((l) => FfiConverterSessionStep.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<SessionStep> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceString {
  static List<String> lift(RustBuffer buf) {
    return FfiConverterSequenceString.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<String>> read(Uint8List buf) {
    List<String> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterString.read(Uint8List.view(buf.buffer, offset));
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<String> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterString.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<String> value) {
    return value
            .map((l) => FfiConverterString.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<String> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterString {
  static String lift(RustBuffer buf) {
    return utf8.decoder.convert(buf.asUint8List());
  }

  static RustBuffer lower(String value) {
    return toRustBuffer(Utf8Encoder().convert(value));
  }

  static LiftRetVal<String> read(Uint8List buf) {
    final end = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0) + 4;
    return LiftRetVal(utf8.decoder.convert(buf, 4, end), end);
  }

  static int allocationSize([String value = ""]) {
    return utf8.encoder.convert(value).length + 4;
  }

  static int write(String value, Uint8List buf) {
    final list = utf8.encoder.convert(value);
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, list.length);
    buf.setAll(4, list);
    return list.length + 4;
  }
}

class FfiConverterUInt32 {
  static int lift(int value) => value;
  static LiftRetVal<int> read(Uint8List buf) {
    return LiftRetVal(buf.buffer.asByteData(buf.offsetInBytes).getUint32(0), 4);
  }

  static int lower(int value) {
    if (value < 0 || value > 4294967295) {
      throw ArgumentError("Value out of range for u32: " + value.toString());
    }
    return value;
  }

  static int allocationSize([int value = 0]) {
    return 4;
  }

  static int write(int value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setUint32(0, lower(value));
    return 4;
  }
}

class FfiConverterUInt64 {
  static int lift(int value) => value;
  static LiftRetVal<int> read(Uint8List buf) {
    return LiftRetVal(buf.buffer.asByteData(buf.offsetInBytes).getUint64(0), 8);
  }

  static int lower(int value) {
    if (value < 0) {
      throw ArgumentError("Value out of range for u64: " + value.toString());
    }
    return value;
  }

  static int allocationSize([int value = 0]) {
    return 8;
  }

  static int write(int value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setUint64(0, lower(value));
    return 8;
  }
}

class FfiConverterUInt8 {
  static int lift(int value) => value;
  static LiftRetVal<int> read(Uint8List buf) {
    return LiftRetVal(buf.buffer.asByteData(buf.offsetInBytes).getUint8(0), 1);
  }

  static int lower(int value) {
    if (value < 0 || value > 255) {
      throw ArgumentError("Value out of range for u8: " + value.toString());
    }
    return value;
  }

  static int allocationSize([int value = 0]) {
    return 1;
  }

  static int write(int value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setUint8(0, lower(value));
    return 1;
  }
}

class FfiConverterUint8List {
  static Uint8List lift(RustBuffer value) {
    return FfiConverterUint8List.read(value.asUint8List()).value;
  }

  static LiftRetVal<Uint8List> read(Uint8List buf) {
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final bytes = Uint8List.view(buf.buffer, buf.offsetInBytes + 4, length);
    return LiftRetVal(bytes, length + 4);
  }

  static RustBuffer lower(Uint8List value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int allocationSize([Uint8List? value]) {
    if (value == null) {
      return 4;
    }
    return 4 + value.length;
  }

  static int write(Uint8List value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    buf.setRange(4, 4 + value.length, value);
    return 4 + value.length;
  }
}

@pragma("vm:never-inline")
bool _uniffiDeepEquals(a, b) {
  if (a is List && b is List) {
    if (a.length != b.length) return false;
    for (var i = 0; i < a.length; i++) {
      if (!_uniffiDeepEquals(a[i], b[i])) return false;
    }
    return true;
  }
  if (a is Map && b is Map) {
    if (a.length != b.length) return false;
    for (final key in a.keys) {
      if (!b.containsKey(key)) return false;
      if (!_uniffiDeepEquals(a[key], b[key])) return false;
    }
    return true;
  }
  return a == b;
}

int _uniffiDeepHash(value) {
  if (value is List) {
    return value.fold(
      0,
      (hash, e) => (31 * hash + _uniffiDeepHash(e)) & 0x3fffffff,
    );
  }
  if (value is Map) {
    return value.entries.fold(
      0,
      (hash, e) =>
          (hash + (e.key.hashCode ^ _uniffiDeepHash(e.value))) & 0x3fffffff,
    );
  }
  return value.hashCode;
}

const int UNIFFI_RUST_FUTURE_POLL_READY = 0;
const int UNIFFI_RUST_FUTURE_POLL_MAYBE_READY = 1;
typedef UniffiRustFutureContinuationCallback = Void Function(Uint64, Int8);
final _uniffiRustFutureContinuationHandles = UniffiHandleMap<Completer<int>>();
Future<T> uniffiRustCallAsync<T, F>(
  Pointer<Void> Function() rustFutureFunc,
  void Function(
    Pointer<Void>,
    Pointer<NativeFunction<UniffiRustFutureContinuationCallback>>,
    Pointer<Void>,
  )
  pollFunc,
  F Function(Pointer<Void>, Pointer<RustCallStatus>) completeFunc,
  void Function(Pointer<Void>) freeFunc,
  T Function(F) liftFunc, [
  UniffiRustCallStatusErrorHandler? errorHandler,
]) async {
  final rustFuture = rustFutureFunc();
  final completer = Completer<int>();
  final handle = _uniffiRustFutureContinuationHandles.insert(completer);
  final callbackData = Pointer<Void>.fromAddress(handle);
  late final NativeCallable<UniffiRustFutureContinuationCallback> callback;
  void repoll() {
    pollFunc(rustFuture, callback.nativeFunction, callbackData);
  }

  void onResponse(int data, int pollResult) {
    if (pollResult == UNIFFI_RUST_FUTURE_POLL_READY) {
      final readyCompleter = _uniffiRustFutureContinuationHandles.maybeRemove(
        data,
      );
      if (readyCompleter != null && !readyCompleter.isCompleted) {
        readyCompleter.complete(pollResult);
      }
    } else if (pollResult == UNIFFI_RUST_FUTURE_POLL_MAYBE_READY) {
      repoll();
    } else {
      final errorCompleter = _uniffiRustFutureContinuationHandles.maybeRemove(
        data,
      );
      if (errorCompleter != null && !errorCompleter.isCompleted) {
        errorCompleter.completeError(
          UniffiInternalError.panicked(
            "Unexpected poll result from Rust future: \$pollResult",
          ),
        );
      }
    }
  }

  callback = NativeCallable<UniffiRustFutureContinuationCallback>.listener(
    onResponse,
  );
  try {
    repoll();
    await completer.future;
    final status = calloc<RustCallStatus>();
    try {
      final result = completeFunc(rustFuture, status);
      checkCallStatus(errorHandler ?? NullRustCallStatusErrorHandler(), status);
      return liftFunc(result);
    } finally {
      calloc.free(status);
    }
  } finally {
    callback.close();
    _uniffiRustFutureContinuationHandles.maybeRemove(handle);
    freeFunc(rustFuture);
  }
}

typedef UniffiForeignFutureFree = Void Function(Uint64);
typedef UniffiForeignFutureFreeDart = void Function(int);

class _UniffiForeignFutureState {
  bool cancelled = false;
}

final _uniffiForeignFutureHandleMap =
    UniffiHandleMap<_UniffiForeignFutureState>();
void _uniffiForeignFutureFree(int handle) {
  final state = _uniffiForeignFutureHandleMap.maybeRemove(handle);
  if (state != null) {
    state.cancelled = true;
  }
}

// ignore: unused_element
final _uniffiForeignFutureFreePointer =
    Pointer.fromFunction<UniffiForeignFutureFree>(_uniffiForeignFutureFree);

final class UniffiForeignFuture extends Struct {
  @Uint64()
  external int handle;
  external Pointer<NativeFunction<UniffiForeignFutureFree>> free;
}

class UniffiHandleMap<T> {
  final Map<int, T> _map = {};
  int _counter = 1;
  int insert(T obj) {
    final handle = _counter;
    _counter += 2;
    _map[handle] = obj;
    return handle;
  }

  T get(int handle) {
    final obj = _map[handle];
    if (obj == null) {
      throw UniffiInternalError(
        UniffiInternalError.unexpectedStaleHandle,
        "Handle not found",
      );
    }
    return obj;
  }

  T remove(int handle) {
    final obj = maybeRemove(handle);
    if (obj == null) {
      throw UniffiInternalError(
        UniffiInternalError.unexpectedStaleHandle,
        "Handle not found",
      );
    }
    return obj;
  }

  T? maybeRemove(int handle) {
    return _map.remove(handle);
  }
}

const _uniffiAssetId = "package:app_rs_dart/uniffi:lexe_bot_app_rs";
String creditWords({required int micro}) {
  return rustCallWithLifter(
    (status) => uniffi_lexe_bot_client_fn_func_credit_words(
      FfiConverterInt64.lower(micro),
      status,
    ),
    FfiConverterString.lift,
    null,
  );
}

String dollarWords({required int cents}) {
  return rustCallWithLifter(
    (status) => uniffi_lexe_bot_client_fn_func_dollar_words(
      FfiConverterInt64.lower(cents),
      status,
    ),
    FfiConverterString.lift,
    null,
  );
}

String topUpCreditWords({required int cents}) {
  return rustCallWithLifter(
    (status) => uniffi_lexe_bot_client_fn_func_top_up_credit_words(
      FfiConverterInt64.lower(cents),
      status,
    ),
    FfiConverterString.lift,
    null,
  );
}

QrCode? qrCode({required String data}) {
  return rustCallWithLifter(
    (status) => uniffi_lexe_bot_client_fn_func_qr_code(
      FfiConverterString.lower(data),
      status,
    ),
    FfiConverterOptionalQrCode.lift,
    null,
  );
}

List<CountryView> countries() {
  return rustCallWithLifter(
    (status) => uniffi_lexe_bot_client_fn_func_countries(status),
    FfiConverterSequenceCountryView.lift,
    null,
  );
}

ZoneView? zoneView({required String zone}) {
  return rustCallWithLifter(
    (status) => uniffi_lexe_bot_client_fn_func_zone_view(
      FfiConverterString.lower(zone),
      status,
    ),
    FfiConverterOptionalZoneView.lift,
    null,
  );
}

@Native<RustBuffer Function(Int64, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external RustBuffer uniffi_lexe_bot_client_fn_func_credit_words(
  int micro,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<RustBuffer Function(Int64, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external RustBuffer uniffi_lexe_bot_client_fn_func_dollar_words(
  int cents,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<RustBuffer Function(Int64, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external RustBuffer uniffi_lexe_bot_client_fn_func_top_up_credit_words(
  int cents,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<RustBuffer Function(RustBuffer, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external RustBuffer uniffi_lexe_bot_client_fn_func_qr_code(
  RustBuffer data,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<RustBuffer Function(Pointer<RustCallStatus>)>(assetId: _uniffiAssetId)
external RustBuffer uniffi_lexe_bot_client_fn_func_countries(
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<RustBuffer Function(RustBuffer, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external RustBuffer uniffi_lexe_bot_client_fn_func_zone_view(
  RustBuffer zone,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<RustBuffer Function(Uint64, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external RustBuffer ffi_lexe_bot_client_rustbuffer_alloc(
  int size,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<RustBuffer Function(ForeignBytes, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external RustBuffer ffi_lexe_bot_client_rustbuffer_from_bytes(
  ForeignBytes bytes,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<Void Function(RustBuffer, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external void ffi_lexe_bot_client_rustbuffer_free(
  RustBuffer buf,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<RustBuffer Function(RustBuffer, Uint64, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external RustBuffer ffi_lexe_bot_client_rustbuffer_reserve(
  RustBuffer buf,
  int additional,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<
  Void Function(
    Pointer<Void>,
    Pointer<NativeFunction<UniffiRustFutureContinuationCallback>>,
    Pointer<Void>,
  )
>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_poll_u8(
  Pointer<Void> handle,
  Pointer<NativeFunction<UniffiRustFutureContinuationCallback>> callback,
  Pointer<Void> callback_data,
);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_cancel_u8(Pointer<Void> handle);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_free_u8(Pointer<Void> handle);

@Native<Uint8 Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external int ffi_lexe_bot_client_rust_future_complete_u8(
  Pointer<Void> handle,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<
  Void Function(
    Pointer<Void>,
    Pointer<NativeFunction<UniffiRustFutureContinuationCallback>>,
    Pointer<Void>,
  )
>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_poll_i8(
  Pointer<Void> handle,
  Pointer<NativeFunction<UniffiRustFutureContinuationCallback>> callback,
  Pointer<Void> callback_data,
);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_cancel_i8(Pointer<Void> handle);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_free_i8(Pointer<Void> handle);

@Native<Int8 Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external int ffi_lexe_bot_client_rust_future_complete_i8(
  Pointer<Void> handle,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<
  Void Function(
    Pointer<Void>,
    Pointer<NativeFunction<UniffiRustFutureContinuationCallback>>,
    Pointer<Void>,
  )
>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_poll_u16(
  Pointer<Void> handle,
  Pointer<NativeFunction<UniffiRustFutureContinuationCallback>> callback,
  Pointer<Void> callback_data,
);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_cancel_u16(Pointer<Void> handle);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_free_u16(Pointer<Void> handle);

@Native<Uint16 Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external int ffi_lexe_bot_client_rust_future_complete_u16(
  Pointer<Void> handle,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<
  Void Function(
    Pointer<Void>,
    Pointer<NativeFunction<UniffiRustFutureContinuationCallback>>,
    Pointer<Void>,
  )
>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_poll_i16(
  Pointer<Void> handle,
  Pointer<NativeFunction<UniffiRustFutureContinuationCallback>> callback,
  Pointer<Void> callback_data,
);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_cancel_i16(Pointer<Void> handle);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_free_i16(Pointer<Void> handle);

@Native<Int16 Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external int ffi_lexe_bot_client_rust_future_complete_i16(
  Pointer<Void> handle,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<
  Void Function(
    Pointer<Void>,
    Pointer<NativeFunction<UniffiRustFutureContinuationCallback>>,
    Pointer<Void>,
  )
>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_poll_u32(
  Pointer<Void> handle,
  Pointer<NativeFunction<UniffiRustFutureContinuationCallback>> callback,
  Pointer<Void> callback_data,
);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_cancel_u32(Pointer<Void> handle);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_free_u32(Pointer<Void> handle);

@Native<Uint32 Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external int ffi_lexe_bot_client_rust_future_complete_u32(
  Pointer<Void> handle,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<
  Void Function(
    Pointer<Void>,
    Pointer<NativeFunction<UniffiRustFutureContinuationCallback>>,
    Pointer<Void>,
  )
>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_poll_i32(
  Pointer<Void> handle,
  Pointer<NativeFunction<UniffiRustFutureContinuationCallback>> callback,
  Pointer<Void> callback_data,
);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_cancel_i32(Pointer<Void> handle);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_free_i32(Pointer<Void> handle);

@Native<Int32 Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external int ffi_lexe_bot_client_rust_future_complete_i32(
  Pointer<Void> handle,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<
  Void Function(
    Pointer<Void>,
    Pointer<NativeFunction<UniffiRustFutureContinuationCallback>>,
    Pointer<Void>,
  )
>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_poll_u64(
  Pointer<Void> handle,
  Pointer<NativeFunction<UniffiRustFutureContinuationCallback>> callback,
  Pointer<Void> callback_data,
);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_cancel_u64(Pointer<Void> handle);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_free_u64(Pointer<Void> handle);

@Native<Uint64 Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external int ffi_lexe_bot_client_rust_future_complete_u64(
  Pointer<Void> handle,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<
  Void Function(
    Pointer<Void>,
    Pointer<NativeFunction<UniffiRustFutureContinuationCallback>>,
    Pointer<Void>,
  )
>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_poll_i64(
  Pointer<Void> handle,
  Pointer<NativeFunction<UniffiRustFutureContinuationCallback>> callback,
  Pointer<Void> callback_data,
);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_cancel_i64(Pointer<Void> handle);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_free_i64(Pointer<Void> handle);

@Native<Int64 Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external int ffi_lexe_bot_client_rust_future_complete_i64(
  Pointer<Void> handle,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<
  Void Function(
    Pointer<Void>,
    Pointer<NativeFunction<UniffiRustFutureContinuationCallback>>,
    Pointer<Void>,
  )
>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_poll_f32(
  Pointer<Void> handle,
  Pointer<NativeFunction<UniffiRustFutureContinuationCallback>> callback,
  Pointer<Void> callback_data,
);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_cancel_f32(Pointer<Void> handle);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_free_f32(Pointer<Void> handle);

@Native<Float Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external double ffi_lexe_bot_client_rust_future_complete_f32(
  Pointer<Void> handle,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<
  Void Function(
    Pointer<Void>,
    Pointer<NativeFunction<UniffiRustFutureContinuationCallback>>,
    Pointer<Void>,
  )
>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_poll_f64(
  Pointer<Void> handle,
  Pointer<NativeFunction<UniffiRustFutureContinuationCallback>> callback,
  Pointer<Void> callback_data,
);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_cancel_f64(Pointer<Void> handle);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_free_f64(Pointer<Void> handle);

@Native<Double Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external double ffi_lexe_bot_client_rust_future_complete_f64(
  Pointer<Void> handle,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<
  Void Function(
    Pointer<Void>,
    Pointer<NativeFunction<UniffiRustFutureContinuationCallback>>,
    Pointer<Void>,
  )
>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_poll_rust_buffer(
  Pointer<Void> handle,
  Pointer<NativeFunction<UniffiRustFutureContinuationCallback>> callback,
  Pointer<Void> callback_data,
);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_cancel_rust_buffer(
  Pointer<Void> handle,
);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_free_rust_buffer(
  Pointer<Void> handle,
);

@Native<RustBuffer Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external RustBuffer ffi_lexe_bot_client_rust_future_complete_rust_buffer(
  Pointer<Void> handle,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<
  Void Function(
    Pointer<Void>,
    Pointer<NativeFunction<UniffiRustFutureContinuationCallback>>,
    Pointer<Void>,
  )
>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_poll_void(
  Pointer<Void> handle,
  Pointer<NativeFunction<UniffiRustFutureContinuationCallback>> callback,
  Pointer<Void> callback_data,
);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_cancel_void(Pointer<Void> handle);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_client_rust_future_free_void(Pointer<Void> handle);

@Native<Void Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external void ffi_lexe_bot_client_rust_future_complete_void(
  Pointer<Void> handle,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_client_checksum_func_credit_words();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_client_checksum_func_dollar_words();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_client_checksum_func_top_up_credit_words();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_client_checksum_func_qr_code();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_client_checksum_func_countries();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_client_checksum_func_zone_view();

@Native<Uint32 Function()>(assetId: _uniffiAssetId)
external int ffi_lexe_bot_client_uniffi_contract_version();

void _checkApiVersion() {
  final bindingsVersion = 30;
  final scaffoldingVersion = ffi_lexe_bot_client_uniffi_contract_version();
  if (bindingsVersion != scaffoldingVersion) {
    throw UniffiInternalError.panicked(
      "UniFFI contract version mismatch: bindings version \$bindingsVersion, scaffolding version \$scaffoldingVersion",
    );
  }
}

void _checkApiChecksums() {
  if (uniffi_lexe_bot_client_checksum_func_credit_words() != 34397) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_client_checksum_func_dollar_words() != 54027) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_client_checksum_func_top_up_credit_words() != 24238) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_client_checksum_func_qr_code() != 7451) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_client_checksum_func_countries() != 46750) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_client_checksum_func_zone_view() != 53926) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
}

void ensureInitialized() {
  _checkApiVersion();
  _checkApiChecksums();
}

@Deprecated("Use ensureInitialized instead")
void initialize() {
  ensureInitialized();
}
