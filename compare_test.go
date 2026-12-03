package codexguidance

import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"io/fs"
	"math/rand/v2"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"testing"
)

// A generated case: a guidance chain and a Codex home as files under $CMP_DIR/work, the
// roots the run is given (empty for none), and the arguments for Main when it is run
// through the command line instead.
type cmpCase struct {
	Files    map[string]string `json:"files"`
	ReadOnly []string          `json:"readonly,omitempty"`
	Shell    string            `json:"shell"`
	Profile  string            `json:"profile"`
	Home     string            `json:"home"`
	Codex    string            `json:"codex"`
	Main     []string          `json:"main,omitempty"`
	Out      string            `json:"out"`
}

// TestCompare writes generated cases and the Go package's answers into
// $CMP_DIR/go-cases.json, for the Rust crate to be checked against (rust/src/compare.rs).
// Both build each case at $CMP_DIR/work, so every path in an answer is the same. A case
// whose answer differs between two Go runs (Go's map order choosing between two errors)
// is marked and left out. Without CMP_DIR it does nothing. README.md, Testing.
func TestCompare(t *testing.T) {
	dir := os.Getenv("CMP_DIR")
	if dir == "" {
		t.Skip("CMP_DIR not set")
	}
	work := filepath.Join(dir, "work")
	r := rand.New(rand.NewPCG(94, 52))
	var cases []cmpCase
	unstable := 0
	for i := 0; i < 1500; i++ {
		c := genCase(r, work)
		out := runCase(t, work, c)
		if again := runCase(t, work, c); again != out {
			unstable++
			out = "UNSTABLE"
		}
		c.Out = out
		cases = append(cases, c)
	}
	os.RemoveAll(work)
	b, err := json.Marshal(cases)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(dir, "go-cases.json"), b, 0o644); err != nil {
		t.Fatal(err)
	}
	t.Logf("%d cases, %d unstable in Go", len(cases), unstable)
}

func pick[T any](r *rand.Rand, xs ...T) T { return xs[r.IntN(len(xs))] }

func genText(r *rand.Rand) string {
	words := []string{"Rule", "one", "two", "é", "日本", "`code`", "<b>", "&", "$1", "${x}", "@", "\t", " "}
	var b strings.Builder
	for n := r.IntN(6); n > 0; n-- {
		b.WriteString(pick(r, words...))
		b.WriteString(pick(r, " ", "\n", "\r\n", ""))
	}
	return b.String()
}

func genCase(r *rand.Rand, work string) cmpCase {
	c := cmpCase{Files: map[string]string{}, Shell: "shell config", Profile: pick(r, "profile5", ""), Home: pick(r, "home layer", "home layer", ""), Codex: "codex"}
	// Two cases in three are a well-formed chain that runs through to Codex's home; the
	// rest may break anywhere.
	clean := r.IntN(3) != 0
	bad := func(n int) bool { return !clean && r.IntN(n) == 0 }
	if bad(15) {
		c.Shell = ""
	}
	if bad(15) {
		c.Codex = ""
	}
	f := c.Files
	bom := func(s string) string {
		if r.IntN(8) == 0 {
			return "\ufeff" + s
		}
		return s
	}
	switch {
	case bad(6):
		f["shell config/setup/codex/guidance.json"] = pick(r, `{"format":2}`, `{"FORMAT":1}`, `{"format":1.0}`, `{"format":"1"}`, `{"format":1`, `null`, `{"format":1,"format":2}`)
	case bad(10):
	default:
		f["shell config/setup/codex/guidance.json"] = pick(r, `{"format":1}`, `{"format":1}`, `{"FORMAT":1,"other":[]}`)
	}
	if !bad(10) {
		f["shell config/setup/codex/claude-compat.md"] = bom("NATIVE TOOL ADAPTATION\r\n" + genText(r))
	}
	if !bad(10) {
		f["shell config/setup/codex/AGENTS.md"] = "Read repository CLAUDE.md." + genText(r)
	}
	// own and quoted are topics beside the importing CLAUDE.md that exist.
	imports := func(own, quoted, from string) string {
		var b strings.Builder
		for n := r.IntN(4); n > 0; n-- {
			k := r.IntN(12)
			// A clean chain imports only what exists.
			if clean && (k == 5 || k == 7 || k == 8 || (c.Home == "" && (k == 3 || k == 4))) {
				k = 0
			}
			switch k {
			case 0:
				b.WriteString("@" + own + "\n")
			case 1:
				b.WriteString("@ \"" + quoted + "\" \n")
			case 2:
				b.WriteString("@" + filepath.Join(work, "shell config", "setup", "claude", "topics", "a.md") + "\n")
			case 3:
				b.WriteString("@S:/shell-config-profile-home/claude/topics/q.md\n")
			case 4:
				b.WriteString(`@s:\Shell-Config-Profile-Home\claude\topics\q.md` + "\n")
			case 5:
				b.WriteString("@missing.md\n")
			case 6:
				b.WriteString("@\n@ \t\n")
			case 7:
				b.WriteString("@topics/" + from + "\n")
			case 8:
				b.WriteString("@../" + pick(r, "CLAUDE.md", "claude/CLAUDE.md") + "\n")
			default:
				b.WriteString(genText(r) + "\n")
			}
		}
		return b.String()
	}
	f["shell config/setup/claude/CLAUDE.md"] = bom("GLOBAL\r\n" + imports("topics/a.md", "topics/b.md", "x.md"))
	f["shell config/setup/claude/topics/a.md"] = "A IMPORT\n" + pick(r, "", "", "@b.md\n")
	if bad(5) {
		f["shell config/setup/claude/topics/a.md"] += "@a.md\n"
	}
	f["shell config/setup/claude/topics/b.md"] = "B IMPORT " + genText(r)
	if c.Home != "" {
		f["home layer/claude/CLAUDE.md"] = "HOME\n" + imports("topics/q.md", "topics\\q.md", "missing.md")
		f["home layer/claude/topics/q.md"] = "QUALITY " + genText(r)
	}
	if c.Profile != "" && !bad(10) {
		f["profile5/claude/CLAUDE.md"] = "PROFILE FIVE " + genText(r)
	}
	layers := []string{"shell config/setup"}
	if c.Profile != "" {
		layers = append(layers, c.Profile)
	}
	if c.Home != "" {
		layers = append(layers, c.Home)
	}
	names := []string{"done", "load", "my_skill", "x-y", "review"}
	if !clean {
		names = append(names, "Bad", "a--b")
	}
	for n := r.IntN(5); n > 0; n-- {
		layer := pick(r, layers...)
		kind := pick(r, "claude", "claude", "claude", "codex")
		if clean {
			kind = "claude"
		}
		name := pick(r, names...)
		dir := layer + "/" + kind + "/skills/" + pick(r, name, name, "folder-"+name)
		head := "name: " + pick(r, name, name, `"`+name+`"`, "'"+name+"' ") + "\n"
		if bad(4) {
			head += "name: other\n"
		}
		if !bad(4) {
			head += "description: " + genText(r) + "\n"
		}
		head += pick(r, "", "", "disable-model-invocation: true\n", "user-invocable: false\nargument-hint: <x>\n", "disable-model-invocation: true \n")
		body := genText(r)
		front := pick(r, "---\n"+head+"---\n"+body, "---\n"+head+"---\n"+body, "---\r\n"+strings.ReplaceAll(head, "\n", "\r\n")+"---\r\n"+body, "---\n"+head+"---")
		if bad(4) {
			front = pick(r, "no frontmatter", "---\n---\n")
		}
		f[dir+"/SKILL.md"] = front
		if r.IntN(2) == 0 {
			f[dir+"/references/detail.md"] = "RESOURCE " + genText(r)
		}
		if r.IntN(4) == 0 {
			f[dir+"/deep/er/x.txt"] = genText(r)
		}
		if r.IntN(3) == 0 {
			f[dir+"/agents/openai.yaml"] = pick(r, "policy:\n  allow_implicit_invocation: false\n", "interface:\n  display_name: X\npolicy:\n", "interface:\n  display_name: X\r\n", "", "  allow_implicit_invocation: maybe\npolicy: \n")
		}
		if r.IntN(3) == 0 {
			adapter := name
			if bad(3) {
				adapter = "orphan"
			}
			f[layer+"/codex/adapters/"+adapter+".md"] = "ADAPT " + genText(r)
		}
	}
	if r.IntN(10) == 0 {
		f["shell config/setup/claude/skills/empty-folder/notes.txt"] = "no skill file"
	}
	if bad(15) {
		f["shell config/setup/claude/topics/a.md"] = strings.Repeat("big guidance line\n", 8000)
	}
	// Codex's home as an earlier run or the user left it.
	switch {
	case r.IntN(2) == 0:
	case !bad(2):
		f["codex/config.toml"] = pick(r,
			"model = 'm'\n",
			"# keep\nmodel = 'existing-model'\nproject_doc_fallback_filenames = [\n 'TEAM.md',\n]\nproject_doc_max_bytes = 262144\n[features]\nhooks = true\n",
			"project_doc_fallback_filenames = ['CLAUDE.md', \"<x>&\"]\r\nproject_doc_max_bytes = 1000\r\n",
			"project_doc_max_bytes = 9999999999\n[a]\nproject_doc_max_bytes = 5\n",
			"project_doc_max_bytes = 2.5e6\n",
			"[t]\nproject_doc_fallback_filenames = []\n",
			"project_doc_fallback_filenames = [] # c\nx = [\n]\n",
			"",
		)
	default:
		f["codex/config.toml"] = pick(r,
			"project_doc_fallback_filenames = 'x'\n",
			"project_doc_fallback_filenames = [1]\n",
			"project_doc_max_bytes = 'big'\n  [ t ]\nk = 1\n",
			"project_doc_max_bytes = 2.5e6\n",
			"[t]\nproject_doc_fallback_filenames = []\n",
			"project_doc_fallback_filenames = [] # c\nx = [\n]\n",
			"",
			"\ufeffmodel = 'm'\n",
			"model = \n",
			"a = 1\na = 2\n",
		)
	}
	if r.IntN(6) == 0 {
		f["codex/AGENTS.md"] = "OLD GUIDANCE"
	}
	if r.IntN(10) == 0 {
		f["codex/AGENTS.override.md"] = pick(r, "", " \n\t")
		if bad(2) {
			f["codex/AGENTS.override.md"] = "EXISTING OVERRIDE"
		}
	}
	if r.IntN(2) == 0 {
		owned := map[string]string{"skills/gone/SKILL.md": "x", "AGENTS.md": "x", "skills/done/SKILL.md": "x", "skills/gone/references/r.md": "x"}
		if bad(4) {
			owned[pick(r, "../escape", "C:/abs", "skills/../../x", "..", "a/\x01")] = "x"
		}
		b, _ := json.Marshal(Manifest{Format: 1, Files: owned})
		f["codex/guidance-manifest.json"] = pick(r, string(b), `{"Files":{"skills/gone/SKILL.md":"x"}}`)
		if bad(3) {
			f["codex/guidance-manifest.json"] = pick(r, `{"files":{"a":1}}`, `{"files":`, `[]`)
		}
		if r.IntN(2) == 0 {
			f["codex/skills/gone/references/r.md"] = "GONE TOO"
		}
		if r.IntN(2) == 0 {
			f["codex/skills/gone/SKILL.md"] = "GONE"
			if r.IntN(2) == 0 {
				c.ReadOnly = append(c.ReadOnly, "codex/skills/gone/SKILL.md")
			}
		}
	}
	if bad(6) {
		f["codex/skills/done"] = "a file where a folder goes"
	}
	if r.IntN(8) == 0 {
		args := [][]string{
			{"-h"}, {"--help"}, {"-nope"}, {"--dry-run=maybe"}, {"---x"}, {"-=x"}, {"--codex-home"},
			{"extra"}, {"--dry-run", "extra"}, {"--check", "--", "x"}, {"-check=false", "-dry-run=1"},
		}
		a := []string{"--shell-config", filepath.Join(work, "shell config"), "--codex-home=" + filepath.Join(work, "codex"),
			"-profile-root", filepath.Join(work, "profile5"), "-home-profile-root", filepath.Join(work, "home layer"), "--profile-number", "7"}
		c.Main = append(a, pick(r, args...)...)
		if r.IntN(3) == 0 {
			c.Main = append(a, pick(r, []string{"--check"}, []string{"--dry-run"}, []string{})...)
		}
	}
	return c
}

func digestOf(b []byte) string { h := sha256.Sum256(b); return hex.EncodeToString(h[:]) }

func runCase(t *testing.T, work string, c cmpCase) string {
	if err := os.RemoveAll(work); err != nil {
		t.Fatal(err)
	}
	for rel, text := range c.Files {
		file := filepath.Join(work, filepath.FromSlash(rel))
		if err := os.MkdirAll(filepath.Dir(file), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(file, []byte(text), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	for _, rel := range c.ReadOnly {
		os.Chmod(filepath.Join(work, filepath.FromSlash(rel)), 0o444)
	}
	root := func(s string) string {
		if s == "" {
			return ""
		}
		return filepath.Join(work, s)
	}
	var out strings.Builder
	if c.Main != nil {
		var w bytes.Buffer
		err := Main(c.Main, &w)
		fmt.Fprintf(&out, "main: %q\n", w.String())
		if err != nil {
			fmt.Fprintf(&out, "main error: %s\n", err)
		}
	} else {
		o := Options{ShellConfig: root(c.Shell), ProfileRoot: root(c.Profile), HomeProfileRoot: root(c.Home), CodexHome: root(c.Codex)}
		result := func(label string, p *Plan, dry bool) {
			res, err := p.Reconcile(dry)
			if err != nil {
				fmt.Fprintf(&out, "%s error: %s\n", label, err)
				return
			}
			b, _ := json.Marshal(res)
			fmt.Fprintf(&out, "%s: %s\n", label, b)
		}
		p, err := Build(o)
		if err != nil {
			fmt.Fprintf(&out, "build error: %s\n", err)
		} else {
			var files []string
			for f := range p.Files {
				files = append(files, f)
			}
			sort.Strings(files)
			for _, f := range files {
				fmt.Fprintf(&out, "file %s %s\n", f, digestOf(p.Files[f]))
			}
			result("dry", p, true)
			result("real", p, false)
			if p2, err := Build(o); err != nil {
				fmt.Fprintf(&out, "again build error: %s\n", err)
			} else {
				result("again", p2, true)
			}
		}
	}
	// Codex's home afterwards.
	codex := filepath.Join(work, "codex")
	filepath.WalkDir(codex, func(path string, d fs.DirEntry, err error) error {
		if err != nil {
			return nil
		}
		rel, _ := filepath.Rel(codex, path)
		rel = filepath.ToSlash(rel)
		if d.IsDir() {
			fmt.Fprintf(&out, "tree %s/\n", rel)
		} else {
			b, _ := os.ReadFile(path)
			fmt.Fprintf(&out, "tree %s %s\n", rel, digestOf(b))
		}
		return nil
	})
	for _, rel := range c.ReadOnly {
		os.Chmod(filepath.Join(work, filepath.FromSlash(rel)), 0o644)
	}
	return out.String()
}

// TestCompareConfig writes mergeConfig's answers over generated TOML into
// $CMP_DIR/go-config.json: valid documents of every TOML 1.0 form, and mutations of them,
// so the Rust's TOML reader is checked for taking and refusing what go-toml does.
func TestCompareConfig(t *testing.T) {
	dir := os.Getenv("CMP_DIR")
	if dir == "" {
		t.Skip("CMP_DIR not set")
	}
	type c struct {
		In  string `json:"in"`
		Out string `json:"out"`
	}
	frags := []string{
		"a = 1", "b = 'lit'", `c = "basic \"q\" \u00e9 \t"`, "d = \"\"\"\nmulti\nline\"\"\"", "e = '''\nraw\n'''",
		"f = 0x1F", "g = 0o17", "h = 0b101", "i = 1_000", "j = +5", "k = -0", "l = 3.14", "m = -1e-3", "n = inf", "o = nan",
		"p = true", "q = false", "r = 1979-05-27T07:32:00Z", "s = 1979-05-27T00:32:00.999-07:00", "t = 1979-05-27T07:32:00",
		"u = 1979-05-27", "v = 07:32:00", "w = [1, 2, 3]", "x = [ 'a', \"b\", ]", "y = [[1], ['a']]", "z = { p = 1, q = 'x' }",
		"\"quoted key\" = 1", "'lit key' = 2", "dotted.key = 3", "site.\"google.com\" = true", "[table]", "[a.b]", "[[arr]]",
		"# comment", "", "  ", "\t", "project_doc_max_bytes = 200000", "project_doc_max_bytes = 5",
		"project_doc_fallback_filenames = ['A.md']", "project_doc_fallback_filenames = [\n 'B.md', # c\n]",
		"project_doc_fallback_filenames = 'x'", "project_doc_fallback_filenames = [1]", "project_doc_max_bytes = 1.5",
		// TOML 1.1 forms go-toml (TOML 1.0) refuses.
		"t11 = { a = 1, }", "t11 = {\n a = 1\n}", "t12 = \"\\e\"", "t13 = \"\\x41\"", "t14 = 07:32", "t15 = 1979-05-27T07:32Z",
		"bad = ", "= 1", "a = 1 b = 2", "c = 'unterminated", "[table", "x = [1,,2]", "k = 0x", "k = 1__0", "k = 01",
	}
	r := rand.New(rand.NewPCG(94, 7))
	var cases []c
	for i := 0; i < 6000; i++ {
		var b strings.Builder
		for n := 1 + r.IntN(5); n > 0; n-- {
			b.WriteString(pick(r, frags...))
			b.WriteString(pick(r, "\n", "\n", "\r\n", " # tail\n"))
		}
		in := b.String()
		if r.IntN(4) == 0 && len(in) > 0 {
			j := r.IntN(len(in))
			switch r.IntN(3) {
			case 0:
				in = in[:j] + in[j+1:]
			case 1:
				in = in[:j] + pick(r, "=", "[", "]", "'", "\"", ",", "\n", ".", "{", "}") + in[j:]
			default:
				in = in[:j] + in[j:]
			}
		}
		out, err := mergeConfig([]byte(in), 1000)
		res := string(out)
		if err != nil {
			res = "error: " + err.Error()
		}
		cases = append(cases, c{in, res})
	}
	b, _ := json.Marshal(cases)
	if err := os.WriteFile(filepath.Join(dir, "go-config.json"), b, 0o644); err != nil {
		t.Fatal(err)
	}
	t.Logf("%d cases", len(cases))
}
