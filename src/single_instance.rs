//! One running copy per session, through the named mutex the Python version also uses.

use crate::win::{self, NamedMutex};

/// The mutex name shared with `warp_discord_presence.py`, so the two never run at once.
pub const MUTEX_NAME: &str = r"Local\warp_discord_presence";

/// Proof that this is the only running copy; hold it until exit.
pub type InstanceGuard = NamedMutex;

/// Claims the named mutex; returns `None` when another instance already holds it.
pub fn acquire(name: &str) -> anyhow::Result<Option<InstanceGuard>> {
    win::create_named_mutex(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_acquire_sees_the_first_and_release_frees_it() {
        let name = format!(r"Local\warp_rpc_test_{}", std::process::id());
        let first = acquire(&name).unwrap();
        assert!(first.is_some());
        assert!(acquire(&name).unwrap().is_none());
        drop(first);
        assert!(acquire(&name).unwrap().is_some());
    }
}
