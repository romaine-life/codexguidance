//! agent-guidance's command line (Go's `Main`): the chain's places from flags or the
//! environment, then build and reconcile, the result printed as indented JSON.

use std::io::Write;

use netfs::filepath;

use goflag::{Buffer, ErrorHandling, FlagSet};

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
    let mut f = FlagSet::new("agent-guidance", ErrorHandling::ContinueOnError);
    // Go's f.SetOutput(w): the usage and a flag's error, written to `w` once parsing ends.
    let flag_out = Buffer::new();
    f.set_output(Some(Box::new(flag_out.clone())));
    let shell_config = f.string(
        "shell-config",
        &getenv("SHELL_CONFIG_DIR"),
        "maintained shell-config checkout",
    );
    let profile = f.string(
        "profile-number",
        &getenv("PROFILE_NUM"),
        "numbered profile; never inferred from OS",
    );
    let profile_root = f.string("profile-root", "", "explicit numbered profile root");
    let home_profile_root = f.string("home-profile-root", "", "shared home profile root");
    let codex_home = f.string("codex-home", &getenv("CODEX_HOME"), "Codex home");
    let dry = f.bool("dry-run", false, "show drift without writing");
    let check = f.bool("check", false, "fail if installed guidance differs");
    let parsed = f.parse(args.iter().cloned());
    // Go's flag package drops an error writing its output.
    let _ = w.write_all(flag_out.contents().as_bytes());
    parsed.map_err(|e| Error::new(e.to_string()))?;
    if f.narg() != 0 {
        return Err(Error::new("unexpected arguments"));
    }
    let mut o = Options {
        shell_config: shell_config.get(),
        profile_root: profile_root.get(),
        home_profile_root: home_profile_root.get(),
        codex_home: codex_home.get(),
    };
    let profile = profile.get();
    let (dry, check) = (dry.get(), check.get());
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
