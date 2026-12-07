//! Turning a path name into an inode.
//!
//! V6: sys/ken/nami.c. Translated: namei, uchar. Not yet: schar, for names
//! that are in the kernel, which nothing needs before exec.

use core::sync::atomic::Ordering::Relaxed;

use crate::bio::{b_addr, bread, brelse};
use crate::fio::access;
use crate::iget::{iget, iput};
use crate::inode::{IEXEC, IFDIR, IFMT, IUPD, IWRITE, inode, rootdir};
use crate::mmu::fubyte;
use crate::param::DIRSIZ;
use crate::subr::bmap;
use crate::user::{EFAULT, ENOENT, ENOTDIR, u};

/// Convert a pathname into a pointer to an inode. Note that the inode is
/// locked.
///
/// func = function called to get next char of name
///     &uchar if name is in user space
///     &schar if name is in system space
/// flag = 0 if name is sought
///     1 if name is to be created
///     2 if name is to be deleted
///
/// What comes back depends on flag:
///   0: the file's inode, or None with u_error set.
///   1: the same if the file exists. If it does not, but the directory it
///      would be in does, None with u_error *not* set, the directory's
///      inode locked in u_pdir, and u_offset at the place in the directory
///      to write the new entry.
///   2: the inode of the directory the file is in, with the file's entry
///      in u_dent and u_offset just past it.
///
/// V6: sys/ken/nami.c:namei.
pub fn namei(func: &mut dyn FnMut() -> u8, flag: usize) -> Option<usize> {
    let up = u();
    // V6: "out: iput(dp); return(NULL);"
    let out = |dp: usize| {
        iput(dp);
        None
    };

    // If name starts with '/' start from root; otherwise start from current
    // dir.

    let mut dp = up.u_cdir.load(Relaxed);
    let mut c = func();
    if c == b'/' {
        dp = rootdir.load(Relaxed);
    }
    // dp is in core already, so this cannot fail: it locks the inode,
    // waiting if need be, and counts one more reference. V6 ignores the
    // result too.
    let _ = iget(
        inode[dp].i_dev.load(Relaxed),
        inode[dp].i_number.load(Relaxed),
    );
    while c == b'/' {
        c = func();
    }
    if c == b'\0' && flag != 0 {
        up.u_error.store(ENOENT, Relaxed);
        return out(dp);
    }

    // cloop:
    loop {
        // Here dp contains pointer to last component matched.

        if up.u_error.load(Relaxed) != 0 {
            return out(dp);
        }
        if c == b'\0' {
            return Some(dp);
        }

        // If there is another component, dp must be a directory and must
        // have x permission.

        if inode[dp].i_mode.load(Relaxed) & IFMT != IFDIR {
            up.u_error.store(ENOTDIR, Relaxed);
            return out(dp);
        }
        if access(dp, IEXEC) {
            return out(dp);
        }

        // Gather up name into users' dir buffer.

        let mut cp = 0;
        while c != b'/' && c != b'\0' && up.u_error.load(Relaxed) == 0 {
            if cp < DIRSIZ {
                up.u_dbuf[cp].store(c, Relaxed);
                cp += 1;
            }
            c = func();
        }
        while cp < DIRSIZ {
            up.u_dbuf[cp].store(b'\0', Relaxed);
            cp += 1;
        }
        while c == b'/' {
            c = func();
        }
        if up.u_error.load(Relaxed) != 0 {
            return out(dp);
        }

        // Set up to search a directory.

        up.u_offset.store(0, Relaxed);
        up.u_segflg.store(1, Relaxed);
        let mut eo = 0;
        up.u_count
            .store(inode[dp].i_size.load(Relaxed) / (DIRSIZ + 2), Relaxed);
        let mut bp = None;

        // eloop:
        loop {
            // If at the end of the directory, the search failed. Report
            // what is appropriate as per flag.

            if up.u_count.load(Relaxed) == 0 {
                if let Some(bp) = bp {
                    brelse(bp);
                }
                if flag == 1 && c == b'\0' {
                    if access(dp, IWRITE) {
                        return out(dp);
                    }
                    up.u_pdir.store(dp, Relaxed);
                    if eo != 0 {
                        up.u_offset.store(eo - DIRSIZ - 2, Relaxed);
                    } else {
                        inode[dp].i_flag.fetch_or(IUPD, Relaxed);
                    }
                    return None;
                }
                up.u_error.store(ENOENT, Relaxed);
                return out(dp);
            }

            // If offset is on a block boundary, read the next directory
            // block. Release previous if it exists.

            let offset = up.u_offset.load(Relaxed);
            let block = match bp {
                Some(bp) if offset & 0o777 != 0 => bp,
                old => {
                    if let Some(old) = old {
                        brelse(old);
                    }
                    // If bmap fails it returns 0, and this reads block 0:
                    // the boot block, as V6 does.
                    let new = bread(inode[dp].i_dev.load(Relaxed), bmap(dp, offset / 512));
                    bp = Some(new);
                    new
                }
            };

            // Note first empty directory slot in eo for possible creat.
            // String compare the directory entry and the current component.
            // If they do not match, go back to eloop.

            // V6: bcopy(bp->b_addr+(u.u_offset[1]&0777), &u.u_dent,
            //           (DIRSIZ+2)/2);
            let entry = &b_addr(block)[offset & 0o777..];
            for (d, e) in up.u_dent.iter().zip(entry) {
                d.store(e.load(Relaxed), Relaxed);
            }
            up.u_offset.fetch_add(DIRSIZ + 2, Relaxed);
            up.u_count.fetch_sub(1, Relaxed);
            if up.u_ino() == 0 {
                if eo == 0 {
                    eo = up.u_offset.load(Relaxed);
                }
                continue;
            }
            if up
                .u_dbuf
                .iter()
                .zip(up.u_name())
                .any(|(a, b)| a.load(Relaxed) != b.load(Relaxed))
            {
                continue;
            }
            break;
        }

        // Here a component matched in a directory. If there is more
        // pathname, go back to cloop, otherwise return.

        if let Some(bp) = bp {
            brelse(bp);
        }
        if flag == 2 && c == b'\0' {
            if access(dp, IWRITE) {
                return out(dp);
            }
            return Some(dp);
        }
        let dev = inode[dp].i_dev.load(Relaxed);
        iput(dp);
        dp = iget(dev, up.u_ino())?;
    }
}

/// Return the next character from the user string pointed at by dirp.
///
/// V6: sys/ken/nami.c:uchar, which returns -1 for an address the user may
/// not read. As a byte that is 0377; namei stops on u_error either way.
pub fn uchar() -> u8 {
    let up = u();
    let c = fubyte(up.u_dirp.fetch_add(1, Relaxed));
    if c == -1 {
        up.u_error.store(EFAULT, Relaxed);
    }
    c as u8
}
