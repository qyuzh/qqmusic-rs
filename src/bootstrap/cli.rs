use std::ffi::OsString;

/// Parsed top-level process mode for the desktop binary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CliAction {
    Run(RunOptions),
    RefreshSession,
    SmokeTest,
}

/// Startup switches that only apply to the normal desktop application mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct RunOptions {
    pub open_login_on_start: bool,
    pub start_hidden: bool,
}

impl CliAction {
    pub(super) fn parse(arguments: impl IntoIterator<Item = OsString>) -> Self {
        let arguments = arguments.into_iter().collect::<Vec<_>>();
        if arguments
            .iter()
            .any(|argument| argument == "--refresh-session")
        {
            return Self::RefreshSession;
        }
        if arguments.iter().any(|argument| argument == "--smoke-test") {
            return Self::SmokeTest;
        }
        Self::Run(RunOptions {
            open_login_on_start: arguments.iter().any(|argument| argument == "--open-login"),
            start_hidden: arguments.iter().any(|argument| argument == "--hidden"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(arguments: &[&str]) -> CliAction {
        CliAction::parse(arguments.iter().map(OsString::from))
    }

    #[test]
    fn parses_desktop_startup_options() {
        assert_eq!(
            parse(&["--hidden", "--open-login"]),
            CliAction::Run(RunOptions {
                open_login_on_start: true,
                start_hidden: true,
            })
        );
        assert_eq!(parse(&[]), CliAction::Run(RunOptions::default()));
    }

    #[test]
    fn diagnostic_modes_take_precedence_over_desktop_options() {
        assert_eq!(
            parse(&["--hidden", "--smoke-test", "--refresh-session"]),
            CliAction::RefreshSession
        );
        assert_eq!(parse(&["--hidden", "--smoke-test"]), CliAction::SmokeTest);
    }
}
