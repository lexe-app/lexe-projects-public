// The process's native heap as malloc counts it, where Rust's buffers live
// and Dart's own heap does not.

import 'dart:ffi';
import 'dart:io' show Platform;

/// The bytes malloc has handed out and not had back, on macOS, or on Linux
/// with glibc. Unlike RSS, the count drops as soon as a buffer is freed.
int nativeHeapInUse() {
  final process = DynamicLibrary.process();
  if (Platform.isMacOS) {
    final malloc = process
        .lookupFunction<
          Pointer<_MallocStatistics> Function(Size),
          Pointer<_MallocStatistics> Function(int)
        >("malloc");
    final free = process
        .lookupFunction<
          Void Function(Pointer<_MallocStatistics>),
          void Function(Pointer<_MallocStatistics>)
        >("free");
    final statistics = process
        .lookupFunction<
          Void Function(Pointer<Void>, Pointer<_MallocStatistics>),
          void Function(Pointer<Void>, Pointer<_MallocStatistics>)
        >("malloc_zone_statistics");
    final stats = malloc(sizeOf<_MallocStatistics>());
    try {
      // A null zone sums them all.
      statistics(nullptr, stats);
      return stats.ref.sizeInUse;
    } finally {
      free(stats);
    }
  }
  if (Platform.isLinux) {
    final mallinfo2 = process
        .lookupFunction<_MallInfo2 Function(), _MallInfo2 Function()>(
          "mallinfo2",
        );
    final info = mallinfo2();
    // The arenas' blocks, then the blocks big enough for their own mapping.
    return info.uordblks + info.hblkhd;
  }
  throw UnsupportedError("No count of the native heap here");
}

/// macOS's `malloc_statistics_t`.
final class _MallocStatistics extends Struct {
  @UnsignedInt()
  external int blocksInUse;
  @Size()
  external int sizeInUse;
  @Size()
  external int maxSizeInUse;
  @Size()
  external int sizeAllocated;
}

/// glibc's `struct mallinfo2`.
final class _MallInfo2 extends Struct {
  @Size()
  external int arena;
  @Size()
  external int ordblks;
  @Size()
  external int smblks;
  @Size()
  external int hblks;
  @Size()
  external int hblkhd;
  @Size()
  external int usmblks;
  @Size()
  external int fsmblks;
  @Size()
  external int uordblks;
  @Size()
  external int fordblks;
  @Size()
  external int keepcost;
}
