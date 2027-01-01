//! The checks every computer passes, run on this crate's and on `lexebot`'s.

use std::{
    fs::Permissions,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use crate::computer::{
    Computer, ComputerError, DirEntry, EntryKind, Exec, ExecEvent, ExecStream,
    ExitStatus,
};

/// `args`, owned.
pub fn argv(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

/// `script`, run by `sh`.
pub fn sh(script: &str) -> Exec {
    Exec {
        argv: argv(&["sh", "-c", script]),
        ..Exec::default()
    }
}

/// Whether process `pid` has gone, waiting a while for it to.
pub async fn gone(pid: i32) -> bool {
    for _ in 0..500 {
        // SAFETY: Signal 0 only checks that the process exists.
        if unsafe { libc::kill(pid, 0) } != 0 {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    false
}

/// The pid a command prints first, to standard output or, if `stderr`, to
/// standard error.
pub async fn pid(events: &mut ExecStream, stderr: bool) -> i32 {
    loop {
        match (events.next().await, stderr) {
            (Some(ExecEvent::Stdout(pid)), false)
            | (Some(ExecEvent::Stderr(pid)), true) => {
                return String::from_utf8(pid).unwrap().trim().parse().unwrap();
            }
            (Some(ExecEvent::Stdout(_) | ExecEvent::Stderr(_)), _) => (),
            (other, _) => panic!("No pid: {other:?}"),
        }
    }
}

/// Runs the checks every computer passes on `computer`, whose home is
/// `home`, where it can run `sh`.
pub async fn check_computer(computer: &dyn Computer, home: &Path) {
    // Output, in order, and the exit code.
    let exec = sh("echo out; echo err >&2; exit 3");
    let (stdout, stderr, status) =
        computer.exec(exec).await.unwrap().output().await;
    assert_eq!((&stdout[..], &stderr[..]), (&b"out\n"[..], &b"err\n"[..]));
    assert_eq!(status, Some(ExitStatus::Code(3)));

    // Standard input, the working directory, and the environment.
    std::fs::create_dir(home.join("sub")).unwrap();
    let exec = Exec {
        argv: argv(&["sh", "-c", "pwd; echo $GREETING; cat"]),
        cwd: Some(PathBuf::from("sub")),
        env: vec![("GREETING".to_owned(), "hello".to_owned())],
        stdin: b"piped".to_vec(),
        ..Exec::default()
    };
    let (stdout, _, status) = computer.exec(exec).await.unwrap().output().await;
    let stdout = String::from_utf8(stdout).unwrap();
    let sub = home.join("sub").canonicalize().unwrap();
    let sub = sub.display();
    assert_eq!(stdout, format!("{sub}\nhello\npiped"));
    assert_eq!(status, Some(ExitStatus::Code(0)));

    // A timeout kills it. It must print first, and a loaded machine can take
    // hundreds of milliseconds to start the shell, so it has a second.
    let exec = Exec {
        timeout: Some(Duration::from_secs(1)),
        ..sh("echo started; sleep 30")
    };
    let (stdout, _, status) = computer.exec(exec).await.unwrap().output().await;
    assert_eq!(
        (&stdout[..], status),
        (&b"started\n"[..], Some(ExitStatus::Killed))
    );

    // A program that doesn't exist.
    let exec = Exec {
        argv: argv(&["no-such-program-here"]),
        ..Exec::default()
    };
    assert!(computer.exec(exec).await.is_err());

    // Files: written with their parents, read whole or in part, listed.
    computer
        .write(Path::new("docs/a.txt"), b"hello")
        .await
        .unwrap();
    let read = computer.read(Path::new("docs/a.txt"), None).await.unwrap();
    assert_eq!((&read.data[..], read.size), (&b"hello"[..], 5));
    let absolute = home.join("docs/a.txt");
    let read = computer.read(&absolute, Some(1..3)).await.unwrap();
    assert_eq!((&read.data[..], read.size), (&b"el"[..], 5));
    let read = computer.read(&absolute, Some(4..99)).await;
    assert_eq!(read.unwrap().data, b"o");
    let stat = computer.stat(Path::new("docs/a.txt")).await.unwrap();
    assert_eq!((stat.kind, stat.size), (EntryKind::File, 5));
    // Other bytes of the same size, under the same modified time.
    let modified = std::fs::metadata(&absolute).unwrap().modified().unwrap();
    // Two writes in one filesystem clock tick can share a change time.
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut rewrites = 0;
    let changed = loop {
        rewrites += 1;
        std::fs::write(&absolute, b"jello").unwrap();
        let file = std::fs::File::options().write(true).open(&absolute);
        file.unwrap().set_modified(modified).unwrap();
        let moved = computer.stat(Path::new("docs/a.txt")).await.unwrap();
        assert_eq!((moved.size, moved.modified), (5, stat.modified));
        if moved.changed != stat.changed || Instant::now() >= deadline {
            break moved.changed;
        }
        tokio::task::yield_now().await;
    };
    assert_ne!(
        changed, stat.changed,
        "Same change time after {rewrites} rewrites"
    );
    std::fs::write(&absolute, b"hello").unwrap();
    // A directory, what a link leads to, and a pipe no one writes to.
    let stat = computer.stat(Path::new("docs")).await.unwrap();
    assert_eq!((stat.kind, stat.size), (EntryKind::Dir, 0));
    let (link, pipe) = (home.join("sub/link"), home.join("sub/pipe"));
    std::os::unix::fs::symlink(&absolute, &link).unwrap();
    assert_eq!(computer.stat(&link).await.unwrap().kind, EntryKind::File);
    let made = computer.exec(sh("mkfifo sub/pipe")).await.unwrap();
    assert_eq!(made.output().await.2, Some(ExitStatus::Code(0)));
    assert_eq!(computer.stat(&pipe).await.unwrap().kind, EntryKind::Other);
    let missing = computer.stat(Path::new("docs/b.txt")).await;
    assert_eq!(
        missing,
        Err(ComputerError::NotFound(home.join("docs/b.txt")))
    );

    let missing = computer.read(Path::new("docs/b.txt"), None).await;
    assert_eq!(
        missing,
        Err(ComputerError::NotFound(home.join("docs/b.txt")))
    );

    let mut entries = computer.list(Path::new("")).await.unwrap();
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    let names = entries
        .iter()
        .map(|entry| (entry.name.as_str(), entry.kind))
        .collect::<Vec<_>>();
    assert_eq!(names, [("docs", EntryKind::Dir), ("sub", EntryKind::Dir)]);
    let entries = computer.list(Path::new("docs")).await.unwrap();
    assert_eq!(
        entries,
        [DirEntry {
            name: "a.txt".to_owned(),
            kind: EntryKind::File,
            size: 5,
        }]
    );
    assert!(computer.list(Path::new("nowhere")).await.is_err());

    // A path from `~` is from the home directory.
    let read = computer
        .read(Path::new("~/docs/a.txt"), None)
        .await
        .unwrap();
    assert_eq!(read.data, b"hello");
    assert_eq!(computer.list(Path::new("~")).await.unwrap().len(), 2);
    let expanded = computer.expand_home(Path::new("~/docs"));
    assert_eq!(home.join(expanded), home.join("docs"));

    // Appended to, in a directory that exists.
    let path = Path::new;
    computer
        .append(path("docs/a.txt"), b" there", false)
        .await
        .unwrap();
    computer
        .append(path("docs/b.txt"), b"b", false)
        .await
        .unwrap();
    let read = computer.read(path("docs/a.txt"), None).await.unwrap();
    assert_eq!(read.data, b"hello there");
    let appended = computer.append(path("none/a.txt"), b"x", false).await;
    assert!(matches!(appended, Err(ComputerError::NotFound(_))));

    // A directory made where nothing is, in one that exists.
    computer.create_dir(path("docs/sub")).await.unwrap();
    let made = computer.create_dir(path("docs/sub")).await;
    assert_eq!(made, Err(ComputerError::Exists(home.join("docs/sub"))));
    let made = computer.create_dir(path("none/sub")).await;
    assert!(matches!(made, Err(ComputerError::NotFound(_))));

    // Renamed into another directory, over a file only when it may be.
    let (b, moved) = (path("docs/b.txt"), path("docs/sub/b.txt"));
    computer.rename(b, moved, false).await.unwrap();
    let renamed = computer.rename(path("docs/a.txt"), moved, false).await;
    assert_eq!(renamed, Err(ComputerError::Exists(home.join(moved))));
    computer.write(path("docs/c.txt"), b"c").await.unwrap();
    computer
        .rename(path("docs/c.txt"), moved, true)
        .await
        .unwrap();
    let read = computer.read(moved, None).await.unwrap();
    assert_eq!(read.data, b"c");

    // Over a file whose permission bits it takes, and only over one.
    let mode = |path: &Path| {
        let stat = std::fs::metadata(home.join(path)).unwrap();
        stat.permissions().mode() & 0o777
    };
    let new = path("docs/new.sh");
    for bits in [0o755, 0o600, 0o444] {
        let kept = Permissions::from_mode(bits);
        std::fs::set_permissions(home.join(moved), kept).unwrap();
        computer.append(new, b"new", false).await.unwrap();
        computer.replace(new, moved).await.unwrap();
        assert_eq!(mode(moved), bits);
        let read = computer.read(moved, None).await.unwrap();
        assert_eq!(read.data, b"new");
    }
    // One created private is its owner's alone, and stays so.
    for data in [b"n", b"w"] {
        computer.append(new, data, true).await.unwrap();
        assert_eq!(mode(new), 0o600);
    }
    // Never over a link, which stays, as does what it leads to.
    let link = home.join("docs/link");
    std::os::unix::fs::symlink(home.join(moved), &link).unwrap();
    assert!(computer.replace(new, &link).await.is_err());
    assert_eq!(std::fs::read_link(&link).unwrap(), home.join(moved));
    assert_eq!(std::fs::read(&link).unwrap(), b"new");
    std::fs::remove_file(&link).unwrap();
    let replaced = computer.replace(new, path("docs/none")).await;
    let missing = ComputerError::NotFound(home.join("docs/none"));
    assert_eq!(replaced, Err(missing));
    computer.remove(new, false).await.unwrap();

    // A directory removed only empty, unless with what is in it, and never
    // the home.
    let removed = computer.remove(path("docs/sub"), false).await;
    assert!(
        matches!(removed, Err(ComputerError::NotEmpty(_))),
        "{removed:?}"
    );
    computer.remove(path("docs/sub"), true).await.unwrap();
    assert!(computer.list(path("docs/sub")).await.is_err());
    computer.remove(path("docs/a.txt"), false).await.unwrap();
    assert!(computer.list(path("docs")).await.unwrap().is_empty());
    for home in [path(""), path("~"), home] {
        let removed = computer.remove(home, true).await;
        assert!(matches!(removed, Err(ComputerError::PermissionDenied(_))));
        let renamed = computer.rename(home, path("moved"), false).await;
        assert!(matches!(renamed, Err(ComputerError::PermissionDenied(_))));
    }

    // The filesystem that holds the home.
    let disk = computer.disk().await.unwrap();
    assert!(disk.total_bytes > 0, "{disk:?}");
    assert!(disk.free_bytes <= disk.total_bytes, "{disk:?}");
}

/// Checks what happens to what a command starts: it keeps running once the
/// command exits, without holding the command's end, and it is killed with
/// the command on its timeout and once its stream is dropped.
pub async fn check_descendants(computer: &dyn Computer) {
    // At its exit.
    let exec = sh("sleep 30 & echo $!");
    let (stdout, _, status) = computer.exec(exec).await.unwrap().output().await;
    assert_eq!(status, Some(ExitStatus::Code(0)));
    let pid = String::from_utf8(stdout).unwrap().trim().parse().unwrap();
    // SAFETY: Signal 0 only checks that the process exists.
    assert_eq!(unsafe { libc::kill(pid, 0) }, 0, "{pid} was killed");
    // SAFETY: Only sends a signal.
    unsafe { libc::kill(pid, libc::SIGKILL) };

    // At its exit, with what it started writing to its output, which then
    // goes unread. The pid goes to standard error, apart from the writing.
    let writer = "(while true; do echo x; sleep 0.01; done) & echo $! >&2";
    let start = Instant::now();
    let mut events = computer.exec(sh(writer)).await.unwrap();
    let pid = self::pid(&mut events, true).await;
    let (_, _, status) = events.output().await;
    assert_eq!(status, Some(ExitStatus::Code(0)));
    assert!(start.elapsed() < Duration::from_secs(3));
    // SAFETY: Only sends a signal.
    unsafe { libc::kill(pid, libc::SIGKILL) };

    // On its timeout, which comes as what it started still writes. Once the
    // command exits, a 100 ms pause in the writing would end the run, so it
    // exits 50 ms before its timeout, which then comes first however slowly
    // the writer runs.
    let exec = Exec {
        timeout: Some(Duration::from_millis(300)),
        ..sh(&format!("{writer}; sleep 0.25"))
    };
    let mut events = computer.exec(exec).await.unwrap();
    let pid = self::pid(&mut events, true).await;
    let (_, _, status) = events.output().await;
    assert_eq!(status, Some(ExitStatus::Killed));
    assert!(gone(pid).await, "{pid} still runs");

    // Once its stream is dropped.
    let mut events = computer.exec(sh("sleep 30 & echo $!; wait")).await;
    let pid = self::pid(events.as_mut().unwrap(), false).await;
    drop(events);
    assert!(gone(pid).await, "{pid} still runs");
}
