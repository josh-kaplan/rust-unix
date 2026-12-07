//! System calls on files: read, write, open, creat, close, seek, link,
//! mknod.
//!
//! V6: sys/ken/sys2.c. Translated: read, write, rdwr, open, creat, open1,
//! close, seek, link, mknod. Not yet: sslep.

use core::sync::atomic::Ordering::Relaxed;

use crate::file::{FPIPE, FREAD, FWRITE, file};
use crate::fio::{access, closef, falloc, getf, openi, suser};
use crate::iget::{iput, itrunc, maknode, prele, wdir};
use crate::inode::{IFDIR, IFMT, ILOCK, IREAD, ISVTX, IUPD, IWRITE, inode};
use crate::nami::{namei, uchar};
use crate::param::NULL;
use crate::pipe::{readp, writep};
use crate::rdwri::{readi, writei};
use crate::trap::Frame;
use crate::user::{EBADF, EEXIST, EISDIR, EMLINK, ESPIPE, EXDEV, u};

/// read system call
///
/// V6: sys/ken/sys2.c:read.
pub fn read(frame: &mut Frame) {
    rdwr(frame, FREAD);
}

/// write system call
///
/// V6: sys/ken/sys2.c:write.
pub fn write(frame: &mut Frame) {
    rdwr(frame, FWRITE);
}

/// common code for read and write calls: check permissions, set base,
/// count, and offset, and switch out to readi, writei, or pipe code.
///
/// V6: sys/ken/sys2.c:rdwr. The file descriptor is in r0 (x0), the buffer
/// and the count are the arguments, and the number of bytes moved comes
/// back in r0.
fn rdwr(frame: &mut Frame, mode: u8) {
    let up = u();
    let m = mode;
    let Some(fpi) = getf(frame.x[0] as usize) else {
        return;
    };
    let fp = &file[fpi];
    if fp.f_flag.load(Relaxed) & m == 0 {
        up.u_error.store(EBADF, Relaxed);
        return;
    }
    up.u_base.store(up.u_arg[0].load(Relaxed), Relaxed);
    up.u_count.store(up.u_arg[1].load(Relaxed), Relaxed);
    up.u_segflg.store(0, Relaxed);
    if fp.f_flag.load(Relaxed) & FPIPE != 0 {
        if m == FREAD {
            readp(fpi);
        } else {
            writep(fpi);
        }
    } else {
        up.u_offset.store(fp.f_offset.load(Relaxed), Relaxed);
        if m == FREAD {
            readi(fp.f_inode.load(Relaxed));
        } else {
            writei(fp.f_inode.load(Relaxed));
        }
        // V6: dpadd(fp->f_offset, u.u_arg[1]-u.u_count);
        let moved = up.u_arg[1].load(Relaxed) - up.u_count.load(Relaxed);
        fp.f_offset.fetch_add(moved, Relaxed);
    }
    frame.x[0] = (up.u_arg[1].load(Relaxed) - up.u_count.load(Relaxed)) as u64;
}

/// open system call
///
/// V6: sys/ken/sys2.c:open. The arguments are the name and the mode: 0 to
/// read, 1 to write, 2 for both. Adding 1 turns that into FREAD, FWRITE or
/// the two together.
pub fn open(frame: &mut Frame) {
    let Some(ip) = namei(&mut uchar, 0) else {
        return;
    };
    let mode = u().u_arg[1].fetch_add(1, Relaxed) + 1;
    open1(frame, ip, mode as u8, 0);
}

/// creat system call
///
/// V6: sys/ken/sys2.c:creat. The arguments are the name and the permission
/// bits for a new file. A file that exists already is emptied instead, and
/// keeps its permissions.
pub fn creat(frame: &mut Frame) {
    match namei(&mut uchar, 1) {
        None => {
            if u().u_error.load(Relaxed) != 0 {
                return;
            }
            let mode = u().u_arg[1].load(Relaxed) as u16 & 0o7777 & !ISVTX;
            let Some(ip) = maknode(mode) else {
                return;
            };
            open1(frame, ip, FWRITE, 2);
        }
        Some(ip) => open1(frame, ip, FWRITE, 1),
    }
}

/// common code for open and creat. Check permissions, allocate an open file
/// structure, and call the device open routine if any.
///
/// ip is locked. trf is 0 for open, 1 for creat of a file that exists (it
/// is to be truncated), and 2 for creat of a new file (whose permissions do
/// not apply to the process creating it).
///
/// V6: sys/ken/sys2.c:open1.
fn open1(frame: &mut Frame, ip: usize, mode: u8, trf: usize) {
    let up = u();
    let rip = ip;
    let m = mode;
    'out: {
        if trf != 2 {
            if m & FREAD != 0 {
                access(rip, IREAD);
            }
            if m & FWRITE != 0 {
                access(rip, IWRITE);
                if inode[rip].i_mode.load(Relaxed) & IFMT == IFDIR {
                    up.u_error.store(EISDIR, Relaxed);
                }
            }
        }
        if up.u_error.load(Relaxed) != 0 {
            break 'out;
        }
        if trf != 0 {
            itrunc(rip);
        }
        prele(rip);
        let Some(fp) = falloc(frame) else {
            break 'out;
        };
        file[fp].f_flag.store(m & (FREAD | FWRITE), Relaxed);
        file[fp].f_inode.store(rip, Relaxed);
        // falloc left the new file descriptor in r0.
        let i = frame.x[0] as usize;
        openi(rip, (m & FWRITE) as usize);
        if up.u_error.load(Relaxed) == 0 {
            return;
        }
        up.u_ofile[i].store(NULL, Relaxed);
        file[fp].f_count.fetch_sub(1, Relaxed);
    }
    // out:
    iput(rip);
}

/// close system call
///
/// V6: sys/ken/sys2.c:close.
pub fn close(frame: &mut Frame) {
    let fd = frame.x[0] as usize;
    let Some(fp) = getf(fd) else {
        return;
    };
    u().u_ofile[fd].store(NULL, Relaxed);
    closef(fp);
}

/// seek system call
///
/// V6: sys/ken/sys2.c:seek. The file descriptor is in r0; the arguments
/// are an offset and what it is measured from: 0 the start of the file,
/// 1 the current position, 2 the end. V6 has three more, 3 to 5, the same
/// with the offset counted in 512-byte blocks, because its offset argument
/// is a 16-bit number and could not otherwise reach past 64K. Ours is 64
/// bits, and they are left out.
pub fn seek(frame: &mut Frame) {
    let up = u();
    let Some(fp) = getf(frame.x[0] as usize) else {
        return;
    };
    let fp = &file[fp];
    if fp.f_flag.load(Relaxed) & FPIPE != 0 {
        up.u_error.store(ESPIPE, Relaxed);
        return;
    }
    let t = up.u_arg[1].load(Relaxed);
    let mut n = up.u_arg[0].load(Relaxed);
    match t {
        1 => n = n.wrapping_add(fp.f_offset.load(Relaxed)),
        0 => {}
        _ => {
            let size = inode[fp.f_inode.load(Relaxed)].i_size.load(Relaxed);
            n = n.wrapping_add(size);
        }
    }
    fp.f_offset.store(n, Relaxed);
}

/// link system call: give an existing file another name. The arguments are
/// the name it has and the name to add. Afterwards the two names are equal:
/// neither is the "real" one, and the file lasts until both are removed.
///
/// V6: sys/ken/sys2.c:link.
pub fn link(_frame: &mut Frame) {
    let up = u();
    let Some(ip) = namei(&mut uchar, 0) else {
        return;
    };
    'out: {
        // The link count is one signed byte, on the disk and here.
        // V6: if(ip->i_nlink >= 127)
        if inode[ip].i_nlink.load(Relaxed) == i8::MAX {
            up.u_error.store(EMLINK, Relaxed);
            break 'out;
        }
        // Only the super-user may link to a directory: mkdir needs to, for
        // "." and "..", and anyone else could make loops in the tree.
        if inode[ip].i_mode.load(Relaxed) & IFMT == IFDIR && !suser() {
            break 'out;
        }
        // unlock to avoid possibly hanging the namei
        // (the second name may lead through, or to, the same inode)
        inode[ip].i_flag.fetch_and(!ILOCK, Relaxed);
        up.u_dirp.store(up.u_arg[1].load(Relaxed), Relaxed);
        if let Some(xp) = namei(&mut uchar, 1) {
            up.u_error.store(EEXIST, Relaxed);
            iput(xp);
        }
        if up.u_error.load(Relaxed) != 0 {
            break 'out;
        }
        // namei left the directory for the new name locked in u_pdir. A
        // directory entry holds an inode number, which means nothing on
        // another device.
        let pdir = up.u_pdir.load(Relaxed);
        if inode[pdir].i_dev.load(Relaxed) != inode[ip].i_dev.load(Relaxed) {
            iput(pdir);
            up.u_error.store(EXDEV, Relaxed);
            break 'out;
        }
        wdir(ip);
        inode[ip].i_nlink.fetch_add(1, Relaxed);
        inode[ip].i_flag.fetch_or(IUPD, Relaxed);
    }
    iput(ip);
}

/// mknod system call: make a file of any kind. The arguments are a name, a
/// mode, type bits included, and a value for the first block address, which
/// for a device file is the device number. For the super-user only.
///
/// This is how device files are made, and directories: a new directory is
/// an inode of type directory with no entries, to which the mkdir program
/// then adds "." and ".." with link.
///
/// V6: sys/ken/sys2.c:mknod.
pub fn mknod(_frame: &mut Frame) {
    let up = u();
    if suser()
        && let Some(ip) = namei(&mut uchar, 1)
    {
        up.u_error.store(EEXIST, Relaxed);
        iput(ip);
        return;
    }
    if up.u_error.load(Relaxed) != 0 {
        return;
    }
    let Some(ip) = maknode(up.u_arg[1].load(Relaxed) as u16) else {
        return;
    };
    // SECURITY(V6): the super-user is trusted to give a sensible value. For
    // an ordinary file or a directory it is taken as a block number, and
    // any block of the disk can be named. Only the low 16 bits reach the
    // disk.
    inode[ip].i_addr[0].store(up.u_arg[2].load(Relaxed) & 0xffff, Relaxed);
    iput(ip);
}
