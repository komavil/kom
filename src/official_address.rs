// SPDX-License-Identifier: AGPL-3.0-or-later
//! Every address of the project (updates, documentation, workflows) belongs to its official repository
//! `komavil/kom`: the test fails if the address of the former account comes back in a published file. Allowed: the
//! author's profile page and no-reply e-mail.

use std::path::{Path, PathBuf};

const FORMER: &str = "gregoryrochevirt";

fn unpublished(root: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = ["target", "dist", "build", "node_modules", ".git", ".local", ".publication-ignore"].iter().map(|d| root.join(d)).collect();
    // files of the development repository that are not published (absent from the public one)
    if let Ok(t) = std::fs::read_to_string(root.join(".publication-ignore")) {
        v.extend(t.lines().map(str::trim).filter(|l| l.starts_with('/')).map(|l| root.join(l.trim_matches('/'))));
    }
    v
}

fn walk(d: &Path, skip: &[PathBuf], out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(d).unwrap().flatten() {
        let (p, t) = (e.path(), e.file_type().unwrap());
        let name = e.file_name();
        if skip.contains(&p) || ["target", "node_modules", "build", "__pycache__", ".git"].iter().any(|n| t.is_dir() && name == *n) {
            continue;
        }
        if t.is_dir() { walk(&p, skip, out) } else if t.is_file() { out.push(p) }
    }
}

/// Former account followed by a repository name, outside the allowed forms.
fn wrong(line: &str) -> bool {
    line.match_indices(FORMER).any(|(i, _)| {
        let after = &line[i + FORMER.len()..];
        after.starts_with('/')
    })
}

#[test]
fn addresses_of_the_official_repository() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf();
    let mut files = Vec::new();
    walk(&root, &unpublished(&root), &mut files);
    assert!(files.len() > 10);
    let bad: Vec<String> = files.iter().filter_map(|f| {
        let t = String::from_utf8(std::fs::read(f).ok()?).ok()?;
        let l: Vec<_> = t.lines().enumerate().filter(|(_, l)| wrong(l)).map(|(n, l)| format!("{}:{}: {}", f.display(), n + 1, l.trim())).collect();
        (!l.is_empty()).then(|| l.join("\n"))
    }).collect();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn detection() {
    assert!(wrong(&format!("https://github.com/{FORMER}/kom/releases")));
    assert!(!wrong(&format!("https://github.com/{FORMER}")));
    assert!(!wrong("https://github.com/komavil/kom"));
}
