//! Set-once platform services used by the engine during load and profiler commands.
use mod_vocab::{
    __private::{RegistrationData, RuleSchema},
    DimensionSettings, ModEntry, PackageInfo,
};
use std::sync::OnceLock;

/// Platform callbacks. All boundary values belong to the engine vocabulary.
/// Every field is a function pointer, so the provider itself is copyable and
/// printable like the callbacks it carries. It is deliberately not comparable:
/// function-pointer addresses are not guaranteed unique or stable across
/// codegen units, so derived equality could call distinct providers equal
/// (merged bodies) or one provider unequal to itself.
#[derive(Clone, Copy, Debug)]
pub struct Platform {
    pub install_packages: fn(&[PackageInfo], &[PackageInfo]),
    pub install_registration_data: fn(RegistrationData),
    pub install_parts:
        fn(&[ModEntry], &RuleSchema<'_>, fn(&DimensionSettings) -> bool) -> Result<(), Vec<String>>,
    pub profiler_is_enabled: fn() -> bool,
    pub profiler_start: fn() -> bool,
    pub profiler_stop: fn(),
    pub profiler_summary: fn() -> String,
    pub profiler_firefox_profile: fn() -> Result<Vec<u8>, String>,
    /// Ends the mod profiler session and returns its calls by (mod, hook) with the count dropped
    /// for want of room, then starts the next session when asked.
    pub profiler_rotate: fn(bool) -> (Vec<ProfilerCall>, u64),
    /// Starts (limit above 0) or ends a trace of the calls of one player's turns (None: all).
    pub profiler_trace_set: fn(Option<u128>, usize),
    /// The traced calls since the last take: mod id, hook, nanoseconds.
    pub profiler_trace_take: fn() -> Vec<(String, String, u64)>,
    /// The player whose turn this thread runs, for the trace.
    pub profiler_set_turn: fn(Option<u128>),
}
/// One mod hook's calls in a profiler session: mod id, hook, calls, inclusive nanoseconds.
pub type ProfilerCall = (String, String, u64, u64);
/// A platform socket access or installation refusal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformRefusal {
    NotInstalled,
    AlreadyInstalled,
}
impl std::fmt::Display for PlatformRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotInstalled => "engine platform socket is not installed",
            Self::AlreadyInstalled => "engine platform socket is already installed",
        })
    }
}
impl std::error::Error for PlatformRefusal {}
static PLATFORM: OnceLock<Platform> = OnceLock::new();
/// Install the process provider once, before engine startup.
// Inline: these wrappers are one OnceLock operation each and are called from
// other crates, where a non-generic function would otherwise stay a call.
#[inline]
pub fn install_platform(provider: Platform) -> Result<(), PlatformRefusal> {
    install(&PLATFORM, provider)
}
#[inline]
fn install(socket: &OnceLock<Platform>, provider: Platform) -> Result<(), PlatformRefusal> {
    socket
        .set(provider)
        .map_err(|_| PlatformRefusal::AlreadyInstalled)
}
/// Obtain the provider, refusing calls before host startup without panicking.
#[inline]
pub fn platform() -> Result<&'static Platform, PlatformRefusal> {
    get(&PLATFORM)
}
#[inline]
fn get(socket: &OnceLock<Platform>) -> Result<&Platform, PlatformRefusal> {
    socket.get().ok_or(PlatformRefusal::NotInstalled)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn provider() -> Platform {
        Platform {
            install_packages: |_, _| {},
            install_registration_data: |_| {},
            install_parts: |_, _, _| Ok(()),
            profiler_is_enabled: || false,
            profiler_start: || true,
            profiler_stop: || {},
            profiler_summary: String::new,
            profiler_firefox_profile: || Ok(Vec::new()),
            profiler_rotate: |_| (Vec::new(), 0),
            profiler_trace_set: |_, _| {},
            profiler_trace_take: Vec::new,
            profiler_set_turn: |_| {},
        }
    }
    #[test]
    fn second_fill_refuses_by_name() {
        let socket = OnceLock::new();
        assert_eq!(install(&socket, provider()), Ok(()));
        let error = install(&socket, provider()).unwrap_err();
        assert_eq!(error, PlatformRefusal::AlreadyInstalled);
        assert_eq!(
            error.to_string(),
            "engine platform socket is already installed"
        );
    }
    #[test]
    fn provider_is_copyable_and_matches_the_installed_one() {
        let socket = OnceLock::new();
        let installed = Platform {
            profiler_summary: || "installed".to_owned(),
            ..provider()
        };
        assert_eq!(install(&socket, installed), Ok(()));
        // Copy: installing did not consume the caller's provider, and the
        // socket holds that provider's callbacks, not merely some provider's.
        // Compared by behaviour, since callback addresses are not identity.
        let held = get(&socket).unwrap();
        assert_eq!((held.profiler_summary)(), "installed");
        assert!((held.profiler_start)());
        assert!(!(held.profiler_is_enabled)());
        let copied = installed;
        assert_eq!((copied.profiler_summary)(), "installed");
        assert!(format!("{installed:?}").contains("profiler_start"));
    }
    #[test]
    fn concurrent_install_has_exactly_one_winner() {
        use std::sync::{Arc, Barrier};
        fn summary_0() -> String {
            "0".to_owned()
        }
        fn summary_1() -> String {
            "1".to_owned()
        }
        fn summary_2() -> String {
            "2".to_owned()
        }
        fn summary_3() -> String {
            "3".to_owned()
        }
        fn summary_4() -> String {
            "4".to_owned()
        }
        fn summary_5() -> String {
            "5".to_owned()
        }
        fn summary_6() -> String {
            "6".to_owned()
        }
        fn summary_7() -> String {
            "7".to_owned()
        }
        let summaries: [fn() -> String; 8] = [
            summary_0, summary_1, summary_2, summary_3, summary_4, summary_5, summary_6,
            summary_7,
        ];
        let socket = Arc::new(OnceLock::new());
        let barrier = Arc::new(Barrier::new(summaries.len()));
        let handles: Vec<_> = summaries
            .into_iter()
            .enumerate()
            .map(|(index, profiler_summary)| {
                let socket = Arc::clone(&socket);
                let barrier = Arc::clone(&barrier);
                std::thread::spawn(move || {
                    let provider = Platform {
                        profiler_summary,
                        ..provider()
                    };
                    barrier.wait();
                    install(&socket, provider).map(|()| index)
                })
            })
            .collect();
        let mut winners = Vec::new();
        let mut refusals = 0;
        for handle in handles {
            match handle.join().unwrap() {
                Ok(index) => winners.push(index),
                Err(PlatformRefusal::AlreadyInstalled) => refusals += 1,
                Err(other) => panic!("unexpected refusal: {other}"),
            }
        }
        // Set-once under contention: one provider lands, the rest are refused,
        // and the socket holds the winner's provider, not a loser's.
        assert_eq!(winners.len(), 1);
        assert_eq!(refusals, summaries.len() - 1);
        assert_eq!(
            (get(&socket).unwrap().profiler_summary)(),
            winners[0].to_string()
        );
    }
    #[test]
    fn call_before_fill_is_refused() {
        assert!(matches!(
            get(&OnceLock::new()),
            Err(PlatformRefusal::NotInstalled)
        ));
    }
}
