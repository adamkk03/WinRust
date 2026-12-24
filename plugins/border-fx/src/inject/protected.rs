//! The hard deny-list for DLL injection: processes BorderFX must NEVER inject into, whatever the user configures.
//!
//! This is a floor, not a preference. It is checked before the user's allow / test list and cannot be overridden. It
//! covers the compositor (dwm.exe -- injecting there is unsafe and pointless), the Windows session/security processes
//! (which are protected and would be a serious safety and stability risk), and BorderFX's own exe. Games and
//! anti-cheat are handled separately by the user-editable `Filters::deny_exe`; this list is for the OS core.

/// Lower-cased exe names that are never injected under any configuration.
#[allow(dead_code)] // consumed by should_inject / the injector (M3.8.3); unit-tested now
const PROTECTED: &[&str] = &[
    "dwm.exe",       // the compositor -- a protected process; injecting is unsafe and fixes nothing
    "csrss.exe",     // client/server runtime subsystem (protected)
    "winlogon.exe",  // logon (protected)
    "wininit.exe",   // session init (protected)
    "services.exe",  // service control manager (protected)
    "lsass.exe",     // local security authority (protected; a well-known injection target for malware -- never)
    "smss.exe",      // session manager (protected)
    "svchost.exe",   // shared service host -- never a sensible or safe target
    "explorer.exe",  // the shell: its windows are the desktop/taskbar, not app windows we decorate
    "taskmgr.exe",   // task manager runs elevated/protected on most systems
    "border-fx.exe", // ourselves
];

/// Whether this (already lower-cased) exe name is on the hard protected deny-list.
#[allow(dead_code)] // called by Config::should_inject (M3.8.3 wires it to the injector); unit-tested now
pub fn is_protected_exe(exe_lower: &str) -> bool {
    PROTECTED.contains(&exe_lower)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_compositor_and_security_core_are_never_injected() {
        for e in ["dwm.exe", "lsass.exe", "csrss.exe", "winlogon.exe", "services.exe", "border-fx.exe"] {
            assert!(is_protected_exe(e), "{e} must be protected");
        }
    }

    #[test]
    fn ordinary_apps_are_not_protected() {
        for e in ["notepad.exe", "chrome.exe", "code.exe", "rust-explorer.exe"] {
            assert!(!is_protected_exe(e), "{e} should not be protected");
        }
    }
}
