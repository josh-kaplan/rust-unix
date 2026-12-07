//! The clock interrupt handler.
//!
//! V6: sys/ken/clock.c. Not yet a translation: this is the skeleton of
//! V6's clock, keeping only the timekeeping. The stages that need processes
//! or callouts are comments, to be filled in as those arrive. The line
//! numbers are lines of sys/ken/clock.c.

use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};

use crate::param::HZ;
use crate::slp::{chan, runrun, wakeup};
use crate::timer;

/// Time of day in 60th not in time: ticks since `time` last changed.
///
/// V6: sys/systm.h:lbolt.
pub static lbolt: AtomicUsize = AtomicUsize::new(0);

/// Time in sec from 1970. (Nothing sets the date yet, so for now it counts
/// seconds since boot.)
///
/// V6: sys/systm.h:time, an `int time[2]`: 32 bits held in two 16-bit
/// words, because the PDP-11 has no 32-bit integer.
pub static time: AtomicU32 = AtomicU32::new(0);

/// clock is called straight from the real time clock interrupt.
///
/// V6: sys/ken/clock.c:clock.
pub fn clock() {
    // restart clock
    timer::restart();

    // clock.c 41: display register. The Pi has no front panel.
    // clock.c 49-81: callouts.
    // clock.c 89-97: maintain user/system times; charge the tick to the
    // running process.

    // lightning bolt time-out and time of day
    if lbolt.fetch_add(1, Relaxed) + 1 >= HZ {
        lbolt.fetch_sub(HZ, Relaxed);
        // V6: if(++time[1] == 0) ++time[0]; -- a 32-bit increment by hand.
        let t = time.fetch_add(1, Relaxed) + 1;
        // clock.c 104-106: spl1; tout wakeup (sys sleep).
        if t & 0o3 == 0 {
            runrun.fetch_add(1, Relaxed);
            wakeup(chan(&lbolt));
        }
        // clock.c 111-130: process priorities, the swapper, signals.
    }
}
