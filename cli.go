package codexguidance

import (
	"encoding/json"
	"flag"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"strings"
)

func Main(args []string, w io.Writer) error {
	f := flag.NewFlagSet("agent-guidance", flag.ContinueOnError)
	f.SetOutput(w)
	o := Options{}
	profile := ""
	dry, check := false, false
	f.StringVar(&o.ShellConfig, "shell-config", os.Getenv("SHELL_CONFIG_DIR"), "maintained shell-config checkout")
	f.StringVar(&profile, "profile-number", os.Getenv("PROFILE_NUM"), "numbered profile; never inferred from OS")
	f.StringVar(&o.ProfileRoot, "profile-root", "", "explicit numbered profile root")
	f.StringVar(&o.HomeProfileRoot, "home-profile-root", "", "shared home profile root")
	f.StringVar(&o.CodexHome, "codex-home", os.Getenv("CODEX_HOME"), "Codex home")
	f.BoolVar(&dry, "dry-run", false, "show drift without writing")
	f.BoolVar(&check, "check", false, "fail if installed guidance differs")
	if err := f.Parse(args); err != nil {
		return err
	}
	if f.NArg() != 0 {
		return fmt.Errorf("unexpected arguments")
	}
	if o.CodexHome == "" {
		home, err := os.UserHomeDir()
		if err != nil {
			return err
		}
		o.CodexHome = filepath.Join(home, ".codex")
	}
	if o.ShellConfig == "" {
		return fmt.Errorf("set SHELL_CONFIG_DIR or --shell-config")
	}
	if o.ProfileRoot == "" && profile != "" {
		o.ProfileRoot = filepath.Join(filepath.Dir(o.ShellConfig), "profiles", "shell-config-profile-"+profile)
	}
	if o.HomeProfileRoot == "" && (profile == "1" || profile == "5") {
		o.HomeProfileRoot = `\\NelsonNAS\files\shell-config-profile-home`
	}
	if o.HomeProfileRoot == "" && profile == "" {
		// The unnumbered treadmill uses the existing Claude home import.
		home, _ := os.UserHomeDir()
		if b, err := os.ReadFile(filepath.Join(home, ".claude", "CLAUDE.md")); err == nil && strings.Contains(strings.ReplaceAll(strings.ToLower(string(b)), `\`, "/"), "shell-config-profile-home/claude/claude.md") {
			o.HomeProfileRoot = `\\NelsonNAS\files\shell-config-profile-home`
		}
	}
	p, err := Build(o)
	if err != nil {
		return err
	}
	r, err := p.Reconcile(dry || check)
	if err != nil {
		return err
	}
	enc := json.NewEncoder(w)
	enc.SetIndent("", "  ")
	if err := enc.Encode(r); err != nil {
		return err
	}
	if check && !r.Current {
		return fmt.Errorf("Codex guidance is stale")
	}
	return nil
}
