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
}

pub fn parse(args: &[String]) -> Result<Mode, String> {
    let Some(first) = args.first() else {
        return Ok(Mode::Settings);
    };

    let mut first = first.to_lowercase().trim().to_string();
    let mut second = String::new();

    // Windows may pass the handle joined to the switch, as in "/c:1234".
    if first.chars().count() > 2 {
        second = first.chars().skip(3).collect::<String>().trim().to_string();
        first = first.chars().take(2).collect();
    } else if args.len() > 1 {
        second = args[1].trim().to_string();
    }

    match first.as_str() {
        "/c" => Ok(Mode::Settings),
        "/s" => Ok(Mode::Run),
        "/w" => Ok(Mode::Watch),
        "/p" => second
            .parse()
            .map(Mode::Preview)
            .map_err(|_| "Sorry, but the expected window handle was not provided.".to_string()),
        _ => Err(format!(
            "Sorry, but the command line argument '{first}' is not valid."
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
        assert_eq!(parse_all(&["/p", "4242"]), Ok(Mode::Preview(4242)));
        assert_eq!(parse_all(&["/p:4242"]), Ok(Mode::Preview(4242)));
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse_all(&["/p"]).is_err());
        assert!(parse_all(&["/p", "abc"]).is_err());
        assert!(parse_all(&["/x"]).is_err());
    }
}
