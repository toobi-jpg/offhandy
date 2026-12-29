//! One session at a time acts in a program: the letters of two would mix, and one could move the focus of the other.

use std::sync::Mutex;

/// The programs in which a run acts.
static HELD: Mutex<Vec<u32>> = Mutex::new(Vec::new());

pub struct Hold(Vec<u32>);

impl Hold {
    /// All of these programs or none, so that two runs never wait for each other.
    pub fn of(mut pids: Vec<u32>) -> Option<Hold> {
        let mut held = HELD.lock().unwrap();
        if pids.iter().any(|pid| held.contains(pid)) {
            return None;
        }
        pids.sort();
        pids.dedup();
        held.extend(&pids);
        Some(Hold(pids))
    }

    pub fn has(&self, pids: &[u32]) -> bool {
        pids.iter().all(|pid| self.0.contains(pid))
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        HELD.lock().unwrap().retain(|pid| !self.0.contains(pid));
    }
}
