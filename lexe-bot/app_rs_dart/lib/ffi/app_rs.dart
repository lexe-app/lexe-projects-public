// ignore_for_file: unused_import

library app_rs_dart;

import "dart:async";
import "dart:convert";
import "dart:ffi";
import "dart:io" show Platform, File, Directory;
import "dart:isolate";
import "dart:typed_data";
import "package:ffi/ffi.dart";
import "lexe_bot_client.dart";
import "lexe_bot_client.dart" as lexe_bot_client;

class Attached {
  final AttachmentView attachment;
  const Attached({required this.attachment});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is Attached && attachment == other.attachment;
  @override
  get hashCode => attachment.hashCode;
}

class FfiConverterAttached {
  static Attached lift(RustBuffer buf) {
    return FfiConverterAttached.read(buf.asUint8List()).value;
  }

  static LiftRetVal<Attached> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final attachment_lifted = FfiConverterAttachmentView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final attachment = attachment_lifted.value;
    new_offset += attachment_lifted.bytesRead;
    return LiftRetVal(
      Attached(attachment: attachment),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(Attached value) {
    final total_length =
        FfiConverterAttachmentView.allocationSize(value.attachment) + 0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(Attached value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterAttachmentView.write(
      value.attachment,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(Attached value) {
    return FfiConverterAttachmentView.allocationSize(value.attachment) + 0;
  }
}

class ChatExport {
  final String name;
  final Uint8List data;
  const ChatExport({required this.name, required this.data});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is ChatExport &&
          name == other.name &&
          _uniffiDeepEquals(data, other.data);
  @override
  get hashCode => (name, _uniffiDeepHash(data)).hashCode;
}

class FfiConverterChatExport {
  static ChatExport lift(RustBuffer buf) {
    return FfiConverterChatExport.read(buf.asUint8List()).value;
  }

  static LiftRetVal<ChatExport> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final name_lifted = FfiConverterString.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final name = name_lifted.value;
    new_offset += name_lifted.bytesRead;
    final data_lifted = FfiConverterUint8List.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final data = data_lifted.value;
    new_offset += data_lifted.bytesRead;
    return LiftRetVal(
      ChatExport(name: name, data: data),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(ChatExport value) {
    final total_length =
        FfiConverterString.allocationSize(value.name) +
        FfiConverterUint8List.allocationSize(value.data) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(ChatExport value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterString.write(
      value.name,
      Uint8List.view(buf.buffer, new_offset),
    );
    new_offset += FfiConverterUint8List.write(
      value.data,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(ChatExport value) {
    return FfiConverterString.allocationSize(value.name) +
        FfiConverterUint8List.allocationSize(value.data) +
        0;
  }
}

class DesktopViewNext {
  final DesktopScreenEvent event;
  const DesktopViewNext({required this.event});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is DesktopViewNext && event == other.event;
  @override
  get hashCode => event.hashCode;
}

class FfiConverterDesktopViewNext {
  static DesktopViewNext lift(RustBuffer buf) {
    return FfiConverterDesktopViewNext.read(buf.asUint8List()).value;
  }

  static LiftRetVal<DesktopViewNext> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final event_lifted = FfiConverterDesktopScreenEvent.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final event = event_lifted.value;
    new_offset += event_lifted.bytesRead;
    return LiftRetVal(
      DesktopViewNext(event: event),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(DesktopViewNext value) {
    final total_length =
        FfiConverterDesktopScreenEvent.allocationSize(value.event) + 0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(DesktopViewNext value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterDesktopScreenEvent.write(
      value.event,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(DesktopViewNext value) {
    return FfiConverterDesktopScreenEvent.allocationSize(value.event) + 0;
  }
}

class FileRange {
  final int offset;
  final int size;
  final Uint8List data;
  const FileRange({
    required this.offset,
    required this.size,
    required this.data,
  });
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is FileRange &&
          offset == other.offset &&
          size == other.size &&
          _uniffiDeepEquals(data, other.data);
  @override
  get hashCode => (offset, size, _uniffiDeepHash(data)).hashCode;
}

class FfiConverterFileRange {
  static FileRange lift(RustBuffer buf) {
    return FfiConverterFileRange.read(buf.asUint8List()).value;
  }

  static LiftRetVal<FileRange> read(Uint8List buf) {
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
      FileRange(offset: offset, size: size, data: data),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(FileRange value) {
    final total_length =
        FfiConverterUInt64.allocationSize(value.offset) +
        FfiConverterUInt64.allocationSize(value.size) +
        FfiConverterUint8List.allocationSize(value.data) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(FileRange value, Uint8List buf) {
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

  static int allocationSize(FileRange value) {
    return FfiConverterUInt64.allocationSize(value.offset) +
        FfiConverterUInt64.allocationSize(value.size) +
        FfiConverterUint8List.allocationSize(value.data) +
        0;
  }
}

class FileWritten {
  final String upload;
  final int taken;
  const FileWritten({required this.upload, required this.taken});
  @override
  operator ==(other) =>
      identical(this, other) ||
      other is FileWritten && upload == other.upload && taken == other.taken;
  @override
  get hashCode => (upload, taken).hashCode;
}

class FfiConverterFileWritten {
  static FileWritten lift(RustBuffer buf) {
    return FfiConverterFileWritten.read(buf.asUint8List()).value;
  }

  static LiftRetVal<FileWritten> read(Uint8List buf) {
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
      FileWritten(upload: upload, taken: taken),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(FileWritten value) {
    final total_length =
        FfiConverterString.allocationSize(value.upload) +
        FfiConverterUInt64.allocationSize(value.taken) +
        0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(FileWritten value, Uint8List buf) {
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

  static int allocationSize(FileWritten value) {
    return FfiConverterString.allocationSize(value.upload) +
        FfiConverterUInt64.allocationSize(value.taken) +
        0;
  }
}

class LiveViewNext {
  final LiveViewEvent event;
  const LiveViewNext({required this.event});
  @override
  operator ==(other) =>
      identical(this, other) || other is LiveViewNext && event == other.event;
  @override
  get hashCode => event.hashCode;
}

class FfiConverterLiveViewNext {
  static LiveViewNext lift(RustBuffer buf) {
    return FfiConverterLiveViewNext.read(buf.asUint8List()).value;
  }

  static LiftRetVal<LiveViewNext> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final event_lifted = FfiConverterLiveViewEvent.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final event = event_lifted.value;
    new_offset += event_lifted.bytesRead;
    return LiftRetVal(
      LiveViewNext(event: event),
      new_offset - buf.offsetInBytes,
    );
  }

  static RustBuffer lower(LiveViewNext value) {
    final total_length =
        FfiConverterLiveViewEvent.allocationSize(value.event) + 0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(LiveViewNext value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterLiveViewEvent.write(
      value.event,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(LiveViewNext value) {
    return FfiConverterLiveViewEvent.allocationSize(value.event) + 0;
  }
}

class Trashed {
  final TrashEntryView entry;
  const Trashed({required this.entry});
  @override
  operator ==(other) =>
      identical(this, other) || other is Trashed && entry == other.entry;
  @override
  get hashCode => entry.hashCode;
}

class FfiConverterTrashed {
  static Trashed lift(RustBuffer buf) {
    return FfiConverterTrashed.read(buf.asUint8List()).value;
  }

  static LiftRetVal<Trashed> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final entry_lifted = FfiConverterTrashEntryView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final entry = entry_lifted.value;
    new_offset += entry_lifted.bytesRead;
    return LiftRetVal(Trashed(entry: entry), new_offset - buf.offsetInBytes);
  }

  static RustBuffer lower(Trashed value) {
    final total_length =
        FfiConverterTrashEntryView.allocationSize(value.entry) + 0;
    final buf = Uint8List(total_length);
    write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(Trashed value, Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    new_offset += FfiConverterTrashEntryView.write(
      value.entry,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset - buf.offsetInBytes;
  }

  static int allocationSize(Trashed value) {
    return FfiConverterTrashEntryView.allocationSize(value.entry) + 0;
  }
}

sealed class CallException implements Exception {
  const CallException();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterCallException {
  static CallException lift(RustBuffer buffer) {
    return FfiConverterCallException.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<CallException> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = FailedCallException.read(subview);
        return LiftRetVal<CallException>(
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

  static RustBuffer lower(CallException value) {
    return value.lower();
  }

  static int allocationSize(CallException value) {
    return value.allocationSize();
  }

  static int write(CallException value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class FailedCallException extends CallException {
  final ErrorView error;
  const FailedCallException({required this.error});
  FailedCallException._(ErrorView this.error);
  static LiftRetVal<FailedCallException> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final error_lifted = FfiConverterErrorView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final error = error_lifted.value;
    new_offset += error_lifted.bytesRead;
    return LiftRetVal(FailedCallException._(error), new_offset);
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
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterErrorView.write(
      error,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  String toString() {
    return "FailedCallException($error)";
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is FailedCallException && error == other.error;
  @override
  get hashCode => error.hashCode;
}

class CallExceptionErrorHandler extends UniffiRustCallStatusErrorHandler {
  @override
  Exception lift(RustBuffer errorBuf) {
    return FfiConverterCallException.lift(errorBuf);
  }
}

final CallExceptionErrorHandler callExceptionErrorHandler =
    CallExceptionErrorHandler();

sealed class OpenException implements Exception {
  const OpenException();
  RustBuffer lower();
  int allocationSize();
  int write(Uint8List buf);
}

class FfiConverterOpenException {
  static OpenException lift(RustBuffer buffer) {
    return FfiConverterOpenException.read(buffer.asUint8List()).value;
  }

  static LiftRetVal<OpenException> read(Uint8List buf) {
    final index = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final subview = Uint8List.view(buf.buffer, buf.offsetInBytes + 4);
    switch (index) {
      case 1:
        final lifted = FailedOpenException.read(subview);
        return LiftRetVal<OpenException>(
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

  static RustBuffer lower(OpenException value) {
    return value.lower();
  }

  static int allocationSize(OpenException value) {
    return value.allocationSize();
  }

  static int write(OpenException value, Uint8List buf) {
    return value.write(buf) - buf.offsetInBytes;
  }
}

class FailedOpenException extends OpenException {
  final ErrorView error;
  const FailedOpenException({required this.error});
  FailedOpenException._(ErrorView this.error);
  static LiftRetVal<FailedOpenException> read(Uint8List buf) {
    int new_offset = buf.offsetInBytes;
    final error_lifted = FfiConverterErrorView.read(
      Uint8List.view(buf.buffer, new_offset),
    );
    final error = error_lifted.value;
    new_offset += error_lifted.bytesRead;
    return LiftRetVal(FailedOpenException._(error), new_offset);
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
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, 1);
    int new_offset = buf.offsetInBytes + 4;
    new_offset += FfiConverterErrorView.write(
      error,
      Uint8List.view(buf.buffer, new_offset),
    );
    return new_offset;
  }

  @override
  String toString() {
    return "FailedOpenException($error)";
  }

  @override
  operator ==(other) =>
      identical(this, other) ||
      other is FailedOpenException && error == other.error;
  @override
  get hashCode => error.hashCode;
}

class OpenExceptionErrorHandler extends UniffiRustCallStatusErrorHandler {
  @override
  Exception lift(RustBuffer errorBuf) {
    return FfiConverterOpenException.lift(errorBuf);
  }
}

final OpenExceptionErrorHandler openExceptionErrorHandler =
    OpenExceptionErrorHandler();

abstract class AppClientInterface {
  Future<List<AppleOutcome>> appleTransactions({
    required List<String> transactions,
  });
  Future<ErrorView?> askReset({required String email});
  Future<Attached> attach({
    required String name,
    required String mediaType,
    required Uint8List data,
  });
  Future<Attached> attachIncognito({
    required String chat,
    required String name,
    required String mediaType,
    required Uint8List data,
  });
  Future<Uint8List> attachedPicture({required AttachmentView file});
  String? backendUrl();
  void cancelUpload({required String home, required String upload});
  void close();
  Future<void> deleteTrash({required String home, required String id});
  AppDesktopView desktopView({required String home});
  void dispatch({required Intent intent});
  Future<Uint8List> download({required String hash});
  Future<void> emptyTrash({required String home});
  Future<ChatExport> exportChat({
    required String chat,
    required ExportParts parts,
  });
  Future<ErrorView?> joinWaitlist({required String email});
  AppLiveView liveView({required String chat, required int maxWidth});
  Future<void> makeFolder({required String home, required String path});
  Future<List<Update>> nextUpdates();
  Future<Uint8List> picture({required AttachmentView file});
  Future<FileRange> readFileRange({
    required String home,
    required String path,
    required int offset,
    required int len,
  });
  Future<void> removeFile({
    required String home,
    required String path,
    required bool recursive,
  });
  Future<void> renameFile({
    required String home,
    required String from,
    required String to,
  });
  Future<ErrorView?> reportReply({required String node, required String note});
  Future<String> restoreTrash({required String home, required String id});
  Future<ErrorView?> sendFeedback({
    required String text,
    required List<Uint8List> pictures,
    required String? chat,
  });
  Future<SignupPolicy?> signupPolicy();
  Future<Trashed> trashFile({required String home, required String path});
  Future<FileWritten> writeFile({
    required String home,
    required String path,
    required String? upload,
    required int offset,
    required Uint8List data,
    required bool last,
    required bool replace,
  });
}

final _AppClientFinalizer = Finalizer<Pointer<Void>>((ptr) {
  rustCall((status) => uniffi_lexe_bot_app_rs_fn_free_appclient(ptr, status));
});

class AppClient implements AppClientInterface {
  late final Pointer<Void> _ptr;
  AppClient._(this._ptr) {
    _AppClientFinalizer.attach(this, _ptr, detach: this);
  }
  AppClient.dev({
    required String backendUrl,
    required String cloudUrl,
    required String deviceName,
    required String dataDir,
    required String cacheDir,
    required Pays pays,
  }) : _ptr = rustCall(
         (status) => uniffi_lexe_bot_app_rs_fn_constructor_appclient_dev(
           FfiConverterString.lower(backendUrl),
           FfiConverterString.lower(cloudUrl),
           FfiConverterString.lower(deviceName),
           FfiConverterString.lower(dataDir),
           FfiConverterString.lower(cacheDir),
           FfiConverterPays.lower(pays),
           status,
         ),
         openExceptionErrorHandler,
       ) {
    _AppClientFinalizer.attach(this, _ptr, detach: this);
  }
  AppClient.fake({required String scenario, required Pays pays})
    : _ptr = rustCall(
        (status) => uniffi_lexe_bot_app_rs_fn_constructor_appclient_fake(
          FfiConverterString.lower(scenario),
          FfiConverterPays.lower(pays),
          status,
        ),
        openExceptionErrorHandler,
      ) {
    _AppClientFinalizer.attach(this, _ptr, detach: this);
  }
  AppClient.prod({
    required String deviceName,
    required String dataDir,
    required String cacheDir,
    required Pays pays,
  }) : _ptr = rustCall(
         (status) => uniffi_lexe_bot_app_rs_fn_constructor_appclient_prod(
           FfiConverterString.lower(deviceName),
           FfiConverterString.lower(dataDir),
           FfiConverterString.lower(cacheDir),
           FfiConverterPays.lower(pays),
           status,
         ),
         openExceptionErrorHandler,
       ) {
    _AppClientFinalizer.attach(this, _ptr, detach: this);
  }
  AppClient.staging({
    required String deviceName,
    required String dataDir,
    required String cacheDir,
    required bool macKeychain,
    required Pays pays,
  }) : _ptr = rustCall(
         (status) => uniffi_lexe_bot_app_rs_fn_constructor_appclient_staging(
           FfiConverterString.lower(deviceName),
           FfiConverterString.lower(dataDir),
           FfiConverterString.lower(cacheDir),
           FfiConverterBool.lower(macKeychain),
           FfiConverterPays.lower(pays),
           status,
         ),
         openExceptionErrorHandler,
       ) {
    _AppClientFinalizer.attach(this, _ptr, detach: this);
  }
  factory AppClient.lift(Pointer<Void> ptr) {
    return AppClient._(ptr);
  }
  static Pointer<Void> lower(AppClient value) {
    return value.uniffiClonePointer();
  }

  Pointer<Void> uniffiClonePointer() {
    return rustCall(
      (status) => uniffi_lexe_bot_app_rs_fn_clone_appclient(_ptr, status),
    );
  }

  static int allocationSize(AppClient value) {
    return 8;
  }

  static LiftRetVal<AppClient> read(Uint8List buf) {
    final handle = buf.buffer.asByteData(buf.offsetInBytes).getInt64(0);
    final pointer = Pointer<Void>.fromAddress(handle);
    return LiftRetVal(AppClient.lift(pointer), 8);
  }

  static int write(AppClient value, Uint8List buf) {
    final handle = lower(value);
    buf.buffer.asByteData(buf.offsetInBytes).setInt64(0, handle.address);
    return 8;
  }

  void dispose() {
    _AppClientFinalizer.detach(this);
    rustCall(
      (status) => uniffi_lexe_bot_app_rs_fn_free_appclient(_ptr, status),
    );
  }

  Future<List<AppleOutcome>> appleTransactions({
    required List<String> transactions,
  }) {
    return uniffiRustCallAsync(
      () => uniffi_lexe_bot_app_rs_fn_method_appclient_apple_transactions(
        uniffiClonePointer(),
        FfiConverterSequenceString.lower(transactions),
      ),
      ffi_lexe_bot_app_rs_rust_future_poll_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_complete_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_free_rust_buffer,
      FfiConverterSequenceAppleOutcome.lift,
      callExceptionErrorHandler,
    );
  }

  Future<ErrorView?> askReset({required String email}) {
    return uniffiRustCallAsync(
      () => uniffi_lexe_bot_app_rs_fn_method_appclient_ask_reset(
        uniffiClonePointer(),
        FfiConverterString.lower(email),
      ),
      ffi_lexe_bot_app_rs_rust_future_poll_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_complete_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_free_rust_buffer,
      FfiConverterOptionalErrorView.lift,
      null,
    );
  }

  Future<Attached> attach({
    required String name,
    required String mediaType,
    required Uint8List data,
  }) {
    return uniffiRustCallAsync(
      () => uniffi_lexe_bot_app_rs_fn_method_appclient_attach(
        uniffiClonePointer(),
        FfiConverterString.lower(name),
        FfiConverterString.lower(mediaType),
        FfiConverterUint8List.lower(data),
      ),
      ffi_lexe_bot_app_rs_rust_future_poll_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_complete_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_free_rust_buffer,
      FfiConverterAttached.lift,
      callExceptionErrorHandler,
    );
  }

  Future<Attached> attachIncognito({
    required String chat,
    required String name,
    required String mediaType,
    required Uint8List data,
  }) {
    return uniffiRustCallAsync(
      () => uniffi_lexe_bot_app_rs_fn_method_appclient_attach_incognito(
        uniffiClonePointer(),
        FfiConverterString.lower(chat),
        FfiConverterString.lower(name),
        FfiConverterString.lower(mediaType),
        FfiConverterUint8List.lower(data),
      ),
      ffi_lexe_bot_app_rs_rust_future_poll_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_complete_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_free_rust_buffer,
      FfiConverterAttached.lift,
      callExceptionErrorHandler,
    );
  }

  Future<Uint8List> attachedPicture({required AttachmentView file}) {
    return uniffiRustCallAsync(
      () => uniffi_lexe_bot_app_rs_fn_method_appclient_attached_picture(
        uniffiClonePointer(),
        FfiConverterAttachmentView.lower(file),
      ),
      ffi_lexe_bot_app_rs_rust_future_poll_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_complete_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_free_rust_buffer,
      FfiConverterUint8List.lift,
      callExceptionErrorHandler,
    );
  }

  String? backendUrl() {
    return rustCallWithLifter(
      (status) => uniffi_lexe_bot_app_rs_fn_method_appclient_backend_url(
        uniffiClonePointer(),
        status,
      ),
      FfiConverterOptionalString.lift,
      null,
    );
  }

  void cancelUpload({required String home, required String upload}) {
    return rustCall((status) {
      uniffi_lexe_bot_app_rs_fn_method_appclient_cancel_upload(
        uniffiClonePointer(),
        FfiConverterString.lower(home),
        FfiConverterString.lower(upload),
        status,
      );
    }, null);
  }

  void close() {
    return rustCall((status) {
      uniffi_lexe_bot_app_rs_fn_method_appclient_close(
        uniffiClonePointer(),
        status,
      );
    }, null);
  }

  Future<void> deleteTrash({required String home, required String id}) {
    return uniffiRustCallAsync(
      () => uniffi_lexe_bot_app_rs_fn_method_appclient_delete_trash(
        uniffiClonePointer(),
        FfiConverterString.lower(home),
        FfiConverterString.lower(id),
      ),
      ffi_lexe_bot_app_rs_rust_future_poll_void,
      ffi_lexe_bot_app_rs_rust_future_complete_void,
      ffi_lexe_bot_app_rs_rust_future_free_void,
      (_) {},
      callExceptionErrorHandler,
    );
  }

  AppDesktopView desktopView({required String home}) {
    return rustCallWithLifter(
      (status) => uniffi_lexe_bot_app_rs_fn_method_appclient_desktop_view(
        uniffiClonePointer(),
        FfiConverterString.lower(home),
        status,
      ),
      AppDesktopView.lift,
      null,
    );
  }

  void dispatch({required Intent intent}) {
    return rustCall((status) {
      uniffi_lexe_bot_app_rs_fn_method_appclient_dispatch(
        uniffiClonePointer(),
        FfiConverterIntent.lower(intent),
        status,
      );
    }, null);
  }

  Future<Uint8List> download({required String hash}) {
    return uniffiRustCallAsync(
      () => uniffi_lexe_bot_app_rs_fn_method_appclient_download(
        uniffiClonePointer(),
        FfiConverterString.lower(hash),
      ),
      ffi_lexe_bot_app_rs_rust_future_poll_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_complete_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_free_rust_buffer,
      FfiConverterUint8List.lift,
      callExceptionErrorHandler,
    );
  }

  Future<void> emptyTrash({required String home}) {
    return uniffiRustCallAsync(
      () => uniffi_lexe_bot_app_rs_fn_method_appclient_empty_trash(
        uniffiClonePointer(),
        FfiConverterString.lower(home),
      ),
      ffi_lexe_bot_app_rs_rust_future_poll_void,
      ffi_lexe_bot_app_rs_rust_future_complete_void,
      ffi_lexe_bot_app_rs_rust_future_free_void,
      (_) {},
      callExceptionErrorHandler,
    );
  }

  Future<ChatExport> exportChat({
    required String chat,
    required ExportParts parts,
  }) {
    return uniffiRustCallAsync(
      () => uniffi_lexe_bot_app_rs_fn_method_appclient_export_chat(
        uniffiClonePointer(),
        FfiConverterString.lower(chat),
        FfiConverterExportParts.lower(parts),
      ),
      ffi_lexe_bot_app_rs_rust_future_poll_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_complete_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_free_rust_buffer,
      FfiConverterChatExport.lift,
      callExceptionErrorHandler,
    );
  }

  Future<ErrorView?> joinWaitlist({required String email}) {
    return uniffiRustCallAsync(
      () => uniffi_lexe_bot_app_rs_fn_method_appclient_join_waitlist(
        uniffiClonePointer(),
        FfiConverterString.lower(email),
      ),
      ffi_lexe_bot_app_rs_rust_future_poll_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_complete_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_free_rust_buffer,
      FfiConverterOptionalErrorView.lift,
      null,
    );
  }

  AppLiveView liveView({required String chat, required int maxWidth}) {
    return rustCallWithLifter(
      (status) => uniffi_lexe_bot_app_rs_fn_method_appclient_live_view(
        uniffiClonePointer(),
        FfiConverterString.lower(chat),
        FfiConverterUInt32.lower(maxWidth),
        status,
      ),
      AppLiveView.lift,
      callExceptionErrorHandler,
    );
  }

  Future<void> makeFolder({required String home, required String path}) {
    return uniffiRustCallAsync(
      () => uniffi_lexe_bot_app_rs_fn_method_appclient_make_folder(
        uniffiClonePointer(),
        FfiConverterString.lower(home),
        FfiConverterString.lower(path),
      ),
      ffi_lexe_bot_app_rs_rust_future_poll_void,
      ffi_lexe_bot_app_rs_rust_future_complete_void,
      ffi_lexe_bot_app_rs_rust_future_free_void,
      (_) {},
      callExceptionErrorHandler,
    );
  }

  Future<List<Update>> nextUpdates() {
    return uniffiRustCallAsync(
      () => uniffi_lexe_bot_app_rs_fn_method_appclient_next_updates(
        uniffiClonePointer(),
      ),
      ffi_lexe_bot_app_rs_rust_future_poll_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_complete_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_free_rust_buffer,
      FfiConverterSequenceUpdate.lift,
      null,
    );
  }

  Future<Uint8List> picture({required AttachmentView file}) {
    return uniffiRustCallAsync(
      () => uniffi_lexe_bot_app_rs_fn_method_appclient_picture(
        uniffiClonePointer(),
        FfiConverterAttachmentView.lower(file),
      ),
      ffi_lexe_bot_app_rs_rust_future_poll_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_complete_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_free_rust_buffer,
      FfiConverterUint8List.lift,
      callExceptionErrorHandler,
    );
  }

  Future<FileRange> readFileRange({
    required String home,
    required String path,
    required int offset,
    required int len,
  }) {
    return uniffiRustCallAsync(
      () => uniffi_lexe_bot_app_rs_fn_method_appclient_read_file_range(
        uniffiClonePointer(),
        FfiConverterString.lower(home),
        FfiConverterString.lower(path),
        FfiConverterUInt64.lower(offset),
        FfiConverterUInt64.lower(len),
      ),
      ffi_lexe_bot_app_rs_rust_future_poll_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_complete_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_free_rust_buffer,
      FfiConverterFileRange.lift,
      callExceptionErrorHandler,
    );
  }

  Future<void> removeFile({
    required String home,
    required String path,
    required bool recursive,
  }) {
    return uniffiRustCallAsync(
      () => uniffi_lexe_bot_app_rs_fn_method_appclient_remove_file(
        uniffiClonePointer(),
        FfiConverterString.lower(home),
        FfiConverterString.lower(path),
        FfiConverterBool.lower(recursive),
      ),
      ffi_lexe_bot_app_rs_rust_future_poll_void,
      ffi_lexe_bot_app_rs_rust_future_complete_void,
      ffi_lexe_bot_app_rs_rust_future_free_void,
      (_) {},
      callExceptionErrorHandler,
    );
  }

  Future<void> renameFile({
    required String home,
    required String from,
    required String to,
  }) {
    return uniffiRustCallAsync(
      () => uniffi_lexe_bot_app_rs_fn_method_appclient_rename_file(
        uniffiClonePointer(),
        FfiConverterString.lower(home),
        FfiConverterString.lower(from),
        FfiConverterString.lower(to),
      ),
      ffi_lexe_bot_app_rs_rust_future_poll_void,
      ffi_lexe_bot_app_rs_rust_future_complete_void,
      ffi_lexe_bot_app_rs_rust_future_free_void,
      (_) {},
      callExceptionErrorHandler,
    );
  }

  Future<ErrorView?> reportReply({required String node, required String note}) {
    return uniffiRustCallAsync(
      () => uniffi_lexe_bot_app_rs_fn_method_appclient_report_reply(
        uniffiClonePointer(),
        FfiConverterString.lower(node),
        FfiConverterString.lower(note),
      ),
      ffi_lexe_bot_app_rs_rust_future_poll_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_complete_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_free_rust_buffer,
      FfiConverterOptionalErrorView.lift,
      null,
    );
  }

  Future<String> restoreTrash({required String home, required String id}) {
    return uniffiRustCallAsync(
      () => uniffi_lexe_bot_app_rs_fn_method_appclient_restore_trash(
        uniffiClonePointer(),
        FfiConverterString.lower(home),
        FfiConverterString.lower(id),
      ),
      ffi_lexe_bot_app_rs_rust_future_poll_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_complete_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_free_rust_buffer,
      FfiConverterString.lift,
      callExceptionErrorHandler,
    );
  }

  Future<ErrorView?> sendFeedback({
    required String text,
    required List<Uint8List> pictures,
    required String? chat,
  }) {
    return uniffiRustCallAsync(
      () => uniffi_lexe_bot_app_rs_fn_method_appclient_send_feedback(
        uniffiClonePointer(),
        FfiConverterString.lower(text),
        FfiConverterSequenceUint8List.lower(pictures),
        FfiConverterOptionalString.lower(chat),
      ),
      ffi_lexe_bot_app_rs_rust_future_poll_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_complete_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_free_rust_buffer,
      FfiConverterOptionalErrorView.lift,
      null,
    );
  }

  Future<SignupPolicy?> signupPolicy() {
    return uniffiRustCallAsync(
      () => uniffi_lexe_bot_app_rs_fn_method_appclient_signup_policy(
        uniffiClonePointer(),
      ),
      ffi_lexe_bot_app_rs_rust_future_poll_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_complete_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_free_rust_buffer,
      FfiConverterOptionalSignupPolicy.lift,
      null,
    );
  }

  Future<Trashed> trashFile({required String home, required String path}) {
    return uniffiRustCallAsync(
      () => uniffi_lexe_bot_app_rs_fn_method_appclient_trash_file(
        uniffiClonePointer(),
        FfiConverterString.lower(home),
        FfiConverterString.lower(path),
      ),
      ffi_lexe_bot_app_rs_rust_future_poll_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_complete_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_free_rust_buffer,
      FfiConverterTrashed.lift,
      callExceptionErrorHandler,
    );
  }

  Future<FileWritten> writeFile({
    required String home,
    required String path,
    required String? upload,
    required int offset,
    required Uint8List data,
    required bool last,
    required bool replace,
  }) {
    return uniffiRustCallAsync(
      () => uniffi_lexe_bot_app_rs_fn_method_appclient_write_file(
        uniffiClonePointer(),
        FfiConverterString.lower(home),
        FfiConverterString.lower(path),
        FfiConverterOptionalString.lower(upload),
        FfiConverterUInt64.lower(offset),
        FfiConverterUint8List.lower(data),
        FfiConverterBool.lower(last),
        FfiConverterBool.lower(replace),
      ),
      ffi_lexe_bot_app_rs_rust_future_poll_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_complete_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_free_rust_buffer,
      FfiConverterFileWritten.lift,
      callExceptionErrorHandler,
    );
  }
}

abstract class AppDesktopViewInterface {
  void close();
  void input({required List<LiveInput> events});
  Future<DesktopViewNext> next();
  void setControl({required bool take});
  void setHidden({required bool hidden});
}

final _AppDesktopViewFinalizer = Finalizer<Pointer<Void>>((ptr) {
  rustCall(
    (status) => uniffi_lexe_bot_app_rs_fn_free_appdesktopview(ptr, status),
  );
});

class AppDesktopView implements AppDesktopViewInterface {
  late final Pointer<Void> _ptr;
  AppDesktopView._(this._ptr) {
    _AppDesktopViewFinalizer.attach(this, _ptr, detach: this);
  }
  factory AppDesktopView.lift(Pointer<Void> ptr) {
    return AppDesktopView._(ptr);
  }
  static Pointer<Void> lower(AppDesktopView value) {
    return value.uniffiClonePointer();
  }

  Pointer<Void> uniffiClonePointer() {
    return rustCall(
      (status) => uniffi_lexe_bot_app_rs_fn_clone_appdesktopview(_ptr, status),
    );
  }

  static int allocationSize(AppDesktopView value) {
    return 8;
  }

  static LiftRetVal<AppDesktopView> read(Uint8List buf) {
    final handle = buf.buffer.asByteData(buf.offsetInBytes).getInt64(0);
    final pointer = Pointer<Void>.fromAddress(handle);
    return LiftRetVal(AppDesktopView.lift(pointer), 8);
  }

  static int write(AppDesktopView value, Uint8List buf) {
    final handle = lower(value);
    buf.buffer.asByteData(buf.offsetInBytes).setInt64(0, handle.address);
    return 8;
  }

  void dispose() {
    _AppDesktopViewFinalizer.detach(this);
    rustCall(
      (status) => uniffi_lexe_bot_app_rs_fn_free_appdesktopview(_ptr, status),
    );
  }

  void close() {
    return rustCall((status) {
      uniffi_lexe_bot_app_rs_fn_method_appdesktopview_close(
        uniffiClonePointer(),
        status,
      );
    }, null);
  }

  void input({required List<LiveInput> events}) {
    return rustCall((status) {
      uniffi_lexe_bot_app_rs_fn_method_appdesktopview_input(
        uniffiClonePointer(),
        FfiConverterSequenceLiveInput.lower(events),
        status,
      );
    }, null);
  }

  Future<DesktopViewNext> next() {
    return uniffiRustCallAsync(
      () => uniffi_lexe_bot_app_rs_fn_method_appdesktopview_next(
        uniffiClonePointer(),
      ),
      ffi_lexe_bot_app_rs_rust_future_poll_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_complete_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_free_rust_buffer,
      FfiConverterDesktopViewNext.lift,
      null,
    );
  }

  void setControl({required bool take}) {
    return rustCall((status) {
      uniffi_lexe_bot_app_rs_fn_method_appdesktopview_set_control(
        uniffiClonePointer(),
        FfiConverterBool.lower(take),
        status,
      );
    }, null);
  }

  void setHidden({required bool hidden}) {
    return rustCall((status) {
      uniffi_lexe_bot_app_rs_fn_method_appdesktopview_set_hidden(
        uniffiClonePointer(),
        FfiConverterBool.lower(hidden),
        status,
      );
    }, null);
  }
}

abstract class AppLiveViewInterface {
  void close();
  Future<void> giveBack();
  void goOn();
  void input({required List<LiveInput> events});
  Future<LiveViewNext> next();
  void resize({required int maxWidth});
  void setHidden({required bool hidden});
  Future<void> takeControl();
}

final _AppLiveViewFinalizer = Finalizer<Pointer<Void>>((ptr) {
  rustCall((status) => uniffi_lexe_bot_app_rs_fn_free_appliveview(ptr, status));
});

class AppLiveView implements AppLiveViewInterface {
  late final Pointer<Void> _ptr;
  AppLiveView._(this._ptr) {
    _AppLiveViewFinalizer.attach(this, _ptr, detach: this);
  }
  factory AppLiveView.lift(Pointer<Void> ptr) {
    return AppLiveView._(ptr);
  }
  static Pointer<Void> lower(AppLiveView value) {
    return value.uniffiClonePointer();
  }

  Pointer<Void> uniffiClonePointer() {
    return rustCall(
      (status) => uniffi_lexe_bot_app_rs_fn_clone_appliveview(_ptr, status),
    );
  }

  static int allocationSize(AppLiveView value) {
    return 8;
  }

  static LiftRetVal<AppLiveView> read(Uint8List buf) {
    final handle = buf.buffer.asByteData(buf.offsetInBytes).getInt64(0);
    final pointer = Pointer<Void>.fromAddress(handle);
    return LiftRetVal(AppLiveView.lift(pointer), 8);
  }

  static int write(AppLiveView value, Uint8List buf) {
    final handle = lower(value);
    buf.buffer.asByteData(buf.offsetInBytes).setInt64(0, handle.address);
    return 8;
  }

  void dispose() {
    _AppLiveViewFinalizer.detach(this);
    rustCall(
      (status) => uniffi_lexe_bot_app_rs_fn_free_appliveview(_ptr, status),
    );
  }

  void close() {
    return rustCall((status) {
      uniffi_lexe_bot_app_rs_fn_method_appliveview_close(
        uniffiClonePointer(),
        status,
      );
    }, null);
  }

  Future<void> giveBack() {
    return uniffiRustCallAsync(
      () => uniffi_lexe_bot_app_rs_fn_method_appliveview_give_back(
        uniffiClonePointer(),
      ),
      ffi_lexe_bot_app_rs_rust_future_poll_void,
      ffi_lexe_bot_app_rs_rust_future_complete_void,
      ffi_lexe_bot_app_rs_rust_future_free_void,
      (_) {},
      callExceptionErrorHandler,
    );
  }

  void goOn() {
    return rustCall((status) {
      uniffi_lexe_bot_app_rs_fn_method_appliveview_go_on(
        uniffiClonePointer(),
        status,
      );
    }, null);
  }

  void input({required List<LiveInput> events}) {
    return rustCall((status) {
      uniffi_lexe_bot_app_rs_fn_method_appliveview_input(
        uniffiClonePointer(),
        FfiConverterSequenceLiveInput.lower(events),
        status,
      );
    }, null);
  }

  Future<LiveViewNext> next() {
    return uniffiRustCallAsync(
      () => uniffi_lexe_bot_app_rs_fn_method_appliveview_next(
        uniffiClonePointer(),
      ),
      ffi_lexe_bot_app_rs_rust_future_poll_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_complete_rust_buffer,
      ffi_lexe_bot_app_rs_rust_future_free_rust_buffer,
      FfiConverterLiveViewNext.lift,
      null,
    );
  }

  void resize({required int maxWidth}) {
    return rustCall((status) {
      uniffi_lexe_bot_app_rs_fn_method_appliveview_resize(
        uniffiClonePointer(),
        FfiConverterUInt32.lower(maxWidth),
        status,
      );
    }, null);
  }

  void setHidden({required bool hidden}) {
    return rustCall((status) {
      uniffi_lexe_bot_app_rs_fn_method_appliveview_set_hidden(
        uniffiClonePointer(),
        FfiConverterBool.lower(hidden),
        status,
      );
    }, null);
  }

  Future<void> takeControl() {
    return uniffiRustCallAsync(
      () => uniffi_lexe_bot_app_rs_fn_method_appliveview_take_control(
        uniffiClonePointer(),
      ),
      ffi_lexe_bot_app_rs_rust_future_poll_void,
      ffi_lexe_bot_app_rs_rust_future_complete_void,
      ffi_lexe_bot_app_rs_rust_future_free_void,
      (_) {},
      callExceptionErrorHandler,
    );
  }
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
    throw uniffiLiftOwnedRustBuffer(status.ref.errorBuf, errorHandler.lift);
  } else if (status.ref.code == CALL_UNEXPECTED_ERROR) {
    throw uniffiLiftOwnedRustBuffer(status.ref.errorBuf, (buf) {
      return UniffiInternalError.panicked(
        buf.len > 0 ? FfiConverterString.lift(buf) : "Rust panic",
      );
    });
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
    return uniffiLiftOwnedRustBuffer(rawResult, lifter);
  } finally {
    calloc.free(status);
  }
}

T uniffiLiftOwnedRustBuffer<T, F>(F value, T Function(F) lift) {
  try {
    return lift(value);
  } finally {
    uniffiFreeRustBuffer(value);
  }
}

void uniffiFreeRustBuffer<F>(F value) {
  if (value is RustBuffer) {
    value.free();
  }
}

class NullRustCallStatusErrorHandler extends UniffiRustCallStatusErrorHandler {
  @override
  Exception lift(RustBuffer errorBuf) {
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
      (status) => ffi_lexe_bot_app_rs_rustbuffer_alloc(size, status),
    );
  }

  static RustBuffer fromBytes(ForeignBytes bytes) {
    return rustCall(
      (status) => ffi_lexe_bot_app_rs_rustbuffer_from_bytes(bytes, status),
    );
  }

  void free() {
    rustCall((status) => ffi_lexe_bot_app_rs_rustbuffer_free(this, status));
  }

  RustBuffer reserve(int additionalCapacity) {
    return rustCall(
      (status) => ffi_lexe_bot_app_rs_rustbuffer_reserve(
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
  final frameData = calloc<Uint8>(length);
  try {
    frameData.asTypedList(length).setAll(0, data);
    final bytes = calloc<ForeignBytes>();
    try {
      bytes.ref.len = length;
      bytes.ref.data = frameData;
      return RustBuffer.fromBytes(bytes.ref);
    } finally {
      calloc.free(bytes);
    }
  } finally {
    calloc.free(frameData);
  }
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
    final buf = Uint8List(length);
    FfiConverterOptionalErrorView.write(value, buf);
    return toRustBuffer(buf);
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
    final buf = Uint8List(length);
    FfiConverterOptionalInt32.write(value, buf);
    return toRustBuffer(buf);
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

class FfiConverterOptionalSignupPolicy {
  static SignupPolicy? lift(RustBuffer buf) {
    return FfiConverterOptionalSignupPolicy.read(buf.asUint8List()).value;
  }

  static LiftRetVal<SignupPolicy?> read(Uint8List buf) {
    if (ByteData.view(buf.buffer, buf.offsetInBytes).getInt8(0) == 0) {
      return LiftRetVal(null, 1);
    }
    final result = FfiConverterSignupPolicy.read(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 1),
    );
    return LiftRetVal<SignupPolicy?>(result.value, result.bytesRead + 1);
  }

  static int allocationSize([SignupPolicy? value]) {
    if (value == null) {
      return 1;
    }
    return FfiConverterSignupPolicy.allocationSize(value) + 1;
  }

  static RustBuffer lower(SignupPolicy? value) {
    if (value == null) {
      return toRustBuffer(Uint8List.fromList([0]));
    }
    final length = FfiConverterOptionalSignupPolicy.allocationSize(value);
    final buf = Uint8List(length);
    FfiConverterOptionalSignupPolicy.write(value, buf);
    return toRustBuffer(buf);
  }

  static int write(SignupPolicy? value, Uint8List buf) {
    if (value == null) {
      buf[0] = 0;
      return 1;
    }
    buf[0] = 1;
    return FfiConverterSignupPolicy.write(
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
    final buf = Uint8List(length);
    FfiConverterOptionalString.write(value, buf);
    return toRustBuffer(buf);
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

class FfiConverterSequenceAppleOutcome {
  static List<AppleOutcome> lift(RustBuffer buf) {
    return FfiConverterSequenceAppleOutcome.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<AppleOutcome>> read(Uint8List buf) {
    List<AppleOutcome> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterAppleOutcome.read(
        Uint8List.view(buf.buffer, offset),
      );
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<AppleOutcome> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterAppleOutcome.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<AppleOutcome> value) {
    return value
            .map((l) => FfiConverterAppleOutcome.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<AppleOutcome> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceLiveInput {
  static List<LiveInput> lift(RustBuffer buf) {
    return FfiConverterSequenceLiveInput.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<LiveInput>> read(Uint8List buf) {
    List<LiveInput> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterLiveInput.read(
        Uint8List.view(buf.buffer, offset),
      );
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<LiveInput> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterLiveInput.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<LiveInput> value) {
    return value
            .map((l) => FfiConverterLiveInput.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<LiveInput> value) {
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

class FfiConverterSequenceUint8List {
  static List<Uint8List> lift(RustBuffer buf) {
    return FfiConverterSequenceUint8List.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<Uint8List>> read(Uint8List buf) {
    List<Uint8List> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterUint8List.read(
        Uint8List.view(buf.buffer, offset),
      );
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<Uint8List> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterUint8List.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<Uint8List> value) {
    return value
            .map((l) => FfiConverterUint8List.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<Uint8List> value) {
    final buf = Uint8List(allocationSize(value));
    write(value, buf);
    return toRustBuffer(buf);
  }
}

class FfiConverterSequenceUpdate {
  static List<Update> lift(RustBuffer buf) {
    return FfiConverterSequenceUpdate.read(buf.asUint8List()).value;
  }

  static LiftRetVal<List<Update>> read(Uint8List buf) {
    List<Update> res = [];
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < length; i++) {
      final ret = FfiConverterUpdate.read(Uint8List.view(buf.buffer, offset));
      offset += ret.bytesRead;
      res.add(ret.value);
    }
    return LiftRetVal(res, offset - buf.offsetInBytes);
  }

  static int write(List<Update> value, Uint8List buf) {
    buf.buffer.asByteData(buf.offsetInBytes).setInt32(0, value.length);
    int offset = buf.offsetInBytes + 4;
    for (var i = 0; i < value.length; i++) {
      offset += FfiConverterUpdate.write(
        value[i],
        Uint8List.view(buf.buffer, offset),
      );
    }
    return offset - buf.offsetInBytes;
  }

  static int allocationSize(List<Update> value) {
    return value
            .map((l) => FfiConverterUpdate.allocationSize(l))
            .fold(0, (a, b) => a + b) +
        4;
  }

  static RustBuffer lower(List<Update> value) {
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

class FfiConverterUint8List {
  static Uint8List lift(RustBuffer value) {
    return FfiConverterUint8List.read(value.asUint8List()).value;
  }

  static LiftRetVal<Uint8List> read(Uint8List buf) {
    final length = buf.buffer.asByteData(buf.offsetInBytes).getInt32(0);
    final bytes = Uint8List.fromList(
      Uint8List.view(buf.buffer, buf.offsetInBytes + 4, length),
    );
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
      return uniffiLiftOwnedRustBuffer(result, liftFunc);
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
int attachedPictureHead() {
  return rustCallWithLifter(
    (status) => uniffi_lexe_bot_app_rs_fn_func_attached_picture_head(status),
    FfiConverterUInt32.lift,
    null,
  );
}

Future<ErrorView?> checkPassword({
  required String password,
  required String? email,
}) {
  return uniffiRustCallAsync(
    () => uniffi_lexe_bot_app_rs_fn_func_check_password(
      FfiConverterString.lower(password),
      FfiConverterOptionalString.lower(email),
    ),
    ffi_lexe_bot_app_rs_rust_future_poll_rust_buffer,
    ffi_lexe_bot_app_rs_rust_future_complete_rust_buffer,
    ffi_lexe_bot_app_rs_rust_future_free_rust_buffer,
    FfiConverterOptionalErrorView.lift,
    null,
  );
}

void initLogs({required String rustLog}) {
  return rustCall((status) {
    uniffi_lexe_bot_app_rs_fn_func_init_logs(
      FfiConverterString.lower(rustLog),
      status,
    );
  }, null);
}

bool isAttachedPicture({
  required String mediaType,
  required Uint8List head,
  required int len,
}) {
  return rustCallWithLifter(
    (status) => uniffi_lexe_bot_app_rs_fn_func_is_attached_picture(
      FfiConverterString.lower(mediaType),
      FfiConverterUint8List.lower(head),
      FfiConverterUInt64.lower(len),
      status,
    ),
    FfiConverterBool.lift,
    null,
  );
}

String? localTimeZone() {
  return rustCallWithLifter(
    (status) => uniffi_lexe_bot_app_rs_fn_func_local_time_zone(status),
    FfiConverterOptionalString.lift,
    null,
  );
}

int maxAttachmentBytes() {
  return rustCallWithLifter(
    (status) => uniffi_lexe_bot_app_rs_fn_func_max_attachment_bytes(status),
    FfiConverterUInt64.lift,
    null,
  );
}

int maxAttachments() {
  return rustCallWithLifter(
    (status) => uniffi_lexe_bot_app_rs_fn_func_max_attachments(status),
    FfiConverterUInt32.lift,
    null,
  );
}

Future<List<String>> nextLogs() {
  return uniffiRustCallAsync(
    () => uniffi_lexe_bot_app_rs_fn_func_next_logs(),
    ffi_lexe_bot_app_rs_rust_future_poll_rust_buffer,
    ffi_lexe_bot_app_rs_rust_future_complete_rust_buffer,
    ffi_lexe_bot_app_rs_rust_future_free_rust_buffer,
    FfiConverterSequenceString.lift,
    null,
  );
}

int? timeZoneOffset({required String zone, required int unixMs}) {
  return rustCallWithLifter(
    (status) => uniffi_lexe_bot_app_rs_fn_func_time_zone_offset(
      FfiConverterString.lower(zone),
      FfiConverterInt64.lower(unixMs),
      status,
    ),
    FfiConverterOptionalInt32.lift,
    null,
  );
}

String trashNote() {
  return rustCallWithLifter(
    (status) => uniffi_lexe_bot_app_rs_fn_func_trash_note(status),
    FfiConverterString.lift,
    null,
  );
}

@Native<Pointer<Void> Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_clone_appclient(
  Pointer<Void> handle,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<Void Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external void uniffi_lexe_bot_app_rs_fn_free_appclient(
  Pointer<Void> handle,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<
  Pointer<Void> Function(
    RustBuffer,
    RustBuffer,
    RustBuffer,
    RustBuffer,
    RustBuffer,
    lexe_bot_client.RustBuffer,
    Pointer<RustCallStatus>,
  )
>(assetId: _uniffiAssetId)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_constructor_appclient_dev(
  RustBuffer backend_url,
  RustBuffer cloud_url,
  RustBuffer device_name,
  RustBuffer data_dir,
  RustBuffer cache_dir,
  lexe_bot_client.RustBuffer pays,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<
  Pointer<Void> Function(
    RustBuffer,
    lexe_bot_client.RustBuffer,
    Pointer<RustCallStatus>,
  )
>(assetId: _uniffiAssetId)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_constructor_appclient_fake(
  RustBuffer scenario,
  lexe_bot_client.RustBuffer pays,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<
  Pointer<Void> Function(
    RustBuffer,
    RustBuffer,
    RustBuffer,
    lexe_bot_client.RustBuffer,
    Pointer<RustCallStatus>,
  )
>(assetId: _uniffiAssetId)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_constructor_appclient_prod(
  RustBuffer device_name,
  RustBuffer data_dir,
  RustBuffer cache_dir,
  lexe_bot_client.RustBuffer pays,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<
  Pointer<Void> Function(
    RustBuffer,
    RustBuffer,
    RustBuffer,
    Int8,
    lexe_bot_client.RustBuffer,
    Pointer<RustCallStatus>,
  )
>(assetId: _uniffiAssetId)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_constructor_appclient_staging(
  RustBuffer device_name,
  RustBuffer data_dir,
  RustBuffer cache_dir,
  int mac_keychain,
  lexe_bot_client.RustBuffer pays,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<Pointer<Void> Function(Pointer<Void>, RustBuffer)>(
  assetId: _uniffiAssetId,
)
external Pointer<Void>
uniffi_lexe_bot_app_rs_fn_method_appclient_apple_transactions(
  Pointer<Void> ptr,
  RustBuffer transactions,
);

@Native<Pointer<Void> Function(Pointer<Void>, RustBuffer)>(
  assetId: _uniffiAssetId,
)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_method_appclient_ask_reset(
  Pointer<Void> ptr,
  RustBuffer email,
);

@Native<
  Pointer<Void> Function(Pointer<Void>, RustBuffer, RustBuffer, RustBuffer)
>(assetId: _uniffiAssetId)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_method_appclient_attach(
  Pointer<Void> ptr,
  RustBuffer name,
  RustBuffer media_type,
  RustBuffer data,
);

@Native<
  Pointer<Void> Function(
    Pointer<Void>,
    RustBuffer,
    RustBuffer,
    RustBuffer,
    RustBuffer,
  )
>(assetId: _uniffiAssetId)
external Pointer<Void>
uniffi_lexe_bot_app_rs_fn_method_appclient_attach_incognito(
  Pointer<Void> ptr,
  RustBuffer chat,
  RustBuffer name,
  RustBuffer media_type,
  RustBuffer data,
);

@Native<Pointer<Void> Function(Pointer<Void>, lexe_bot_client.RustBuffer)>(
  assetId: _uniffiAssetId,
)
external Pointer<Void>
uniffi_lexe_bot_app_rs_fn_method_appclient_attached_picture(
  Pointer<Void> ptr,
  lexe_bot_client.RustBuffer file,
);

@Native<RustBuffer Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external RustBuffer uniffi_lexe_bot_app_rs_fn_method_appclient_backend_url(
  Pointer<Void> ptr,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<
  Void Function(Pointer<Void>, RustBuffer, RustBuffer, Pointer<RustCallStatus>)
>(assetId: _uniffiAssetId)
external void uniffi_lexe_bot_app_rs_fn_method_appclient_cancel_upload(
  Pointer<Void> ptr,
  RustBuffer home,
  RustBuffer upload,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<Void Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external void uniffi_lexe_bot_app_rs_fn_method_appclient_close(
  Pointer<Void> ptr,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<Pointer<Void> Function(Pointer<Void>, RustBuffer, RustBuffer)>(
  assetId: _uniffiAssetId,
)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_method_appclient_delete_trash(
  Pointer<Void> ptr,
  RustBuffer home,
  RustBuffer id,
);

@Native<
  Pointer<Void> Function(Pointer<Void>, RustBuffer, Pointer<RustCallStatus>)
>(assetId: _uniffiAssetId)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_method_appclient_desktop_view(
  Pointer<Void> ptr,
  RustBuffer home,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<
  Void Function(
    Pointer<Void>,
    lexe_bot_client.RustBuffer,
    Pointer<RustCallStatus>,
  )
>(assetId: _uniffiAssetId)
external void uniffi_lexe_bot_app_rs_fn_method_appclient_dispatch(
  Pointer<Void> ptr,
  lexe_bot_client.RustBuffer intent,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<Pointer<Void> Function(Pointer<Void>, RustBuffer)>(
  assetId: _uniffiAssetId,
)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_method_appclient_download(
  Pointer<Void> ptr,
  RustBuffer hash,
);

@Native<Pointer<Void> Function(Pointer<Void>, RustBuffer)>(
  assetId: _uniffiAssetId,
)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_method_appclient_empty_trash(
  Pointer<Void> ptr,
  RustBuffer home,
);

@Native<
  Pointer<Void> Function(Pointer<Void>, RustBuffer, lexe_bot_client.RustBuffer)
>(assetId: _uniffiAssetId)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_method_appclient_export_chat(
  Pointer<Void> ptr,
  RustBuffer chat,
  lexe_bot_client.RustBuffer parts,
);

@Native<Pointer<Void> Function(Pointer<Void>, RustBuffer)>(
  assetId: _uniffiAssetId,
)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_method_appclient_join_waitlist(
  Pointer<Void> ptr,
  RustBuffer email,
);

@Native<
  Pointer<Void> Function(
    Pointer<Void>,
    RustBuffer,
    Uint32,
    Pointer<RustCallStatus>,
  )
>(assetId: _uniffiAssetId)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_method_appclient_live_view(
  Pointer<Void> ptr,
  RustBuffer chat,
  int max_width,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<Pointer<Void> Function(Pointer<Void>, RustBuffer, RustBuffer)>(
  assetId: _uniffiAssetId,
)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_method_appclient_make_folder(
  Pointer<Void> ptr,
  RustBuffer home,
  RustBuffer path,
);

@Native<Pointer<Void> Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_method_appclient_next_updates(
  Pointer<Void> ptr,
);

@Native<Pointer<Void> Function(Pointer<Void>, lexe_bot_client.RustBuffer)>(
  assetId: _uniffiAssetId,
)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_method_appclient_picture(
  Pointer<Void> ptr,
  lexe_bot_client.RustBuffer file,
);

@Native<
  Pointer<Void> Function(Pointer<Void>, RustBuffer, RustBuffer, Uint64, Uint64)
>(assetId: _uniffiAssetId)
external Pointer<Void>
uniffi_lexe_bot_app_rs_fn_method_appclient_read_file_range(
  Pointer<Void> ptr,
  RustBuffer home,
  RustBuffer path,
  int offset,
  int len,
);

@Native<Pointer<Void> Function(Pointer<Void>, RustBuffer, RustBuffer, Int8)>(
  assetId: _uniffiAssetId,
)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_method_appclient_remove_file(
  Pointer<Void> ptr,
  RustBuffer home,
  RustBuffer path,
  int recursive,
);

@Native<
  Pointer<Void> Function(Pointer<Void>, RustBuffer, RustBuffer, RustBuffer)
>(assetId: _uniffiAssetId)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_method_appclient_rename_file(
  Pointer<Void> ptr,
  RustBuffer home,
  RustBuffer from,
  RustBuffer to,
);

@Native<Pointer<Void> Function(Pointer<Void>, RustBuffer, RustBuffer)>(
  assetId: _uniffiAssetId,
)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_method_appclient_report_reply(
  Pointer<Void> ptr,
  RustBuffer node,
  RustBuffer note,
);

@Native<Pointer<Void> Function(Pointer<Void>, RustBuffer, RustBuffer)>(
  assetId: _uniffiAssetId,
)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_method_appclient_restore_trash(
  Pointer<Void> ptr,
  RustBuffer home,
  RustBuffer id,
);

@Native<
  Pointer<Void> Function(Pointer<Void>, RustBuffer, RustBuffer, RustBuffer)
>(assetId: _uniffiAssetId)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_method_appclient_send_feedback(
  Pointer<Void> ptr,
  RustBuffer text,
  RustBuffer pictures,
  RustBuffer chat,
);

@Native<Pointer<Void> Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_method_appclient_signup_policy(
  Pointer<Void> ptr,
);

@Native<Pointer<Void> Function(Pointer<Void>, RustBuffer, RustBuffer)>(
  assetId: _uniffiAssetId,
)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_method_appclient_trash_file(
  Pointer<Void> ptr,
  RustBuffer home,
  RustBuffer path,
);

@Native<
  Pointer<Void> Function(
    Pointer<Void>,
    RustBuffer,
    RustBuffer,
    RustBuffer,
    Uint64,
    RustBuffer,
    Int8,
    Int8,
  )
>(assetId: _uniffiAssetId)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_method_appclient_write_file(
  Pointer<Void> ptr,
  RustBuffer home,
  RustBuffer path,
  RustBuffer upload,
  int offset,
  RustBuffer data,
  int last,
  int replace,
);

@Native<Pointer<Void> Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_clone_appdesktopview(
  Pointer<Void> handle,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<Void Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external void uniffi_lexe_bot_app_rs_fn_free_appdesktopview(
  Pointer<Void> handle,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<Void Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external void uniffi_lexe_bot_app_rs_fn_method_appdesktopview_close(
  Pointer<Void> ptr,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<Void Function(Pointer<Void>, RustBuffer, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external void uniffi_lexe_bot_app_rs_fn_method_appdesktopview_input(
  Pointer<Void> ptr,
  RustBuffer events,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<Pointer<Void> Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_method_appdesktopview_next(
  Pointer<Void> ptr,
);

@Native<Void Function(Pointer<Void>, Int8, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external void uniffi_lexe_bot_app_rs_fn_method_appdesktopview_set_control(
  Pointer<Void> ptr,
  int take,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<Void Function(Pointer<Void>, Int8, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external void uniffi_lexe_bot_app_rs_fn_method_appdesktopview_set_hidden(
  Pointer<Void> ptr,
  int hidden,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<Pointer<Void> Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_clone_appliveview(
  Pointer<Void> handle,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<Void Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external void uniffi_lexe_bot_app_rs_fn_free_appliveview(
  Pointer<Void> handle,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<Void Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external void uniffi_lexe_bot_app_rs_fn_method_appliveview_close(
  Pointer<Void> ptr,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<Pointer<Void> Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_method_appliveview_give_back(
  Pointer<Void> ptr,
);

@Native<Void Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external void uniffi_lexe_bot_app_rs_fn_method_appliveview_go_on(
  Pointer<Void> ptr,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<Void Function(Pointer<Void>, RustBuffer, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external void uniffi_lexe_bot_app_rs_fn_method_appliveview_input(
  Pointer<Void> ptr,
  RustBuffer events,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<Pointer<Void> Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_method_appliveview_next(
  Pointer<Void> ptr,
);

@Native<Void Function(Pointer<Void>, Uint32, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external void uniffi_lexe_bot_app_rs_fn_method_appliveview_resize(
  Pointer<Void> ptr,
  int max_width,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<Void Function(Pointer<Void>, Int8, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external void uniffi_lexe_bot_app_rs_fn_method_appliveview_set_hidden(
  Pointer<Void> ptr,
  int hidden,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<Pointer<Void> Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external Pointer<Void>
uniffi_lexe_bot_app_rs_fn_method_appliveview_take_control(Pointer<Void> ptr);

@Native<Uint32 Function(Pointer<RustCallStatus>)>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_fn_func_attached_picture_head(
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<Pointer<Void> Function(RustBuffer, RustBuffer)>(assetId: _uniffiAssetId)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_func_check_password(
  RustBuffer password,
  RustBuffer email,
);

@Native<Void Function(RustBuffer, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external void uniffi_lexe_bot_app_rs_fn_func_init_logs(
  RustBuffer rust_log,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<Int8 Function(RustBuffer, RustBuffer, Uint64, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external int uniffi_lexe_bot_app_rs_fn_func_is_attached_picture(
  RustBuffer media_type,
  RustBuffer head,
  int len,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<RustBuffer Function(Pointer<RustCallStatus>)>(assetId: _uniffiAssetId)
external RustBuffer uniffi_lexe_bot_app_rs_fn_func_local_time_zone(
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<Uint64 Function(Pointer<RustCallStatus>)>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_fn_func_max_attachment_bytes(
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<Uint32 Function(Pointer<RustCallStatus>)>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_fn_func_max_attachments(
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<Pointer<Void> Function()>(assetId: _uniffiAssetId)
external Pointer<Void> uniffi_lexe_bot_app_rs_fn_func_next_logs();

@Native<RustBuffer Function(RustBuffer, Int64, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external RustBuffer uniffi_lexe_bot_app_rs_fn_func_time_zone_offset(
  RustBuffer zone,
  int unix_ms,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<RustBuffer Function(Pointer<RustCallStatus>)>(assetId: _uniffiAssetId)
external RustBuffer uniffi_lexe_bot_app_rs_fn_func_trash_note(
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<RustBuffer Function(Uint64, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external RustBuffer ffi_lexe_bot_app_rs_rustbuffer_alloc(
  int size,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<RustBuffer Function(ForeignBytes, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external RustBuffer ffi_lexe_bot_app_rs_rustbuffer_from_bytes(
  ForeignBytes bytes,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<Void Function(RustBuffer, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external void ffi_lexe_bot_app_rs_rustbuffer_free(
  RustBuffer buf,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<RustBuffer Function(RustBuffer, Uint64, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external RustBuffer ffi_lexe_bot_app_rs_rustbuffer_reserve(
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
external void ffi_lexe_bot_app_rs_rust_future_poll_u8(
  Pointer<Void> handle,
  Pointer<NativeFunction<UniffiRustFutureContinuationCallback>> callback,
  Pointer<Void> callback_data,
);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_app_rs_rust_future_cancel_u8(Pointer<Void> handle);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_app_rs_rust_future_free_u8(Pointer<Void> handle);

@Native<Uint8 Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external int ffi_lexe_bot_app_rs_rust_future_complete_u8(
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
external void ffi_lexe_bot_app_rs_rust_future_poll_i8(
  Pointer<Void> handle,
  Pointer<NativeFunction<UniffiRustFutureContinuationCallback>> callback,
  Pointer<Void> callback_data,
);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_app_rs_rust_future_cancel_i8(Pointer<Void> handle);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_app_rs_rust_future_free_i8(Pointer<Void> handle);

@Native<Int8 Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external int ffi_lexe_bot_app_rs_rust_future_complete_i8(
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
external void ffi_lexe_bot_app_rs_rust_future_poll_u16(
  Pointer<Void> handle,
  Pointer<NativeFunction<UniffiRustFutureContinuationCallback>> callback,
  Pointer<Void> callback_data,
);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_app_rs_rust_future_cancel_u16(Pointer<Void> handle);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_app_rs_rust_future_free_u16(Pointer<Void> handle);

@Native<Uint16 Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external int ffi_lexe_bot_app_rs_rust_future_complete_u16(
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
external void ffi_lexe_bot_app_rs_rust_future_poll_i16(
  Pointer<Void> handle,
  Pointer<NativeFunction<UniffiRustFutureContinuationCallback>> callback,
  Pointer<Void> callback_data,
);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_app_rs_rust_future_cancel_i16(Pointer<Void> handle);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_app_rs_rust_future_free_i16(Pointer<Void> handle);

@Native<Int16 Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external int ffi_lexe_bot_app_rs_rust_future_complete_i16(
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
external void ffi_lexe_bot_app_rs_rust_future_poll_u32(
  Pointer<Void> handle,
  Pointer<NativeFunction<UniffiRustFutureContinuationCallback>> callback,
  Pointer<Void> callback_data,
);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_app_rs_rust_future_cancel_u32(Pointer<Void> handle);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_app_rs_rust_future_free_u32(Pointer<Void> handle);

@Native<Uint32 Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external int ffi_lexe_bot_app_rs_rust_future_complete_u32(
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
external void ffi_lexe_bot_app_rs_rust_future_poll_i32(
  Pointer<Void> handle,
  Pointer<NativeFunction<UniffiRustFutureContinuationCallback>> callback,
  Pointer<Void> callback_data,
);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_app_rs_rust_future_cancel_i32(Pointer<Void> handle);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_app_rs_rust_future_free_i32(Pointer<Void> handle);

@Native<Int32 Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external int ffi_lexe_bot_app_rs_rust_future_complete_i32(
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
external void ffi_lexe_bot_app_rs_rust_future_poll_u64(
  Pointer<Void> handle,
  Pointer<NativeFunction<UniffiRustFutureContinuationCallback>> callback,
  Pointer<Void> callback_data,
);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_app_rs_rust_future_cancel_u64(Pointer<Void> handle);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_app_rs_rust_future_free_u64(Pointer<Void> handle);

@Native<Uint64 Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external int ffi_lexe_bot_app_rs_rust_future_complete_u64(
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
external void ffi_lexe_bot_app_rs_rust_future_poll_i64(
  Pointer<Void> handle,
  Pointer<NativeFunction<UniffiRustFutureContinuationCallback>> callback,
  Pointer<Void> callback_data,
);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_app_rs_rust_future_cancel_i64(Pointer<Void> handle);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_app_rs_rust_future_free_i64(Pointer<Void> handle);

@Native<Int64 Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external int ffi_lexe_bot_app_rs_rust_future_complete_i64(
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
external void ffi_lexe_bot_app_rs_rust_future_poll_f32(
  Pointer<Void> handle,
  Pointer<NativeFunction<UniffiRustFutureContinuationCallback>> callback,
  Pointer<Void> callback_data,
);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_app_rs_rust_future_cancel_f32(Pointer<Void> handle);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_app_rs_rust_future_free_f32(Pointer<Void> handle);

@Native<Float Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external double ffi_lexe_bot_app_rs_rust_future_complete_f32(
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
external void ffi_lexe_bot_app_rs_rust_future_poll_f64(
  Pointer<Void> handle,
  Pointer<NativeFunction<UniffiRustFutureContinuationCallback>> callback,
  Pointer<Void> callback_data,
);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_app_rs_rust_future_cancel_f64(Pointer<Void> handle);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_app_rs_rust_future_free_f64(Pointer<Void> handle);

@Native<Double Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external double ffi_lexe_bot_app_rs_rust_future_complete_f64(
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
external void ffi_lexe_bot_app_rs_rust_future_poll_rust_buffer(
  Pointer<Void> handle,
  Pointer<NativeFunction<UniffiRustFutureContinuationCallback>> callback,
  Pointer<Void> callback_data,
);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_app_rs_rust_future_cancel_rust_buffer(
  Pointer<Void> handle,
);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_app_rs_rust_future_free_rust_buffer(
  Pointer<Void> handle,
);

@Native<RustBuffer Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external RustBuffer ffi_lexe_bot_app_rs_rust_future_complete_rust_buffer(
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
external void ffi_lexe_bot_app_rs_rust_future_poll_void(
  Pointer<Void> handle,
  Pointer<NativeFunction<UniffiRustFutureContinuationCallback>> callback,
  Pointer<Void> callback_data,
);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_app_rs_rust_future_cancel_void(Pointer<Void> handle);

@Native<Void Function(Pointer<Void>)>(assetId: _uniffiAssetId)
external void ffi_lexe_bot_app_rs_rust_future_free_void(Pointer<Void> handle);

@Native<Void Function(Pointer<Void>, Pointer<RustCallStatus>)>(
  assetId: _uniffiAssetId,
)
external void ffi_lexe_bot_app_rs_rust_future_complete_void(
  Pointer<Void> handle,
  Pointer<RustCallStatus> uniffiStatus,
);

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_func_attached_picture_head();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_func_check_password();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_func_init_logs();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_func_is_attached_picture();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_func_local_time_zone();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_func_max_attachment_bytes();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_func_max_attachments();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_func_next_logs();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_func_time_zone_offset();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_func_trash_note();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int
uniffi_lexe_bot_app_rs_checksum_method_appclient_apple_transactions();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appclient_ask_reset();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appclient_attach();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int
uniffi_lexe_bot_app_rs_checksum_method_appclient_attach_incognito();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int
uniffi_lexe_bot_app_rs_checksum_method_appclient_attached_picture();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appclient_backend_url();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appclient_cancel_upload();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appclient_close();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appclient_delete_trash();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appclient_desktop_view();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appclient_dispatch();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appclient_download();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appclient_empty_trash();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appclient_export_chat();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appclient_join_waitlist();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appclient_live_view();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appclient_make_folder();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appclient_next_updates();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appclient_picture();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appclient_read_file_range();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appclient_remove_file();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appclient_rename_file();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appclient_report_reply();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appclient_restore_trash();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appclient_send_feedback();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appclient_signup_policy();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appclient_trash_file();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appclient_write_file();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appdesktopview_close();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appdesktopview_input();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appdesktopview_next();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int
uniffi_lexe_bot_app_rs_checksum_method_appdesktopview_set_control();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appdesktopview_set_hidden();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appliveview_close();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appliveview_give_back();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appliveview_go_on();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appliveview_input();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appliveview_next();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appliveview_resize();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appliveview_set_hidden();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_method_appliveview_take_control();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_constructor_appclient_dev();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_constructor_appclient_fake();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_constructor_appclient_prod();

@Native<Uint16 Function()>(assetId: _uniffiAssetId)
external int uniffi_lexe_bot_app_rs_checksum_constructor_appclient_staging();

@Native<Uint32 Function()>(assetId: _uniffiAssetId)
external int ffi_lexe_bot_app_rs_uniffi_contract_version();

void _checkApiVersion() {
  final bindingsVersion = 30;
  final scaffoldingVersion = ffi_lexe_bot_app_rs_uniffi_contract_version();
  if (bindingsVersion != scaffoldingVersion) {
    throw UniffiInternalError.panicked(
      "UniFFI contract version mismatch: bindings version \$bindingsVersion, scaffolding version \$scaffoldingVersion",
    );
  }
}

void _checkApiChecksums() {
  if (uniffi_lexe_bot_app_rs_checksum_func_attached_picture_head() != 18798) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_func_check_password() != 52944) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_func_init_logs() != 1721) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_func_is_attached_picture() != 36915) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_func_local_time_zone() != 62917) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_func_max_attachment_bytes() != 58218) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_func_max_attachments() != 27431) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_func_next_logs() != 46456) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_func_time_zone_offset() != 51552) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_func_trash_note() != 25282) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appclient_apple_transactions() !=
      51870) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appclient_ask_reset() != 63486) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appclient_attach() != 31011) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appclient_attach_incognito() !=
      40203) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appclient_attached_picture() !=
      17127) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appclient_backend_url() != 29959) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appclient_cancel_upload() !=
      58423) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appclient_close() != 39451) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appclient_delete_trash() !=
      10718) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appclient_desktop_view() !=
      34752) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appclient_dispatch() != 4835) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appclient_download() != 21931) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appclient_empty_trash() != 55002) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appclient_export_chat() != 20221) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appclient_join_waitlist() !=
      26137) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appclient_live_view() != 63890) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appclient_make_folder() != 55943) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appclient_next_updates() !=
      13124) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appclient_picture() != 14365) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appclient_read_file_range() !=
      20826) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appclient_remove_file() != 32916) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appclient_rename_file() != 55386) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appclient_report_reply() !=
      25553) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appclient_restore_trash() !=
      52598) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appclient_send_feedback() !=
      45141) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appclient_signup_policy() !=
      28761) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appclient_trash_file() != 22526) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appclient_write_file() != 10872) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appdesktopview_close() != 15920) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appdesktopview_input() != 57571) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appdesktopview_next() != 44576) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appdesktopview_set_control() !=
      44719) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appdesktopview_set_hidden() !=
      39204) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appliveview_close() != 27835) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appliveview_give_back() != 49620) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appliveview_go_on() != 58652) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appliveview_input() != 38705) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appliveview_next() != 44929) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appliveview_resize() != 38248) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appliveview_set_hidden() !=
      28302) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_method_appliveview_take_control() !=
      33572) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_constructor_appclient_dev() != 5853) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_constructor_appclient_fake() != 21312) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_constructor_appclient_prod() != 60347) {
    throw UniffiInternalError.panicked("UniFFI API checksum mismatch");
  }
  if (uniffi_lexe_bot_app_rs_checksum_constructor_appclient_staging() !=
      32155) {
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
