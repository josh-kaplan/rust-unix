//! Tests of sys4.rs: the system calls time, getpid, sync, unlink, chdir,
//! signal and kill.
//!
//! Every call is made as a program makes it, through trap and the table
//! of system calls (`sys`, tests/mod.rs).

use super::*;
use crate::clock::time;
use crate::fio::getf;
use crate::iget::{iaddr, iget, iput};
use crate::inode::IFDIR;
use crate::mmu::KERNBASE;
use crate::param::{NINODE, NPROC, NSIG, SIGHUP, SIGINT, SIGKIL, SIGSYS};
use crate::proc::{SRUN, SZOMB};
use crate::sig::psignal;
use crate::user::{EACCES, EFAULT, EINVAL, ENFILE, ENOENT, ENOTDIR, EPERM, ESRCH};

fn open(path: &str, mode: usize) -> Result<usize, u8> {
    sys(OPEN, [0, ustr(path), mode, 0])
}

/// Close a descriptor. (close leaves r0, where the descriptor is, alone.)
fn close(fd: usize) {
    assert_eq!(sys(CLOSE, [fd, 0, 0, 0]), Ok(fd));
}

fn unlink(path: &str) -> Result<usize, u8> {
    sys(UNLINK, [0, ustr(path), 0, 0])
}

fn chdir(path: &str) -> Result<usize, u8> {
    sys(CHDIR, [0, ustr(path), 0, 0])
}

/// The signal system call: say what signal n is to do to this process, 0
/// to end it or 1 to be ignored. Returns what was said before.
fn signal(n: usize, value: usize) -> Result<usize, u8> {
    sys(SIG, [0, n, value, 0])
}

/// Make a file with these bytes in it, mode 644, and close it.
fn make(path: &str, bytes: &[u8]) {
    let fd = sys(CREAT, [0, ustr(path), 0o644, 0]).unwrap();
    assert_eq!(write_fd(fd, bytes), Ok(bytes.len()));
    close(fd);
}

/// Make a directory with nothing in it, as the mkdir program begins.
fn mkdir(path: &str, mode: u16) {
    let mode = (IALLOC | IFDIR | mode) as usize;
    assert_eq!(sys(MKNOD, [0, ustr(path), mode, 0]), Ok(0), "{path}");
}

/// The number of the inode with this name, or None if there is no such
/// name. (The error number of a system call that has just failed is
/// cleared first, as trap clears it before the next call.)
fn ino_of(path: &str) -> Option<usize> {
    error();
    let ip = lookup(path, 0);
    error();
    ip.map(|ip| {
        let n = inode[ip].i_number.load(Relaxed);
        iput(ip);
        n
    })
}

/// The first word of inode number n as it is on the disk: its mode, which
/// is 0 for an inode that is free.
fn disk_mode(n: usize) -> u16 {
    let (bn, o) = iaddr(n);
    word_of(&on_disk(bn), o)
}

#[test]
fn time_returns_the_kernels_time_in_seconds() {
    let _k = kernel();
    // V6 returns the two halves in r0 and r1. Ours fit in x0.
    let now = time.load(Relaxed);
    assert_eq!(sys(TIME, [0; 4]), Ok(now as usize));
    time.fetch_add(3600, Relaxed);
    assert_eq!(sys(TIME, [0; 4]), Ok(now as usize + 3600));
    time.fetch_sub(3600, Relaxed);
}

#[test]
fn getpid_returns_the_process_id() {
    let _k = kernel();
    // The test is process 1, the one that becomes init.
    assert_eq!(sys(GETPID, [0; 4]), Ok(1));
    assert_eq!(proc[me()].p_pid.load(Relaxed), 1);
}

#[test]
fn sync_writes_the_super_block_and_the_inodes_that_have_changed() {
    let _k = kernel();
    let fs = &mount[0].m_filsys;
    // A new file, still open. Its inode has been taken from the super
    // block's list and filled in, in memory only.
    let fd = sys(CREAT, [0, ustr("/tmp/new"), 0o644, 0]).unwrap();
    let n = ino_of("/tmp/new").unwrap();
    assert_ne!(fs.s_fmod.load(Relaxed), 0, "the super block has changed");
    assert_eq!(disk_mode(n), 0, "on the disk the inode is still free");

    time.fetch_add(100, Relaxed);
    assert_eq!(sys(SYNC, [0; 4]), Ok(0));
    // alloc.rs:update. The super block is block 1, and its layout is
    // filsys.rs:Filsys::write: the count of free blocks in word 2, and
    // the time, high word first, in words 206 and 207.
    assert_eq!(fs.s_fmod.load(Relaxed), 0);
    let sb = on_disk(1);
    assert_eq!(word_of(&sb, 2) as usize, fs.s_nfree.load(Relaxed));
    let now = time.load(Relaxed);
    assert_eq!(
        (word_of(&sb, 206) as u32) << 16 | word_of(&sb, 207) as u32,
        now
    );
    assert_eq!(disk_mode(n), IALLOC | 0o644);

    // Put the clock back, and the time on the disk with it.
    time.fetch_sub(100, Relaxed);
    close(fd);
    assert_eq!(unlink("/tmp/new"), Ok(0));
    assert_eq!(sys(SYNC, [0; 4]), Ok(0));
    assert_eq!(disk_mode(n), 0);
}

#[test]
fn unlink_of_the_last_name_frees_the_inode_and_the_blocks() {
    let _k = kernel();
    let before = census();
    make("/tmp/f", &[b'x'; 1100]);
    let n = ino_of("/tmp/f").unwrap();
    assert_eq!(census().blocks, before.blocks - 3);
    assert_eq!(census().inodes, before.inodes + 1);
    assert_eq!(disk_mode(n), IALLOC | 0o644);
    // Where the name is in the directory: the entry with that inode
    // number in its first two bytes.
    let dir = lookup("/tmp", 0).unwrap();
    let size = inode[dir].i_size.load(Relaxed);
    let at = (0..size)
        .step_by(16)
        .find(|&o| read_at(dir, o, 2) == (n as u16).to_le_bytes())
        .unwrap();
    iput(dir);

    // (unlink returns nothing: r0 is as the program left it.)
    assert_eq!(unlink("/tmp/f"), Ok(0));
    assert_eq!(ino_of("/tmp/f"), None);
    // Nobody has the file open, so the iput at the end of unlink was the
    // last reference to a file with no links (iget.rs:iput).
    assert_eq!(census(), before);
    assert_eq!(disk_mode(n), 0);
    // The entry stays in the directory, with an inode number of 0.
    let dir = lookup("/tmp", 0).unwrap();
    assert_eq!(read_at(dir, at, 4), b"\0\0f\0");
    iput(dir);
}

#[test]
fn unlink_of_one_name_of_two_leaves_the_file_under_the_other() {
    let _k = kernel();
    make("/tmp/a", b"both");
    assert_eq!(sys(LINK, [0, ustr("/tmp/a"), ustr("/tmp/b"), 0]), Ok(0));
    let n = ino_of("/tmp/a").unwrap();
    let during = census();
    assert_eq!(unlink("/tmp/a"), Ok(0));
    assert_eq!(census(), during, "nothing is freed yet");
    assert_eq!(ino_of("/tmp/b"), Some(n));
    let ip = lookup("/tmp/b", 0).unwrap();
    assert_eq!(inode[ip].i_nlink.load(Relaxed), 1);
    assert_eq!(read_at(ip, 0, 10), b"both");
    iput(ip);
    assert_eq!(unlink("/tmp/b"), Ok(0));
    assert_eq!(disk_mode(n), 0);
}

#[test]
fn a_file_unlinked_while_it_is_open_can_be_read_until_it_is_closed() {
    let _k = kernel();
    let before = census();
    make("/tmp/f", &[b'z'; 600]);
    let fd = open("/tmp/f", 2).unwrap();
    assert_eq!(unlink("/tmp/f"), Ok(0));
    // The name has gone at once. The file has not: the open file is a
    // reference to its inode.
    assert_eq!(ino_of("/tmp/f"), None);
    assert_eq!(open("/tmp/f", 0), Err(ENOENT));
    assert_eq!(census().blocks, before.blocks - 2);
    assert_eq!(read_fd(fd, 1000).unwrap(), [b'z'; 600]);
    assert_eq!(write_fd(fd, b"more"), Ok(4), "and written");
    // A file of the same name made meanwhile is another file.
    make("/tmp/f", b"new");
    assert_eq!(sys(SEEK, [fd, 598, 0, 0]), Ok(fd));
    assert_eq!(read_fd(fd, 10).unwrap(), b"zzmore");
    assert_eq!(unlink("/tmp/f"), Ok(0));
    // The last close is the last reference.
    assert_eq!(census().blocks, before.blocks - 2);
    close(fd);
    assert_eq!(census(), before);
}

#[test]
fn unlink_of_a_directory_is_refused_to_an_ordinary_user() {
    let _k = kernel();
    mkdir("/tmp/d", 0o777);
    // /tmp is mode 777, so it is not the directory that refuses: V6
    // "if((ip->i_mode&IFMT)==IFDIR && !suser()) goto out;". A directory
    // unlinked with files in it would leave them out of reach.
    as_user(5, 5, || assert_eq!(unlink("/tmp/d"), Err(EPERM)));
    assert!(ino_of("/tmp/d").is_some());
    let ip = lookup("/tmp/d", 0).unwrap();
    assert_eq!(inode[ip].i_nlink.load(Relaxed), 1);
    iput(ip);
    // The super-user may (the rmdir program is run as him), and is
    // trusted to have looked inside first.
    assert_eq!(unlink("/tmp/d"), Ok(0));
    assert_eq!(ino_of("/tmp/d"), None);
}

#[test]
fn unlink_needs_permission_to_write_the_directory_and_none_for_the_file() {
    let _k = kernel();
    // /etc is mode 755 and the super-user's.
    as_user(5, 5, || assert_eq!(unlink("/etc/motd"), Err(EACCES)));
    assert!(ino_of("/etc/motd").is_some());
    // A file in /tmp that user 5 could not even read.
    let fd = sys(CREAT, [0, ustr("/tmp/secret"), 0o600, 0]).unwrap();
    close(fd);
    as_user(5, 5, || {
        assert_eq!(open("/tmp/secret", 0), Err(EACCES));
        assert_eq!(unlink("/tmp/secret"), Ok(0));
    });
    assert_eq!(ino_of("/tmp/secret"), None);
}

#[test]
fn unlink_of_a_name_that_is_not_there_is_enoent() {
    let _k = kernel();
    let before = census();
    assert_eq!(unlink("/tmp/nothing"), Err(ENOENT));
    assert_eq!(unlink("/nodir/f"), Err(ENOENT));
    let (end, sent) = ignoring(SIGSYS, || sys(UNLINK, [0, KERNBASE, 0, 0]));
    assert_eq!((end, sent), (Err(EFAULT), true));
    assert_eq!(census(), before);
}

/// BUG (PLAN.md, 1; V6's "cannot happen"): unlink finds the name with
/// namei, which gives it the directory, and then fetches the file's own
/// inode with iget. If the file is not in core and the inode table is
/// full, iget fails with ENFILE, and unlink panics: "unlink -- iget".
///
/// The table has 100 entries and a process may hold 15 files open, so
/// seven processes of any user that each open 15 different files fill
/// it, and the next unlink by anybody stops the system. Here the table
/// is filled by hand, as tests/iget.rs fills it, in place of the seven
/// processes; the unlink is a system call like any other.
#[test]
fn bug_unlink_panics_the_kernel_when_the_inode_table_is_full() {
    let _k = kernel();
    make("/tmp/victim", b"");
    let victim = ino_of("/tmp/victim").unwrap();
    // The directory is held open, so that namei finds it in core.
    let dir = open("/tmp", 0).unwrap();
    let dp = file[getf(dir).unwrap()].f_inode.load(Relaxed);
    // Inodes 150 and up are not in use on this disk, and are read into
    // the table all the same. Each is given a link in core, so that the
    // iput below does not take it for a file to be removed.
    let room = NINODE - census().incore.0;
    let held: Vec<usize> = (150..)
        .filter(|&n| n != victim)
        .take(room)
        .map(|n| {
            let ip = iget(rootdev, n).unwrap();
            inode[ip].i_nlink.store(1, Relaxed);
            ip
        })
        .collect();
    assert_eq!(census().incore.0, NINODE);
    console();

    let end = syscall(UNLINK, [0, ustr("/tmp/victim"), 0, 0]);
    assert_eq!(end, Outcome::Panicked("unlink -- iget".to_string()));
    assert!(console().starts_with("Inode table overflow\n\r"));
    assert_eq!(error(), ENFILE);

    // The call was abandoned holding its reference to the directory,
    // which it had unlocked.
    assert_eq!(inode[dp].i_count.load(Relaxed), 2);
    iput(dp);
    for ip in held {
        iput(ip);
    }
    close(dir);
    // With room in the table the same call works.
    assert_eq!(unlink("/tmp/victim"), Ok(0));
}

#[test]
fn chdir_changes_where_a_relative_name_is_looked_up() {
    let _k = kernel();
    let root = u().u_cdir.load(Relaxed);
    let refs = inode[root].i_count.load(Relaxed);
    // (chdir returns nothing: r0 is as the program left it.)
    assert_eq!(chdir("/etc"), Ok(0));
    let fd = open("motd", 0).unwrap();
    assert_eq!(read_fd(fd, 7).unwrap(), b"Welcome");
    close(fd);
    assert_eq!(open("etc/motd", 0), Err(ENOENT), "there is no /etc/etc");
    // The process holds a reference to its current directory, and has
    // given up the one it had to the root.
    let etc = u().u_cdir.load(Relaxed);
    assert_eq!(Some(inode[etc].i_number.load(Relaxed)), ino_of("/etc"));
    assert_eq!(inode[etc].i_count.load(Relaxed), 1);
    assert_eq!(inode[etc].i_flag.load(Relaxed) & ILOCK, 0);
    assert_eq!(inode[root].i_count.load(Relaxed), refs - 1);

    // The name given to chdir is itself looked up from where the process
    // is.
    assert_eq!(chdir("../tmp"), Ok(0));
    make("here", b"");
    assert_eq!(ino_of("here"), ino_of("/tmp/here"));
    assert_eq!(unlink("here"), Ok(0));
    assert_eq!(chdir(".."), Ok(0));
    assert_eq!(u().u_cdir.load(Relaxed), root);
    assert_eq!(inode[root].i_count.load(Relaxed), refs);
}

#[test]
fn chdir_to_what_is_not_a_directory_fails_and_changes_nothing() {
    let _k = kernel();
    assert_eq!(chdir("/usr/man"), Ok(0));
    let before = census();
    let cdir = u().u_cdir.load(Relaxed);
    assert_eq!(chdir("/etc/motd"), Err(ENOTDIR));
    assert_eq!(chdir("/tmp/nothing"), Err(ENOENT));
    assert_eq!(chdir("nothing"), Err(ENOENT));
    let (end, sent) = ignoring(SIGSYS, || sys(CHDIR, [0, KERNBASE, 0, 0]));
    assert_eq!((end, sent), (Err(EFAULT), true));
    assert_eq!(u().u_cdir.load(Relaxed), cdir);
    assert_eq!(census(), before, "each failure gave back what it had found");
    // Still in /usr/man.
    assert_eq!(ino_of("man1"), ino_of("/usr/man/man1"));
    assert_eq!(chdir("/"), Ok(0));
}

#[test]
fn chdir_needs_permission_to_search_the_directory() {
    let _k = kernel();
    // "Execute" permission for a directory is permission to look names
    // up in it. This one is the super-user's alone.
    mkdir("/tmp/d", 0o700);
    let cdir = u().u_cdir.load(Relaxed);
    as_user(5, 5, || assert_eq!(chdir("/tmp/d"), Err(EACCES)));
    assert_eq!(u().u_cdir.load(Relaxed), cdir);
    assert_eq!(unlink("/tmp/d"), Ok(0));
}

#[test]
fn signal_returns_what_was_asked_for_before() {
    let _k = kernel();
    // 0: the signal ends the process. 1: it is ignored.
    assert_eq!(signal(SIGINT, 1), Ok(0));
    assert_eq!(u().u_signal[SIGINT].load(Relaxed), 1);
    assert_eq!(signal(SIGINT, 1), Ok(1));
    assert_eq!(signal(SIGINT, 0), Ok(1));
    assert_eq!(signal(SIGINT, 0), Ok(0));
    // Each signal has its own.
    assert_eq!(signal(NSIG - 1, 1), Ok(0));
    assert_eq!(signal(SIGHUP, 0), Ok(0));
    assert_eq!(signal(NSIG - 1, 0), Ok(1));
}

#[test]
fn signal_refuses_sigkill_and_numbers_that_are_not_signals() {
    let _k = kernel();
    // V6: "if(a<=0 || a>=NSIG || a ==SIGKIL) goto bad;". There must be
    // one signal that always works.
    for n in [0, SIGKIL, NSIG, NSIG + 1, usize::MAX] {
        assert_eq!(signal(n, 1), Err(EINVAL), "{n}");
        assert_eq!(signal(n, 0), Err(EINVAL), "{n}");
    }
    assert_eq!(u().u_signal[SIGKIL].load(Relaxed), 0);
}

#[test]
fn signal_refuses_for_now_the_address_of_a_function_to_call() {
    let _k = kernel();
    // In V6 any other value is the address of a function in the program,
    // which the kernel calls when the signal arrives. That part of
    // sig.c:psig is not translated, and until it is ssig refuses the
    // value (marked TEMPORARY there), where V6 would accept it.
    for value in [2, 3, 0x1000, usize::MAX] {
        assert_eq!(signal(SIGINT, value), Err(EINVAL), "{value:#x}");
    }
    assert_eq!(u().u_signal[SIGINT].load(Relaxed), 0);
}

#[test]
fn signal_forgets_a_signal_of_that_kind_that_has_arrived() {
    let _k = kernel();
    let p = &proc[me()];
    assert_eq!(signal(SIGINT, 1), Ok(0));
    // Control-C is typed, say.
    psignal(me(), SIGINT);
    // An ignored signal stays in p_sig, and the process goes on.
    assert_eq!(sys(GETPID, [0; 4]), Ok(1));
    assert_eq!(p.p_sig.load(Relaxed) as usize, SIGINT);
    // Changing what another signal does leaves it there.
    assert_eq!(signal(SIGHUP, 0), Ok(0));
    assert_eq!(p.p_sig.load(Relaxed) as usize, SIGINT);
    // V6: "if(u.u_procp->p_sig == a) u.u_procp->p_sig = 0;". Without
    // it, the process would be ended by a signal it was ignoring when
    // the signal came, the moment it stopped ignoring it.
    assert_eq!(signal(SIGINT, 0), Ok(1));
    assert_eq!(p.p_sig.load(Relaxed), 0);
}

#[test]
fn kill_of_a_process_that_does_not_exist_is_esrch() {
    let _k = kernel();
    assert_eq!(sys(KILL, [4321, SIGINT, 0, 0]), Err(ESRCH));
    // The caller itself is passed over (V6: "if(p == q) continue;"): a
    // process cannot signal itself by its own number.
    assert_eq!(sys(KILL, [1, SIGINT, 0, 0]), Err(ESRCH));
    assert_eq!(proc[1].p_sig.load(Relaxed), 0);
    // Nor is the scheduler, process 0, anybody's to signal: its process
    // id is 0, which means something else to kill.
    assert_eq!(proc[0].p_sig.load(Relaxed), 0);
}

/// BUG (V6's, marked SECURITY(V6) at sys4.rs:kill): a process id of 0
/// means every process on the caller's terminal. A caller with no
/// terminal has a p_ttyp of 0, and so has every unused entry of the
/// process table: kill "finds" them all, reports success, and leaves the
/// signal in each. newproc does not clear p_sig, so the next process
/// made in such an entry starts life with the signal waiting.
#[test]
fn bug_kill_0_from_a_process_with_no_terminal_signals_the_unused_entries() {
    let _k = kernel();
    assert_eq!(proc[1].p_ttyp.load(Relaxed), 0);
    assert_eq!(sys(KILL, [0, SIGINT, 0, 0]), Ok(0));
    for p in proc[2..].iter() {
        assert_eq!(p.p_stat.load(Relaxed), 0, "no other process");
        assert_eq!(p.p_sig.load(Relaxed) as usize, SIGINT);
        p.p_sig.store(0, Relaxed);
    }
    // Processes 0 and 1 are never signalled this way.
    assert_eq!(proc[0].p_sig.load(Relaxed), 0);
    assert_eq!(proc[1].p_sig.load(Relaxed), 0);
}

/// Make a system call as process 1 while it has a child that is ready to
/// run, and return the error number, 0 for none. On the way out of the
/// call the kernel may choose to run the child (trap.rs, at the end). The
/// call has been carried out all the same, so the test goes back to
/// being process 1 and reads the error where trap left it.
fn call(n: usize, x: [usize; 4]) -> u8 {
    match syscall(n, x) {
        Outcome::Returned(r) => r.error.unwrap_or(0),
        Outcome::Switched(_) => {
            resume(1);
            u().u_error.load(Relaxed)
        }
        end => panic!("system call {n}: {end:?}"),
    }
}

#[test]
fn kill_sends_the_signal_and_the_process_ends_when_it_next_leaves_the_kernel() {
    let _k = kernel();
    // A second process: the test forks. The child is a copy of process
    // 1, ready to run, and never does run here except by the test's hand.
    assert_eq!(call(FORK, [0; 4]), 0);
    let child = (2..NPROC)
        .find(|&i| proc[i].p_ppid.load(Relaxed) == 1)
        .unwrap();
    let cp = &proc[child];
    let pid = cp.p_pid.load(Relaxed);
    assert_eq!(cp.p_stat.load(Relaxed), SRUN);

    // An ordinary user may signal only his own processes, and is told
    // that there is no such process. The child is the super-user's.
    as_user(5, 5, || assert_eq!(call(KILL, [pid, SIGINT, 0, 0]), ESRCH));
    assert_eq!(cp.p_sig.load(Relaxed), 0);
    assert_eq!(call(KILL, [pid, SIGINT, 0, 0]), 0);
    // Sending is all kill does (sig.rs:psignal): the number is left in
    // the child's p_sig, and the child is otherwise as it was.
    assert_eq!(cp.p_sig.load(Relaxed) as usize, SIGINT);
    assert_eq!(cp.p_stat.load(Relaxed), SRUN);
    assert_eq!(proc[1].p_sig.load(Relaxed), 0);

    // The child finds it when it is next about to return to user mode,
    // here from a system call of its own, and exits. With the child gone
    // the kernel runs process 1.
    resume(child);
    assert_eq!(syscall(GETPID, [0; 4]), Outcome::Switched(1));
    assert_eq!(cp.p_stat.load(Relaxed), SZOMB);
    // wait gives the parent the child's number, and in the low byte of
    // its status the signal that ended it.
    let Outcome::Returned(r) = syscall(WAIT, [0; 4]) else {
        panic!("wait did not return");
    };
    assert_eq!(r.result(), Ok(pid));
    assert_eq!(r.x1 & 0o377, SIGINT);
    assert_eq!(cp.p_stat.load(Relaxed), 0);
}
