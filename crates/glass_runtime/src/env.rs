//! `std.env` (STDLIB.md): reading environment variables behind the `env` capability.

use crate::caps::Capabilities;
use crate::panic::RtResult;

/// `env.get(name)`: the variable's value, or `None` if it isn't set (or the name is empty
/// or contains `=` or NUL, which no variable can have). A value that isn't valid UTF-8 is
/// decoded lossily. Panics (R0009) without `--allow env=NAME` or `--allow env`.
pub fn get(caps: &Capabilities, name: &str) -> RtResult<Option<String>> {
    caps.check_env(name)?;
    if name.is_empty() || name.contains(['=', '\0']) {
        return Ok(None);
    }
    Ok(std::env::var_os(name).map(|v| v.to_string_lossy().into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoped_to_granted_names() {
        // PATH is set in any test environment.
        let none = Capabilities::none();
        assert_eq!(get(&none, "PATH").unwrap_err().code, "R0009");
        let one = Capabilities::from_flags(&["env=PATH"]).unwrap();
        assert!(get(&one, "PATH").unwrap().is_some());
        assert_eq!(get(&one, "HOME").unwrap_err().code, "R0009");
        let all = Capabilities::from_flags(&["env"]).unwrap();
        assert!(get(&all, "PATH").unwrap().is_some());
        assert_eq!(get(&all, "GLASS_SURELY_UNSET_VARIABLE_42").unwrap(), None);
        assert_eq!(get(&all, "A=B").unwrap(), None);
        assert_eq!(get(&all, "").unwrap(), None);
    }
}
