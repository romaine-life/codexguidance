package codexguidance

import (
	"bytes"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func put(t *testing.T, file, text string) {
	t.Helper()
	if err := os.MkdirAll(filepath.Dir(file), 0755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(file, []byte(text), 0600); err != nil {
		t.Fatal(err)
	}
}
func fixture(t *testing.T) Options {
	t.Helper()
	root := t.TempDir()
	o := Options{ShellConfig: filepath.Join(root, "shell config"), ProfileRoot: filepath.Join(root, "profile5"), HomeProfileRoot: filepath.Join(root, "home layer"), CodexHome: filepath.Join(root, "codex")}
	for file, text := range map[string]string{
		"setup/codex/guidance.json":                     `{"format":1}`,
		"setup/codex/claude-compat.md":                  "NATIVE TOOL ADAPTATION",
		"setup/codex/AGENTS.md":                         "Read repository CLAUDE.md even with AGENTS.md.",
		"setup/claude/CLAUDE.md":                        "GLOBAL\n@topics/nested.md",
		"setup/claude/topics/nested.md":                 "NESTED IMPORT",
		"setup/claude/skills/done/SKILL.md":             "---\nname: done\ndescription: Also run unasked once finished.\n---\nCANONICAL DONE BODY",
		"setup/codex/adapters/done.md":                  "CODEX THREAD ID ADAPTATION",
		"setup/claude/skills/done/references/detail.md": "RESOURCE",
	} {
		put(t, filepath.Join(o.ShellConfig, filepath.FromSlash(file)), text)
	}
	put(t, filepath.Join(o.HomeProfileRoot, "claude/CLAUDE.md"), "HOME\n@topics/quality.md")
	put(t, filepath.Join(o.HomeProfileRoot, "claude/topics/quality.md"), "QUALITY IMPORT")
	put(t, filepath.Join(o.ProfileRoot, "claude/CLAUDE.md"), "PROFILE FIVE")
	return o
}
func build(t *testing.T, o Options) *Plan {
	t.Helper()
	p, err := Build(o)
	if err != nil {
		t.Fatal(err)
	}
	return p
}

func TestSharedChainAndWorkflowStayAuthoritative(t *testing.T) {
	o := fixture(t)
	p := build(t, o)
	core := string(p.Files["AGENTS.md"])
	last := -1
	for _, part := range []string{"GLOBAL", "NESTED IMPORT", "HOME", "QUALITY IMPORT", "PROFILE FIVE"} {
		i := strings.Index(core, part)
		if i <= last {
			t.Fatalf("chain order lost for %q", part)
		}
		last = i
	}
	if strings.Contains(core, "@topics/") {
		t.Fatal("unexpanded import")
	}
	skill := string(p.Files["skills/done/SKILL.md"])
	for _, part := range []string{"Also run unasked", "CODEX THREAD ID ADAPTATION", "CANONICAL DONE BODY"} {
		if !strings.Contains(skill, part) {
			t.Fatal("missing", part)
		}
	}
	if !strings.Contains(string(p.Files["skills/done/agents/openai.yaml"]), "allow_implicit_invocation: true") {
		t.Fatal("automatic done was disabled")
	}
	if string(p.Files["skills/done/references/detail.md"]) != "RESOURCE" {
		t.Fatal("resource lost")
	}
}

func TestPreviewRepairPolicyRefreshAndOwnership(t *testing.T) {
	o := fixture(t)
	put(t, filepath.Join(o.CodexHome, "skills/unrelated/SKILL.md"), "UNRELATED")
	put(t, filepath.Join(o.CodexHome, "skills/done/agents/openai.yaml"), "policy:\n  allow_implicit_invocation: false\n")
	p := build(t, o)
	r, err := p.Reconcile(true)
	if err != nil || r.Current {
		t.Fatal(r, err)
	}
	if _, err := os.Stat(filepath.Join(o.CodexHome, "AGENTS.md")); !os.IsNotExist(err) {
		t.Fatal("preview wrote guidance")
	}
	if _, err := p.Reconcile(false); err != nil {
		t.Fatal(err)
	}
	if r, err := build(t, o).Reconcile(true); err != nil || !r.Current {
		t.Fatal("not converged", r, err)
	}
	put(t, filepath.Join(o.CodexHome, "AGENTS.md"), "CORRUPTED")
	if r, _ := build(t, o).Reconcile(true); r.Current {
		t.Fatal("local drift undetected")
	}
	file := filepath.Join(o.ShellConfig, "setup/claude/skills/done/SKILL.md")
	put(t, file, "---\nname: done\ndescription: Updated workflow.\ndisable-model-invocation: true\n---\nNEW CANONICAL BODY")
	resource := filepath.Join(o.ShellConfig, "setup/claude/skills/done/references/detail.md")
	if err := os.Remove(resource); err != nil {
		t.Fatal(err)
	}
	p = build(t, o)
	r, err = p.Reconcile(false)
	if err != nil {
		t.Fatal(err)
	}
	if len(r.Removed) != 1 {
		t.Fatal("stale owned resource retained", r)
	}
	if !strings.Contains(string(p.Files["skills/done/agents/openai.yaml"]), "false") {
		t.Fatal("new source invocation policy not propagated")
	}
	if b, _ := os.ReadFile(filepath.Join(o.CodexHome, "skills/unrelated/SKILL.md")); string(b) != "UNRELATED" {
		t.Fatal("unrelated skill changed")
	}
}

func TestNativeForkIsRejectedBeforeWriting(t *testing.T) {
	o := fixture(t)
	put(t, filepath.Join(o.ShellConfig, "setup/codex/skills/done/SKILL.md"), "---\nname: done\ndescription: Stale fork.\n---\nEXPLICIT ONLY")
	if _, err := Build(o); err == nil || !strings.Contains(err.Error(), "use codex/adapters") {
		t.Fatal("native fork accepted", err)
	}
	if _, err := os.Stat(o.CodexHome); !os.IsNotExist(err) {
		t.Fatal("failed build mutated target")
	}
}

func TestHomeSkillWinsAndMetadataIsPreserved(t *testing.T) {
	o := fixture(t)
	for _, root := range []string{o.ProfileRoot, o.HomeProfileRoot} {
		put(t, filepath.Join(root, "claude/skills/done/SKILL.md"), "---\nname: done\ndescription: Layer workflow.\n---\n"+filepath.Base(root))
	}
	put(t, filepath.Join(o.HomeProfileRoot, "claude/skills/done/agents/openai.yaml"), "interface:\n  display_name: Done\npolicy:\n  allow_implicit_invocation: false\n")
	p := build(t, o)
	if !strings.Contains(string(p.Files["skills/done/SKILL.md"]), "home layer") {
		t.Fatal("home workflow did not win")
	}
	m := string(p.Files["skills/done/agents/openai.yaml"])
	if !strings.Contains(m, "display_name: Done") || !strings.Contains(m, "allow_implicit_invocation: true") {
		t.Fatal(m)
	}
}

func TestConfigPreservesExistingSettings(t *testing.T) {
	in := []byte("# keep this comment\nmodel = 'existing-model'\nproject_doc_fallback_filenames = [\n 'TEAM.md',\n]\nproject_doc_max_bytes = 262144\n[features]\nhooks = true\n")
	out, err := mergeConfig(in, 40000)
	if err != nil {
		t.Fatal(err)
	}
	for _, part := range []string{"# keep this comment", "model = 'existing-model'", "TEAM.md", "CLAUDE.md", "262144", "[features]\nhooks = true"} {
		if !bytes.Contains(out, []byte(part)) {
			t.Fatal("lost config", part, string(out))
		}
	}
	again, err := mergeConfig(out, 40000)
	if err != nil || !bytes.Equal(out, again) {
		t.Fatal("config edit not idempotent", err)
	}
}

func TestMissingImportsCyclesAndGlobalOverridesAreVisible(t *testing.T) {
	o := fixture(t)
	put(t, filepath.Join(o.ShellConfig, "setup/claude/topics/nested.md"), "@../CLAUDE.md")
	if _, err := Build(o); err == nil || !strings.Contains(err.Error(), "cycle") {
		t.Fatal("cycle hidden", err)
	}
	put(t, filepath.Join(o.ShellConfig, "setup/claude/topics/nested.md"), "@missing.md")
	if _, err := Build(o); err == nil {
		t.Fatal("missing import ignored")
	}
	put(t, filepath.Join(o.ShellConfig, "setup/claude/topics/nested.md"), "OK")
	put(t, filepath.Join(o.CodexHome, "AGENTS.override.md"), "EXISTING OVERRIDE")
	if _, err := build(t, o).Reconcile(false); err == nil {
		t.Fatal("global shadowing override hidden")
	}
}
