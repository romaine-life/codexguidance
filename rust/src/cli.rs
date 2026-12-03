//! agent-guidance's command line (Go's `Main`): the chain's places from flags or the
//! environment, then build and reconcile, the result printed as indented JSON.

use std::io::Write;

use netfs::filepath;

use crate::flags::FlagSet;
use crate::{Error, Options, build, gostr};

/// Go's `os.UserHomeDir`.
fn user_home_dir() -> Result<String, Error> {
    let (env, missing) = if cfg!(windows) {
        ("USERPROFILE", "%userprofile%")
    } else {
        ("HOME", "$HOME")
    };
    match std::env::var(env) {
        Ok(v) if !v.is_empty() => Ok(v),
        _ => Err(Error::new(format!("{missing} is not defined"))),
    }
}

fn getenv(name: &str) -> String {
    std::env::var(name).unwrap_or_default()
}

const HOME_PROFILE: &str = r"\\NelsonNAS\files\shell-config-profile-home";

/// Go's `Main(args, w)`: `args` are the arguments after the program's name; the usage,
/// a flag's error and the result go to `w`.
pub fn main(args: &[String], w: &mut dyn Write) -> Result<(), Error> {
    let mut f = FlagSet::new("agent-guidance");
    f.string(
        "shell-config",
        getenv("SHELL_CONFIG_DIR"),
        "maintained shell-config checkout",
    );
    f.string(
        "profile-number",
        getenv("PROFILE_NUM"),
        "numbered profile; never inferred from OS",
    );
    f.string(
        "profile-root",
        String::new(),
        "explicit numbered profile root",
    );
    f.string(
        "home-profile-root",
        String::new(),
        "shared home profile root",
    );
    f.string("codex-home", getenv("CODEX_HOME"), "Codex home");
    f.bool("dry-run", false, "show drift without writing");
    f.bool("check", false, "fail if installed guidance differs");
    f.parse(args, w).map_err(Error::new)?;
    if f.narg() != 0 {
        return Err(Error::new("unexpected arguments"));
    }
    let mut o = Options {
        shell_config: f.get_string("shell-config"),
        profile_root: f.get_string("profile-root"),
        home_profile_root: f.get_string("home-profile-root"),
        codex_home: f.get_string("codex-home"),
    };
    let profile = f.get_string("profile-number");
    let (dry, check) = (f.get_bool("dry-run"), f.get_bool("check"));
    if o.codex_home.is_empty() {
        o.codex_home = filepath::join(&[&user_home_dir()?, ".codex"]);
    }
    if o.shell_config.is_empty() {
        return Err(Error::new("set SHELL_CONFIG_DIR or --shell-config"));
    }
    if o.profile_root.is_empty() && !profile.is_empty() {
        o.profile_root = filepath::join(&[
            &filepath::dir(&o.shell_config),
            "profiles",
            &format!("shell-config-profile-{profile}"),
        ]);
    }
    if o.home_profile_root.is_empty() && (profile == "1" || profile == "5") {
        o.home_profile_root = HOME_PROFILE.to_string();
    }
    if o.home_profile_root.is_empty() && profile.is_empty() {
        // The unnumbered treadmill uses the existing Claude home import.
        let home = user_home_dir().unwrap_or_default();
        if let Ok(b) = std::fs::read(filepath::join(&[&home, ".claude", "CLAUDE.md"]))
            && gostr::to_lower(&b)
                .replace('\\', "/")
                .contains("shell-config-profile-home/claude/claude.md")
        {
            o.home_profile_root = HOME_PROFILE.to_string();
        }
    }
    let p = build(o)?;
    let r = p.reconcile(dry || check)?;
    let mut out = gojson::marshal_indent(&r, "", "  ").map_err(|e| Error::new(e.to_string()))?;
    out.push(b'\n');
    w.write_all(&out).map_err(Error::io)?;
    if check && !r.current {
        return Err(Error::new("Codex guidance is stale"));
    }
    Ok(())
}
