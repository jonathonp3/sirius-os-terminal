//! Command-line parsing for Capella and xdg-terminal-exec integration.

/// An explicit command to run in Capella's first tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub program: String,
    pub args: Vec<String>,
}

impl Command {
    /// Build argv for `vte::Terminal::spawn_async`.
    pub fn argv(&self) -> Vec<&str> {
        let mut argv = Vec::with_capacity(self.args.len() + 1);
        argv.push(self.program.as_str());
        argv.extend(self.args.iter().map(String::as_str));
        argv
    }
}

/// What the first tab should run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Launch {
    /// Use `$SHELL` (or `/bin/sh`), preserving the historical default.
    Shell,
    Command(Command),
}

/// What Capella should do after reading its command line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Launch(Launch),
    /// Run the stdio MCP bridge instead of opening a window.
    Mcp,
    Version,
    Help,
}

pub const USAGE: &str = "Usage: capella [--version] [--help] [--mcp] [-- COMMAND [ARG...]]\n\nWithout a command, Capella starts $SHELL in the first tab.\n--mcp runs the stdio MCP bridge instead of opening a window.";

/// Parse arguments after the executable name.
///
/// `--` ends Capella's options; everything after it is the command and its
/// arguments, preserved verbatim. A bare non-option argument is also treated
/// as the command. `-e` is accepted as the traditional terminal exec argument.
pub fn parse<I, S>(args: I) -> Result<Action, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut args = args.into_iter().map(Into::into);
    let Some(argument) = args.next() else {
        return Ok(Action::Launch(Launch::Shell));
    };
    match argument.as_str() {
        "--version" => Ok(Action::Version),
        "--help" | "-h" => Ok(Action::Help),
        "--mcp" => Ok(Action::Mcp),
        "--" | "-e" => command_action(args.collect()),
        _ if argument.starts_with('-') && argument != "-" => {
            Err(format!("unknown option '{argument}'"))
        }
        _ => {
            let mut command = vec![argument];
            command.extend(args);
            command_action(command)
        }
    }
}

fn command_action(mut args: Vec<String>) -> Result<Action, String> {
    if args.is_empty() {
        return Ok(Action::Launch(Launch::Shell));
    }
    let program = args.remove(0);
    Ok(Action::Launch(Launch::Command(Command { program, args })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(program: &str, args: &[&str]) -> Action {
        Action::Launch(Launch::Command(Command {
            program: program.to_owned(),
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        }))
    }

    #[test]
    fn no_arguments_uses_the_shell() {
        assert_eq!(
            parse(Vec::<String>::new()).unwrap(),
            Action::Launch(Launch::Shell)
        );
        assert_eq!(
            parse(["--"]).unwrap(),
            Action::Launch(Launch::Shell),
            "an empty command after -- keeps the shell"
        );
    }

    #[test]
    fn command_after_separator_is_preserved() {
        assert_eq!(parse(["--", "htop"]).unwrap(), command("htop", &[]));
        assert_eq!(
            parse(["--", "bash", "-lc", "echo hi"]).unwrap(),
            command("bash", &["-lc", "echo hi"])
        );
        assert_eq!(
            parse(["--", "env", "--version"]).unwrap(),
            command("env", &["--version"]),
            "options after -- belong to the command"
        );
    }

    #[test]
    fn bare_command_and_legacy_exec_argument_work() {
        assert_eq!(parse(["htop"]).unwrap(), command("htop", &[]));
        assert_eq!(
            parse(["-e", "bash", "-lc", "true"]).unwrap(),
            command("bash", &["-lc", "true"])
        );
    }

    #[test]
    fn app_options_are_recognized_before_the_command() {
        assert_eq!(parse(["--version"]).unwrap(), Action::Version);
        assert_eq!(parse(["--help"]).unwrap(), Action::Help);
        assert_eq!(parse(["-h"]).unwrap(), Action::Help);
        assert_eq!(parse(["--mcp"]).unwrap(), Action::Mcp);
        assert_eq!(
            parse(["--version", "--", "htop"]).unwrap(),
            Action::Version,
            "Capella options are only parsed before the command"
        );
        assert_eq!(
            parse(["--", "--mcp"]).unwrap(),
            command("--mcp", &[]),
            "an option after -- belongs to the command"
        );
    }

    #[test]
    fn unknown_options_are_errors_not_commands() {
        let error = parse(["--bogus"]).unwrap_err();
        assert!(error.contains("--bogus"));
        assert!(parse(["--bogus", "--", "htop"]).is_err());
    }

    #[test]
    fn argv_starts_with_the_program() {
        let command = Command {
            program: "bash".to_owned(),
            args: vec!["-lc".to_owned(), "echo hi".to_owned()],
        };
        assert_eq!(command.argv(), ["bash", "-lc", "echo hi"]);
    }
}
