//! What every user program needs: the entry point, the system calls, and a
//! few functions for printing. Each program in src/bin/ is linked with this.
//!
//! V6's counterpart is the C library, libc.a (source/s4 and source/s5):
//! crt0.s, the code that runs before main, and one small assembly file for
//! each system call.

#![no_std]

use core::arch::{asm, global_asm};
use core::panic::PanicInfo;

// The entry point: where the kernel's exec starts a program. exec has set up
// a stack and left the program's arguments on it, with the stack pointer
// pointing at them. Hand that address to start, below.
//
// V6: source/s4/crt0.s, which does the same for a C program's main.
global_asm!(
    ".global _start",
    "_start:",
    "    mov x0, sp",
    "    bl start",
    "    b .", // start does not return
);

/// Call the program's main with its arguments, and exit with what main
/// returns.
#[unsafe(no_mangle)]
extern "C" fn start(sp: *const usize) -> ! {
    unsafe extern "Rust" {
        // Each program in src/bin defines this.
        safe fn main(args: Args) -> usize;
    }
    // SAFETY: exec left at sp the number of arguments, and after it the
    // pointers to them.
    let argv = unsafe { sp.add(1) } as *const *const u8;
    exit(main(Args { argv }))
}

/// The arguments a program was started with, one at a time. The first is,
/// by convention, the name the program was called by.
///
/// The kernel's exec puts them at the top of the new program's stack: a
/// count, then a pointer to each argument, then a null pointer; each
/// argument is a string of bytes ended by a zero byte (V6: the argc and
/// argv of a C program's main).
pub struct Args {
    argv: *const *const u8,
}

impl Iterator for Args {
    type Item = &'static [u8];

    fn next(&mut self) -> Option<&'static [u8]> {
        // SAFETY: argv points into the list of pointers exec built, which
        // ends with a null pointer, so reading up to that is in bounds.
        // Each pointer is to bytes ending with a zero byte. All of it is at
        // the top of the stack, above anything the program pushes, and
        // nothing writes it, so it is good for as long as the program runs.
        unsafe {
            let p = *self.argv;
            if p.is_null() {
                return None;
            }
            self.argv = self.argv.add(1);
            let mut n = 0;
            while *p.add(n) != 0 {
                n += 1;
            }
            Some(core::slice::from_raw_parts(p, n))
        }
    }
}

// System calls.
//
// The convention is V6's, moved to AArch64. In V6 a call is
// "sys write; buf; count" with the file descriptor in r0, the result comes
// back in r0, and the carry bit is set on error. Here a call is "svc #n",
// where n is V6's number for the call, with the arguments in x0, x1 and
// x2. The result comes back in x0, and the carry flag is set on error, in
// which case x0 is the error number.

/// Make system call N. Returns the result, or Err with the error number.
pub fn sys<const N: usize>(a0: usize, a1: usize, a2: usize) -> Result<usize, usize> {
    let r0: usize;
    let error: usize;
    // SAFETY: svc traps to the kernel, which touches only the user memory
    // the call's arguments name, and changes only x0 and the flags.
    unsafe {
        asm!(
            "svc #{n}",
            "cset {e}, cs", // e = 1 if the carry flag is set
            n = const N,
            inlateout("x0") a0 => r0,
            in("x1") a1,
            in("x2") a2,
            e = lateout(reg) error,
        );
    }
    if error != 0 { Err(r0) } else { Ok(r0) }
}

/// Make system call N, which takes three arguments and nothing in x0.
fn sys3<const N: usize>(a1: usize, a2: usize, a3: usize) -> Result<usize, usize> {
    let r0: usize;
    let error: usize;
    // SAFETY: as for sys.
    unsafe {
        asm!(
            "svc #{n}",
            "cset {e}, cs",
            n = const N,
            inlateout("x0") 0usize => r0,
            in("x1") a1,
            in("x2") a2,
            in("x3") a3,
            e = lateout(reg) error,
        );
    }
    if error != 0 { Err(r0) } else { Ok(r0) }
}

/// Split a file name into the directory it is in and its last part:
/// "/a/b/c" into "/a/b" and "c", "c" into "." and "c", "/c" into "/" and
/// "c".
pub fn split(name: &[u8]) -> (&[u8], &[u8]) {
    match name.iter().rposition(|&c| c == b'/') {
        None => (b".", name),
        Some(0) => (b"/", &name[1..]),
        Some(i) => (&name[..i], &name[i + 1..]),
    }
}

/// A file name made of a directory and a name in it: "dir/name". Returns
/// the buffer and the length used, or None if it does not fit.
pub fn join(dir: &[u8], name: &[u8]) -> Option<([u8; 64], usize)> {
    let mut buf = [0; 64];
    let n = dir.len() + 1 + name.len();
    if n >= buf.len() {
        return None;
    }
    buf[..dir.len()].copy_from_slice(dir);
    buf[dir.len()] = b'/';
    buf[dir.len() + 1..n].copy_from_slice(name);
    Some((buf, n))
}

/// Read up to buf.len() bytes from file descriptor fd. Returns how many
/// were read. From a terminal that is one line; 0 means end of file.
/// V6: sys read, call 3.
pub fn read(fd: usize, buf: &mut [u8]) -> Result<usize, usize> {
    sys::<3>(fd, buf.as_mut_ptr() as usize, buf.len())
}

/// Read one line from file descriptor fd: its bytes up to and including
/// the newline that ends it. Returns how many bytes that was, or 0 at the
/// end of the file. A line that does not fit in buf comes in pieces, and
/// the last line of a file may have no newline.
///
/// This reads one byte at a time: a system call for each. Reading more and
/// keeping what follows the newline for next time would be much faster, but
/// those bytes would then be gone from the file as far as anyone else can
/// tell, and the shell's input is also the input of the commands it runs.
/// V6: source/s1/ed.c:getchar and source/s2/sh.c:readc do the same.
pub fn readline(fd: usize, buf: &mut [u8]) -> Result<usize, usize> {
    let mut n = 0;
    while n < buf.len() {
        if read(fd, &mut buf[n..n + 1])? == 0 {
            break;
        }
        n += 1;
        if buf[n - 1] == b'\n' {
            break;
        }
    }
    Ok(n)
}

/// Write buf to file descriptor fd. Returns how many bytes were written.
/// V6: sys write, call 4.
pub fn write(fd: usize, buf: &[u8]) -> Result<usize, usize> {
    sys::<4>(fd, buf.as_ptr() as usize, buf.len())
}

/// The kernel takes a file name as the address of bytes that end with a
/// zero byte, as C strings do. Copy name into a buffer with a zero after
/// it. Names of 63 bytes at most; a longer one is "no such file".
fn path(name: &[u8]) -> Result<[u8; 64], usize> {
    let mut buf = [0; 64];
    if name.len() >= buf.len() {
        return Err(2); // ENOENT
    }
    buf[..name.len()].copy_from_slice(name);
    Ok(buf)
}

/// Open the file called name: mode 0 to read it, 1 to write, 2 for both.
/// Returns a file descriptor, the lowest number this process is not using.
/// V6: sys open, call 5.
pub fn open(name: &[u8], mode: usize) -> Result<usize, usize> {
    let p = path(name)?;
    sys::<5>(0, p.as_ptr() as usize, mode)
}

/// Stop using file descriptor fd. V6: sys close, call 6.
pub fn close(fd: usize) -> Result<usize, usize> {
    sys::<6>(fd, 0, 0)
}

/// Make an empty file called name, with permission bits mode, and open it
/// for writing. If there is a file of that name already, empty it instead.
/// V6: sys creat, call 8.
pub fn creat(name: &[u8], mode: usize) -> Result<usize, usize> {
    let p = path(name)?;
    sys::<8>(0, p.as_ptr() as usize, mode)
}

/// Give the file called name a second name, new. V6: sys link, call 9.
pub fn link(name: &[u8], new: &[u8]) -> Result<usize, usize> {
    let p = path(name)?;
    let q = path(new)?;
    sys::<9>(0, p.as_ptr() as usize, q.as_ptr() as usize)
}

/// Make a file of any kind: mode includes the type bits (IFDIR, IFCHR,
/// IFBLK), and addr is the device number for a device file. For the
/// super-user only. V6: sys mknod, call 14.
pub fn mknod(name: &[u8], mode: usize, addr: usize) -> Result<usize, usize> {
    let p = path(name)?;
    sys3::<14>(p.as_ptr() as usize, mode, addr)
}

/// Remove the name from its directory. The file goes when its last name
/// has gone and no process has it open. V6: sys unlink, call 10.
pub fn unlink(name: &[u8]) -> Result<usize, usize> {
    let p = path(name)?;
    sys::<10>(0, p.as_ptr() as usize, 0)
}

/// Move the position in file fd that the next read or write starts at, to
/// offset bytes from: the start of the file (whence 0), where it is now
/// (1), or the end (2). V6: sys seek, call 19.
pub fn seek(fd: usize, offset: usize, whence: usize) -> Result<usize, usize> {
    sys::<19>(fd, offset, whence)
}

/// Make the directory called name the current directory: the one a file
/// name that does not start with / is looked up in.
/// V6: sys chdir, call 12.
pub fn chdir(name: &[u8]) -> Result<usize, usize> {
    let p = path(name)?;
    sys::<12>(0, p.as_ptr() as usize, 0)
}

/// A second file descriptor for the open file fd: the lowest number not in
/// use. The two share one position in the file.
/// V6: sys dup, call 41.
pub fn dup(fd: usize) -> Result<usize, usize> {
    sys::<41>(fd, 0, 0)
}

/// What the kernel knows about a file apart from its name and contents:
/// what stat and fstat report. It is the file's inode.
///
/// V6: the kernel fills in 36 bytes (sys/ken/sys3.c:stat1), which this
/// unpacks.
pub struct Stat {
    /// The device the file is on, and its inode number there. Together
    /// they identify the file.
    pub dev: u16,
    pub ino: u16,
    /// Type and permissions: the IF constants below, and nine permission
    /// bits.
    pub mode: u16,
    /// How many directory entries name this file.
    pub nlink: u8,
    /// Owner and group.
    pub uid: u8,
    pub gid: u8,
    /// Size in bytes.
    pub size: usize,
    /// The block numbers. For a device file, addr[0] is the device number:
    /// major in the high byte, minor in the low.
    pub addr: [u16; 8],
    /// When the file was last read and last changed, in seconds since 1970.
    pub atime: u32,
    pub mtime: u32,
}

/// Stat.mode: the bits that give the type of file...
pub const IFMT: u16 = 0o60000;
/// ...a directory,
pub const IFDIR: u16 = 0o40000;
/// a character device,
pub const IFCHR: u16 = 0o20000;
/// or a block device. An ordinary file has none of them.
pub const IFBLK: u16 = 0o60000;

impl Stat {
    pub fn is_dir(&self) -> bool {
        self.mode & IFMT == IFDIR
    }

    /// Unpack the kernel's 36 bytes: 16-bit words, low byte first, except
    /// that sizes and times have their high part first.
    fn unpack(b: &[u8; 36]) -> Stat {
        let w = |i: usize| u16::from_le_bytes([b[2 * i], b[2 * i + 1]]);
        let long = |i: usize| (w(i) as u32) << 16 | w(i + 1) as u32;
        let mut addr = [0; 8];
        for (i, a) in addr.iter_mut().enumerate() {
            *a = w(6 + i);
        }
        Stat {
            dev: w(0),
            ino: w(1),
            mode: w(2),
            nlink: b[6],
            uid: b[7],
            gid: b[8],
            size: (b[9] as usize) << 16 | w(5) as usize,
            addr,
            atime: long(14),
            mtime: long(16),
        }
    }
}

/// Look up the file called name. V6: sys stat, call 18.
pub fn stat(name: &[u8]) -> Result<Stat, usize> {
    let p = path(name)?;
    let mut b = [0u8; 36];
    sys::<18>(0, p.as_ptr() as usize, b.as_mut_ptr() as usize)?;
    Ok(Stat::unpack(&b))
}

/// The same for an open file. V6: sys fstat, call 28.
pub fn fstat(fd: usize) -> Result<Stat, usize> {
    let mut b = [0u8; 36];
    sys::<28>(fd, b.as_mut_ptr() as usize, 0)?;
    Ok(Stat::unpack(&b))
}

/// Write everything the kernel is holding in memory to the disk.
/// V6: sys sync, call 36.
pub fn sync() {
    let _ = sys::<36>(0, 0, 0);
}

/// The time in seconds since 1970. V6: sys time, call 13.
pub fn time() -> usize {
    sys::<13>(0, 0, 0).unwrap_or(0)
}

/// This process's id. V6: sys getpid, call 20.
pub fn getpid() -> usize {
    sys::<20>(0, 0, 0).unwrap_or(0)
}

/// End this process. `code` is passed to the parent's wait.
/// V6: sys exit, call 1.
pub fn exit(code: usize) -> ! {
    let _ = sys::<1>(code, 0, 0);
    // The kernel does not come back from exit.
    loop {
        core::hint::spin_loop();
    }
}

/// Make a copy of this process. Returns Ok(0) in the new process (the
/// child) and Ok(child's process id) in the original (the parent).
/// V6: sys fork, call 2.
///
/// The kernel returns to both processes, and tells them apart V6's way:
/// the child resumes at the instruction after the trap, and the parent one
/// instruction further on. So the instruction after the trap is a branch,
/// which only the child executes.
pub fn fork() -> Result<usize, usize> {
    let r0: usize;
    let error: usize;
    let child: usize;
    // SAFETY: svc traps to the kernel, which changes only x0 and the flags.
    // The child gets its own copy of all of this process's memory.
    unsafe {
        asm!(
            "svc #2",
            "b 2f",             // the child resumes here
            "cset {e}, cs",     // the parent resumes here: e = 1 on error
            "mov {c}, #0",
            "b 3f",
            "2:",
            "mov {e}, #0",
            "mov {c}, #1",
            "3:",
            inlateout("x0") 0usize => r0,
            e = lateout(reg) error,
            c = lateout(reg) child,
        );
    }
    if error != 0 {
        Err(r0)
    } else if child != 0 {
        Ok(0)
    } else {
        Ok(r0)
    }
}

/// Replace the program this process is running with the one in the file
/// called name, and start it with the arguments args. The process stays
/// the same one: same process id, same open files. On success this does not
/// return, because the program that called it is gone. It returns the error
/// number if it failed.
/// V6: sys exec, call 11.
///
/// The kernel wants the arguments as C has them: an array of pointers to
/// strings that each end with a zero byte, the array ended by a null
/// pointer. This builds that from args. At most 63 arguments and, as in
/// the kernel, 510 bytes.
pub fn exec(name: &[u8], args: &[&[u8]]) -> usize {
    const E2BIG: usize = 7;
    let Ok(p) = path(name) else {
        return 2; // ENOENT
    };
    let mut strings = [0u8; 512];
    let mut argv = [0usize; 64];
    if args.len() >= argv.len() {
        return E2BIG;
    }
    let mut n = 0;
    for (i, arg) in args.iter().enumerate() {
        if n + arg.len() >= strings.len() {
            return E2BIG;
        }
        strings[n..n + arg.len()].copy_from_slice(arg);
        argv[i] = strings.as_ptr() as usize + n;
        n += arg.len() + 1;
    }
    match sys::<11>(0, p.as_ptr() as usize, argv.as_ptr() as usize) {
        Ok(_) => 0,
        Err(e) => e,
    }
}

/// Make system call N, which takes no arguments and returns two values, in
/// x0 and x1 (V6: r0 and r1).
fn sys_pair<const N: usize>() -> Result<(usize, usize), usize> {
    let r0: usize;
    let r1: usize;
    let error: usize;
    // SAFETY: svc traps to the kernel, which changes only x0, x1 and the
    // flags.
    unsafe {
        asm!(
            "svc #{n}",
            "cset {e}, cs",
            n = const N,
            inlateout("x0") 0usize => r0,
            lateout("x1") r1,
            e = lateout(reg) error,
        );
    }
    if error != 0 { Err(r0) } else { Ok((r0, r1)) }
}

/// Wait for a child process to end. Returns its process id and its status:
/// the exit code in the high byte, and in the low byte a non-zero value if
/// the kernel killed it. Err if this process has no children.
/// V6: sys wait, call 7.
pub fn wait() -> Result<(usize, usize), usize> {
    sys_pair::<7>()
}

/// Make a pipe. Returns two file descriptors: what is written to the
/// second can be read from the first. A read waits if the pipe is empty,
/// and returns 0, the end of the file, when it is empty and nothing has
/// the writing end open any more. A write waits if the pipe is full (it
/// holds 4096 bytes), and fails if nothing has the reading end open.
///
/// A pipe is only useful to two processes, and they get to share one by
/// fork: the child has all its parent's open files.
/// V6: sys pipe, call 42.
pub fn pipe() -> Result<(usize, usize), usize> {
    sys_pair::<42>()
}

/// The signals a program is likely to meet (V6: sys/param.h).
/// The interrupt key, control-C.
pub const SIGINT: usize = 2;
/// The quit key, control-\.
pub const SIGQIT: usize = 3;
/// kill: the one signal that cannot be ignored.
pub const SIGKIL: usize = 9;
/// Writing to a pipe that nobody will read.
pub const SIGPIPE: usize = 13;

/// Say what signal number sig is to do to this process from now on: be
/// ignored, or (the way every process starts) end it. Returns whether it
/// was being ignored before.
///
/// A signal is how the kernel, or another process, stops a program from
/// outside: the interrupt key sends SIGINT to every process started from
/// the terminal. Children get their parent's settings, and "ignore"
/// survives exec.
/// V6: sys signal, call 48, which can also name a function for the
/// kernel to call when the signal arrives. Ours cannot yet.
pub fn signal(sig: usize, ignore: bool) -> Result<bool, usize> {
    sys::<48>(0, sig, ignore as usize).map(|old| old != 0)
}

/// Send signal number sig to the process with id pid, or with pid 0 to
/// every process on this one's terminal. V6: sys kill, call 37.
pub fn kill(pid: usize, sig: usize) -> Result<(), usize> {
    sys::<37>(pid, sig, 0).map(|_| ())
}

/// Print a string on the standard output (file descriptor 1).
pub fn print(s: &[u8]) {
    let _ = write(1, s);
}

/// Print a string on the standard error output (file descriptor 2), which
/// stays the terminal when the standard output goes to a file.
pub fn eprint(s: &[u8]) {
    let _ = write(2, s);
}

/// Print a number in decimal.
pub fn printn(n: usize) {
    putn(1, n);
}

/// Print a number in decimal on the standard error output.
pub fn eprintn(n: usize) {
    putn(2, n);
}

fn putn(fd: usize, mut n: usize) {
    let mut digits = [0u8; 20];
    let mut i = digits.len();
    loop {
        i -= 1;
        digits[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    let _ = write(fd, &digits[i..]);
}

/// Say on the standard error output that a program could not do something
/// with a file, and the kernel's error number for why (V6: sys/user.h; 2 is
/// "no such file"). Prints "prog: name: error 2".
pub fn error(prog: &[u8], name: &[u8], e: usize) {
    eprint(prog);
    eprint(b": ");
    eprint(name);
    eprint(b": error ");
    eprintn(e);
    eprint(b"\n");
}

/// Rust requires a program to say what happens on a panic (an array index
/// out of range, for example). There is nobody to tell yet: exit with a
/// status no program uses on purpose.
#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    exit(255)
}
