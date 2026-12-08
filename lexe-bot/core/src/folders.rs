//! The folders of the user's computer that its machine home shares with the
//! agent: the command that shares one, as the agent and the clients show it.

/// The command that shares the folder `path`, absolute or from `~`, on the
/// computer: to change it if `change`, else to read it. The path is one
/// shell word, so that the command pasted does nothing else.
pub fn share_command(path: &str, change: bool) -> String {
    let path = helpers::quoted(path);
    let read_only = match change {
        true => "",
        false => " --read-only",
    };
    format!("lexebot folders add {path}{read_only}")
}

mod helpers {
    /// `path` for a shell: as it is if each char is one a shell takes as
    /// it is, else in single quotes, but for a leading `~/`, which the
    /// shell expands only outside them.
    pub(super) fn quoted(path: &str) -> String {
        let (home, rest) = match path.strip_prefix("~/") {
            Some(rest) => ("~/", rest),
            None => ("", path),
        };
        let plain =
            |c: char| c.is_ascii_alphanumeric() || "/._-+,@%:".contains(c);
        if path == "~" || rest.chars().all(plain) {
            return path.to_owned();
        }
        let rest = rest.replace('\'', r"'\''");
        format!("{home}'{rest}'")
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// The command shares the folder to the access asked, quoted for a
    /// shell where it needs to be.
    #[test]
    fn the_command_shares_the_folder_as_asked() {
        let cases = [
            ("~", false, "~ --read-only"),
            ("~/docs", true, "~/docs"),
            ("/srv/a-b_c.d", false, "/srv/a-b_c.d --read-only"),
            ("~/My Docs", true, "~/'My Docs'"),
            ("~/it's $HOME", true, r"~/'it'\''s $HOME'"),
            ("/a;rm -rf ~", true, "'/a;rm -rf ~'"),
            ("/日記", false, "'/日記' --read-only"),
        ];
        for (path, change, args) in cases {
            let command = format!("lexebot folders add {args}");
            assert_eq!(share_command(path, change), command, "{path}");
        }
    }
}
