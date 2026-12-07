//! File and inode subroutines used by the system calls.
//!
//! V6: sys/ken/fio.c. Translated: getf, closef, closei, openi, access,
//! suser, ufalloc, falloc. Not yet: owner, which chmod and chown use.

use core::sync::atomic::Ordering::Relaxed;

use crate::alloc::getfs;
use crate::conf::{bdevsw, cdevsw, major, nblkdev, nchrdev};
use crate::file::{FPIPE, FWRITE, file};
use crate::iget::iput;
use crate::inode::{IEXEC, IFBLK, IFCHR, IFMT, IREAD, ITEXT, IWRITE, inode};
use crate::param::{NOFILE, NULL};
use crate::pipe::{rchan, wchan};
use crate::prf::printf;
use crate::slp::wakeup;
use crate::trap::Frame;
use crate::user::{EACCES, EBADF, EMFILE, ENFILE, ENXIO, EPERM, EROFS, ETXTBSY, u};

/// Convert a user supplied file descriptor into a pointer to a file
/// structure. Only task is to check range of the descriptor.
///
/// V6: sys/ken/fio.c:getf.
pub fn getf(f: usize) -> Option<usize> {
    let rf = f;
    if rf < NOFILE {
        let fp = u().u_ofile[rf].load(Relaxed);
        if fp != NULL {
            return Some(fp);
        }
    }
    // bad:
    u().u_error.store(EBADF, Relaxed);
    None
}

/// Internal form of close. Decrement reference count on file structure and
/// call closei on last closef.
///
/// V6: sys/ken/fio.c:closef.
pub fn closef(fp: usize) {
    let rfp = &file[fp];
    // An end of a pipe is going, perhaps for the last time. Wake whoever
    // is asleep at the other end, to look again: a reader then finds the
    // end of the file, and a writer an error.
    if rfp.f_flag.load(Relaxed) & FPIPE != 0 {
        let ip = rfp.f_inode.load(Relaxed);
        inode[ip].i_mode.fetch_and(!(IREAD | IWRITE), Relaxed);
        wakeup(wchan(ip));
        wakeup(rchan(ip));
    }
    if rfp.f_count.load(Relaxed) <= 1 {
        closei(
            rfp.f_inode.load(Relaxed),
            (rfp.f_flag.load(Relaxed) & FWRITE) as usize,
        );
    }
    rfp.f_count.fetch_sub(1, Relaxed);
}

/// Decrement reference count on an inode due to the removal of a
/// referencing file structure. On the last closei, switchout to the close
/// entry point of special device handler. Note that the handler gets called
/// on every open and only on the last close.
///
/// V6: sys/ken/fio.c:closei.
fn closei(ip: usize, rw: usize) {
    let rip = &inode[ip];
    let dev = rip.i_addr[0].load(Relaxed) as i32;
    let maj = major(dev);
    if rip.i_count.load(Relaxed) <= 1 {
        match rip.i_mode.load(Relaxed) & IFMT {
            IFCHR => (cdevsw[maj].d_close)(dev, rw),
            IFBLK => (bdevsw[maj].d_close)(dev, rw),
            _ => {}
        }
    }
    iput(ip);
}

/// openi called to allow handler of special files to initialize and
/// validate before actual IO. Called on all sorts of opens and also on
/// mount.
///
/// V6: sys/ken/fio.c:openi.
pub fn openi(ip: usize, rw: usize) {
    let rip = &inode[ip];
    let dev = rip.i_addr[0].load(Relaxed) as i32;
    let maj = major(dev);
    match rip.i_mode.load(Relaxed) & IFMT {
        IFCHR => {
            if maj >= nchrdev {
                u().u_error.store(ENXIO, Relaxed);
                return;
            }
            (cdevsw[maj].d_open)(dev, rw);
        }
        IFBLK => {
            if maj >= nblkdev {
                u().u_error.store(ENXIO, Relaxed);
                return;
            }
            (bdevsw[maj].d_open)(dev, rw);
        }
        _ => {}
    }
}

/// Check mode permission on inode pointer. Mode is READ, WRITE or EXEC. In
/// the case of WRITE, the read-only status of the file system is checked.
/// Also in WRITE, prototype text segments cannot be written. The mode is
/// shifted to select the owner/group/other fields. The super user is
/// granted all permissions except for EXEC where at least one of the EXEC
/// bits must be on.
///
/// Returns true, and sets u_error, if permission is refused.
///
/// V6: sys/ken/fio.c:access, which returns 1 or 0.
pub fn access(aip: usize, mode: u16) -> bool {
    let ip = &inode[aip];
    let mut m = mode;
    let up = u();
    if m == IWRITE {
        if getfs(ip.i_dev.load(Relaxed)).s_ronly.load(Relaxed) != 0 {
            up.u_error.store(EROFS, Relaxed);
            return true;
        }
        if ip.i_flag.load(Relaxed) & ITEXT != 0 {
            up.u_error.store(ETXTBSY, Relaxed);
            return true;
        }
    }
    let bad = || {
        up.u_error.store(EACCES, Relaxed);
        true
    };
    if up.u_uid.load(Relaxed) == 0 {
        if m == IEXEC && ip.i_mode.load(Relaxed) & (IEXEC | (IEXEC >> 3) | (IEXEC >> 6)) == 0 {
            return bad();
        }
        return false;
    }
    if up.u_uid.load(Relaxed) != ip.i_uid.load(Relaxed) {
        m >>= 3;
        if up.u_gid.load(Relaxed) != ip.i_gid.load(Relaxed) {
            m >>= 3;
        }
    }
    if ip.i_mode.load(Relaxed) & m != 0 {
        return false;
    }
    bad()
}

/// Test if the current user is the super user.
///
/// V6: sys/ken/fio.c:suser.
pub fn suser() -> bool {
    if u().u_uid.load(Relaxed) == 0 {
        return true;
    }
    u().u_error.store(EPERM, Relaxed);
    false
}

/// Allocate a user file descriptor: the lowest one not in use. It is left
/// in r0 (x0), the system call's return value.
///
/// V6: sys/ken/fio.c:ufalloc.
pub fn ufalloc(frame: &mut Frame) -> Option<usize> {
    for i in 0..NOFILE {
        if u().u_ofile[i].load(Relaxed) == NULL {
            frame.x[0] = i as u64;
            return Some(i);
        }
    }
    u().u_error.store(EMFILE, Relaxed);
    None
}

/// Allocate a user file descriptor and a file structure. Initialize the
/// descriptor to point at the file structure.
///
/// no file -- if there are no available file structures.
///
/// V6: sys/ken/fio.c:falloc.
pub fn falloc(frame: &mut Frame) -> Option<usize> {
    let i = ufalloc(frame)?;
    for (fp, f) in file.iter().enumerate() {
        if f.f_count.load(Relaxed) == 0 {
            u().u_ofile[i].store(fp, Relaxed);
            f.f_count.fetch_add(1, Relaxed);
            f.f_offset.store(0, Relaxed);
            return Some(fp);
        }
    }
    printf("no file\n", &[]);
    u().u_error.store(ENFILE, Relaxed);
    None
}
