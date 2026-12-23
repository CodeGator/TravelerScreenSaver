//! Parsing of the command line switches Windows passes to a screen saver.

#[derive(Debug, PartialEq, Eq)]
pub enum Mode {
    /// `/c`, or no arguments at all.
    Settings,
    /// `/p <handle>`: draw inside the little preview box.
    Preview(isize),
    /// `/s`: run full screen.
    Run,
    /// `/w`: watch for the mouse resting in the hot corner.
    Watch,
    /// `/x`: for the uninstaller. Take away what starts at sign in.
    Forget,
}

pub fn parse(args: &[String]) -> Result<Mode, String> {
    let Some(first) = args.first() else {
        return Ok(Mode::Settings);
    };

    let first = first.trim().to_lowercase();
    // Windows may pass the handle joined to the switch, as in "/c:1234".
    let (switch, joined) = match first.split_once(':') {
        Some((switch, value)) => (switch, Some(value.trim())),
        None => (first.as_str(), None),
    };
    let value = joined.or_else(|| args.get(1).map(|a| a.trim()));

    match switch {
        "/c" => Ok(Mode::Settings),
        "/s" => Ok(Mode::Run),
        "/w" => Ok(Mode::Watch),
        "/x" => Ok(Mode::Forget),
        "/p" => value
            .and_then(|v| v.parse().ok())
            .map(Mode::Preview)
            .ok_or_else(|| "Sorry, but the expected window handle was not provided.".to_string()),
        _ => Err(format!(
            "Sorry, but the command line argument '{switch}' is not valid."
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_all(args: &[&str]) -> Result<Mode, String> {
        parse(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn understands_the_windows_switches() {
        assert_eq!(parse_all(&[]), Ok(Mode::Settings));
        assert_eq!(parse_all(&["/c"]), Ok(Mode::Settings));
        assert_eq!(parse_all(&["/C:132456"]), Ok(Mode::Settings));
        assert_eq!(parse_all(&["/S"]), Ok(Mode::Run));
        assert_eq!(parse_all(&["/w"]), Ok(Mode::Watch));
        assert_eq!(parse_all(&["/x"]), Ok(Mode::Forget));
        assert_eq!(parse_all(&["/p", "4242"]), Ok(Mode::Preview(4242)));
        assert_eq!(parse_all(&["/p:4242"]), Ok(Mode::Preview(4242)));
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse_all(&["/p"]).is_err());
        assert!(parse_all(&["/p", "abc"]).is_err());
        assert!(parse_all(&["/z"]).is_err());
        // Nothing may be run into the switch.
        assert!(parse_all(&["/p1234"]).is_err());
        assert!(parse_all(&["/sjunk"]).is_err());
    }
}
