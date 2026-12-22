/* What a process may ask of the kernel, for tenant-isolation.nix. Changes
 * nothing when a call succeeds: what it makes it closes at once, and keys go
 * in a session keyring of its own.
 *
 *   kernel-probe calls      `<call> ok|<errno>` for each call a container
 *                           is denied (host.nix).
 *   kernel-probe families   `<family> ok|<errno>` for socket families 0 to
 *                           45: ok if any of the usual types makes one.
 *   kernel-probe ipc-make   Makes a System V shared memory segment,
 *                           semaphore set and message queue under key
 *                           0x4c454345, and POSIX shared memory and a
 *                           message queue named /lexe-probe, then sleeps.
 *   kernel-probe ipc-look   `<object> found|absent` for each of them.
 *   kernel-probe connect <path>...
 *                           `<path> <type>|<errno>` for each Unix socket,
 *                           `@<name>` for an abstract one: the first of
 *                           stream, seqpacket and dgram that connects, else
 *                           the errno of the first type that fails for a
 *                           reason other than its type. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <linux/bpf.h>
#include <linux/io_uring.h>
#include <linux/keyctl.h>
#include <linux/perf_event.h>
#include <linux/userfaultfd.h>
#include <mqueue.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>
#include <sys/ipc.h>
#include <sys/mman.h>
#include <sys/msg.h>
#include <sys/sem.h>
#include <sys/shm.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <sys/un.h>
#include <unistd.h>

#define KEY 0x4c454345
#define NAME "/lexe-probe"

static void report(const char *what, long r) {
  if (r >= 0)
    printf("%s ok\n", what);
  else
    printf("%s %s\n", what, strerrorname_np(errno));
}

static void calls(void) {
  struct io_uring_params up = {0};
  long r = syscall(__NR_io_uring_setup, 1, &up);
  report("io_uring_setup", r);
  if (r >= 0) close((int)r);
  /* With no ring, EBADF if the call is let through. */
  report("io_uring_enter", syscall(__NR_io_uring_enter, -1, 0, 0, 0, NULL, 0));
  report("io_uring_register", syscall(__NR_io_uring_register, -1, 0, NULL, 0));

  union bpf_attr a = {0};
  a.map_type = BPF_MAP_TYPE_ARRAY;
  a.key_size = 4;
  a.value_size = 4;
  a.max_entries = 1;
  r = syscall(__NR_bpf, BPF_MAP_CREATE, &a, sizeof a);
  report("bpf", r);
  if (r >= 0) close((int)r);

  /* User-mode faults alone, which needs no privilege. */
  r = syscall(__NR_userfaultfd, O_CLOEXEC | UFFD_USER_MODE_ONLY);
  report("userfaultfd", r);
  if (r >= 0) close((int)r);

  report("keyctl", syscall(__NR_keyctl, KEYCTL_JOIN_SESSION_KEYRING, NULL));
  report("add_key", syscall(__NR_add_key, "user", "lexe-probe", "x", 1, KEY_SPEC_SESSION_KEYRING));
  /* No callout, so no upcall: ENOKEY if the call is let through. */
  report("request_key", syscall(__NR_request_key, "user", "lexe-probe-absent", NULL, 0));

  struct perf_event_attr pe = {0};
  pe.size = sizeof pe;
  pe.type = PERF_TYPE_SOFTWARE;
  pe.config = PERF_COUNT_SW_CPU_CLOCK;
  pe.disabled = 1;
  pe.exclude_kernel = 1;
  pe.exclude_hv = 1;
  r = syscall(__NR_perf_event_open, &pe, 0, -1, -1, 0);
  report("perf_event_open", r);
  if (r >= 0) close((int)r);
}

static void families(void) {
  int types[] = {SOCK_STREAM, SOCK_DGRAM, SOCK_RAW, SOCK_SEQPACKET, SOCK_RDM};
  for (int f = 0; f <= 45; f++) {
    int err = 0;
    for (unsigned i = 0; i < sizeof types / sizeof *types; i++) {
      int fd = socket(f, types[i] | SOCK_CLOEXEC, 0);
      if (fd >= 0) {
        close(fd);
        err = 0;
        break;
      }
      /* The family's own errno over a type's or protocol's. */
      if (!err || errno == EAFNOSUPPORT || errno == EPERM) err = errno;
    }
    if (err)
      printf("%d %s\n", f, strerrorname_np(err));
    else
      printf("%d ok\n", f);
  }
}

static int ipc_make(void) {
  if (shmget(KEY, 4096, IPC_CREAT | 0600) < 0 || semget(KEY, 1, IPC_CREAT | 0600) < 0 ||
      msgget(KEY, IPC_CREAT | 0600) < 0 || shm_open(NAME, O_CREAT | O_RDWR, 0600) < 0 ||
      mq_open(NAME, O_CREAT | O_RDWR, 0600, NULL) == (mqd_t)-1) {
    perror("kernel-probe ipc-make");
    return 1;
  }
  printf("made\n");
  fflush(stdout);
  pause();
  return 0;
}

static void look(const char *what, int found) { printf("%s %s\n", what, found ? "found" : "absent"); }

static void ipc_look(void) {
  look("sysv-shm", shmget(KEY, 0, 0) >= 0);
  look("sysv-sem", semget(KEY, 0, 0) >= 0);
  look("sysv-msg", msgget(KEY, 0) >= 0);
  look("posix-shm", shm_open(NAME, O_RDONLY, 0) >= 0);
  look("posix-mq", mq_open(NAME, O_RDONLY) != (mqd_t)-1);
}

static void connect_to(const char *path) {
  static const struct {
    int type;
    const char *name;
  } types[] = {{SOCK_STREAM, "stream"}, {SOCK_SEQPACKET, "seqpacket"}, {SOCK_DGRAM, "dgram"}};
  struct sockaddr_un sa = {.sun_family = AF_UNIX};
  size_t len = strlen(path);
  if (len >= sizeof sa.sun_path) {
    printf("%s ENAMETOOLONG\n", path);
    return;
  }
  /* An abstract name starts with a NUL, and has none at its end. */
  memcpy(sa.sun_path, path, len);
  int abstract = path[0] == '@';
  if (abstract) sa.sun_path[0] = '\0';
  socklen_t sa_len = offsetof(struct sockaddr_un, sun_path) + len + !abstract;

  int err = EPROTOTYPE;
  for (unsigned i = 0; i < sizeof types / sizeof *types && err == EPROTOTYPE; i++) {
    /* Nonblocking, so that a full backlog fails with EAGAIN at once. */
    int fd = socket(AF_UNIX, types[i].type | SOCK_CLOEXEC | SOCK_NONBLOCK, 0);
    if (fd < 0) {
      err = errno;
      break;
    }
    int r = connect(fd, (struct sockaddr *)&sa, sa_len);
    err = errno;
    close(fd);
    if (r == 0) {
      printf("%s %s\n", path, types[i].name);
      return;
    }
  }
  printf("%s %s\n", path, strerrorname_np(err));
}

int main(int argc, char **argv) {
  const char *mode = argc > 1 ? argv[1] : "";
  if (!strcmp(mode, "calls")) calls();
  else if (!strcmp(mode, "families")) families();
  else if (!strcmp(mode, "ipc-make")) return ipc_make();
  else if (!strcmp(mode, "ipc-look")) ipc_look();
  else if (!strcmp(mode, "connect"))
    for (int i = 2; i < argc; i++) connect_to(argv[i]);
  else {
    fprintf(stderr, "usage: kernel-probe calls|families|ipc-make|ipc-look|connect <path>...\n");
    return 2;
  }
  return 0;
}
