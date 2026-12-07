//! The system call table.
//!
//! V6: sys/ken/sysent.c.

use crate::pipe::pipe;
use crate::sys1::{exec, fork, rexit, wait};
use crate::sys2::{close, creat, link, mknod, open, read, seek, write};
use crate::sys3::{dup, fstat, stat};
use crate::sys4::{chdir, getpid, gtime, kill, ssig, sync, unlink};
use crate::trap::{Frame, nosys};

/// structure of the system entry table
///
/// V6: sys/ken/trap.c:struct sysent.
pub struct Sysent {
    /// argument count
    pub count: usize,
    /// name of handler
    pub call: fn(&mut Frame),
}

const fn e(count: usize, call: fn(&mut Frame)) -> Sysent {
    Sysent { count, call }
}

/// This table is the switch used to transfer to the appropriate routine for
/// processing a system call. Each row contains the number of arguments
/// expected and a pointer to the routine.
///
/// The numbers are V6's. Calls that are not translated yet are nosys; the
/// comment gives V6's handler.
///
/// V6: sys/ken/sysent.c:sysent.
pub static sysent: [Sysent; 64] = {
    let mut t = [const { e(0, nosys) }; 64];
    //  0 = indir
    t[1] = e(0, rexit); // 1 = exit
    t[2] = e(0, fork); //  2 = fork
    t[3] = e(2, read); //  3 = read
    t[4] = e(2, write); // 4 = write
    t[5] = e(2, open); //  5 = open
    t[6] = e(0, close); // 6 = close
    t[7] = e(0, wait); //  7 = wait
    t[8] = e(2, creat); // 8 = creat
    t[9] = e(2, link); //  9 = link
    t[10] = e(1, unlink); // 10 = unlink
    t[11] = e(2, exec); // 11 = exec
    t[12] = e(1, chdir); // 12 = chdir
    t[13] = e(0, gtime); // 13 = time
    t[14] = e(3, mknod); // 14 = mknod
    // 15 = chmod    16 = chown    17 = break
    t[18] = e(2, stat); // 18 = stat
    t[19] = e(2, seek); // 19 = seek
    // 21 = mount    22 = umount   23 = setuid   24 = getuid
    t[20] = e(0, getpid); // 20 = getpid
    // 25 = stime    26 = ptrace   31 = stty     32 = gtty
    t[28] = e(1, fstat); // 28 = fstat
    // 34 = nice     35 = sleep
    t[36] = e(0, sync); // 36 = sync
    t[37] = e(1, kill); // 37 = kill
    // 38 = switch
    t[41] = e(0, dup); // 41 = dup
    t[42] = e(0, pipe); // 42 = pipe
    // 43 = times    44 = prof     46 = setgid   47 = getgid
    t[48] = e(2, ssig); // 48 = sig
    t
};
