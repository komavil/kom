// SPDX-License-Identifier: AGPL-3.0-or-later
//! Platform-independent part of the kom updates (tested with `cargo test --lib` on any OS):
//! - SemVer 2.0 comparison (pre-releases included: `1.8.0-beta.1` < `1.8.0`);
//! - reading the GitHub reply `GET https://api.github.com/repos/<repo>/releases/latest` (version checked, page
//!   under `https://github.com/<repo>/releases/`, notes truncated, files whose address is exactly
//!   `https://github.com/<repo>/releases/download/v<version>/<name>`);
//! - `SHA256SUMS` of the same release: the SHA-256 of `kom.exe` must be listed there, otherwise the update is refused;
//! - release notes (Markdown of the release) turned into plain text for the *Updates* window;
//! - consent: `HKCU\Software\kom\CheckAtStartup` absent = not asked yet (no request at all), 1 = at startup then
//!   every 24 h, 0 = only when the user clicks *Check now*;
//! - texts of the *Updates* window, in French and English.

use sha2::Digest;

/// File replaced by an update and checksum list of the release.
pub const EXE_ASSET: &str = "kom.exe";
pub const SUMS_ASSET: &str = "SHA256SUMS";
/// Automatic checks: every 24 h (consent given).
pub const INTERVAL_SECS: i64 = 24 * 3600;
/// Largest kom.exe accepted (1.7.2: about 1 MB).
pub const MAX_EXE: usize = 64 << 20;

// ------------------------------------------------------------------------------------------------ versions ---

/// SemVer 2.0 version: core numbers + pre-release identifiers (build metadata ignored).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemVer {
    pub core: [u64; 3],
    pub pre: Vec<String>,
}

/// "v1.2.3", "1.2.3-beta.1", "1.2.3+build" ; "1.2" is read as 1.2.0. None if unreadable.
pub fn parse_semver(v: &str) -> Option<SemVer> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let v = v.split('+').next()?;
    let (core, pre) = match v.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (v, None),
    };
    let nums: Vec<u64> = core.split('.').map(|x| if x.is_empty() || x.len() > 9 || !x.bytes().all(|b| b.is_ascii_digit()) { None } else { x.parse().ok() }).collect::<Option<_>>()?;
    if nums.is_empty() || nums.len() > 3 {
        return None;
    }
    let mut c = [0u64; 3];
    c[..nums.len()].copy_from_slice(&nums);
    let pre: Vec<String> = match pre {
        Some(p) => {
            let ids: Vec<String> = p.split('.').map(String::from).collect();
            if ids.iter().any(|i| i.is_empty() || !i.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) {
                return None;
            }
            ids
        }
        None => vec![],
    };
    Some(SemVer { core: c, pre })
}

fn cmp_pre(a: &[String], b: &[String]) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    match (a.is_empty(), b.is_empty()) {
        (true, true) => return Equal,
        (true, false) => return Greater, // 1.0.0 > 1.0.0-beta
        (false, true) => return Less,
        _ => {}
    }
    for (x, y) in a.iter().zip(b) {
        let o = match (x.parse::<u64>(), y.parse::<u64>()) {
            (Ok(p), Ok(q)) => p.cmp(&q),
            (Ok(_), Err(_)) => Less, // numeric < alphanumeric
            (Err(_), Ok(_)) => Greater,
            _ => x.cmp(y),
        };
        if o != Equal {
            return o;
        }
    }
    a.len().cmp(&b.len())
}

/// Is `a` newer than `b`? Unreadable version = never newer.
pub fn newer(a: &str, b: &str) -> bool {
    match (parse_semver(a), parse_semver(b)) {
        (Some(x), Some(y)) => x.core.cmp(&y.core).then_with(|| cmp_pre(&x.pre, &y.pre)) == std::cmp::Ordering::Greater,
        (Some(_), None) => true,
        _ => false,
    }
}

/// Owner of the repository of the first versions (default value of the time, kept in the settings of some computers).
const FORMER_OWNER: &str = "gregoryrochevirt";

/// Update repository to use for a saved setting: the default of the first versions becomes the present one, any
/// repository chosen by the user is kept.
pub fn current_repo(saved: &str) -> String {
    match saved.split_once('/') {
        Some((o, "kom")) if o.eq_ignore_ascii_case(FORMER_OWNER) => "komavil/kom".into(),
        _ => saved.into(),
    }
}

// ------------------------------------------------------------------------------------------------- release ---

#[derive(Debug, Clone, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

/// Latest published release (reply of `releases/latest`, checked).
#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    /// without the leading "v"
    pub version: String,
    pub tag: String,
    pub notes: String,
    pub page: String,
    /// YYYY-MM-DD (empty if unknown)
    pub published: String,
    pub assets: Vec<Asset>,
}

impl Release {
    pub fn asset(&self, name: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| a.name == name)
    }
}

pub fn safe_name(n: &str) -> bool {
    !n.is_empty() && n.len() < 200 && !n.starts_with('.') && n.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Reads the GitHub API reply. Refuses a malformed version or a page outside the releases of `repo`; ignores the
/// files whose address is not the download address of this release.
pub fn parse_release(json: &serde_json::Value, repo: &str) -> Option<Release> {
    if !crate::settings::repo_ok(repo) {
        return None;
    }
    let tag = json.get("tag_name")?.as_str()?.to_string();
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    if !safe_name(&tag) || tag.len() > 40 || parse_semver(&version).is_none() || version.split('-').next()?.split('.').count() != 3 {
        return None;
    }
    let page = json.get("html_url")?.as_str()?.to_string();
    if !page.starts_with(&format!("https://github.com/{repo}/releases/")) || page.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let notes: String = json.get("body").and_then(|b| b.as_str()).unwrap_or("").chars().take(20_000).collect();
    let published: String = json.get("published_at").and_then(|b| b.as_str()).unwrap_or("").chars().take(10).collect();
    let published = if published.len() == 10 && published.bytes().all(|b| b.is_ascii_digit() || b == b'-') { published } else { String::new() };
    let prefix = format!("https://github.com/{repo}/releases/download/{tag}/");
    let assets = json
        .get("assets")
        .and_then(|a| a.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| {
                    let name = x.get("name")?.as_str()?.to_string();
                    let url = x.get("browser_download_url")?.as_str()?.to_string();
                    let size = x.get("size").and_then(|s| s.as_u64()).unwrap_or(0);
                    (safe_name(&name) && url == format!("{prefix}{name}")).then_some(Asset { name, url, size })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(Release { version, tag, notes, page, published, assets })
}

/// Why "Download and install" is not offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotReady {
    UpToDate,
    NoExe,
    NoSums,
}

/// kom.exe and SHA256SUMS of a newer release, or the reason why none can be installed.
pub fn installable<'a>(rel: &'a Release, current: &str) -> Result<(&'a Asset, &'a Asset), NotReady> {
    if !newer(&rel.version, current) {
        return Err(NotReady::UpToDate);
    }
    let exe = rel.asset(EXE_ASSET).ok_or(NotReady::NoExe)?;
    let sums = rel.asset(SUMS_ASSET).ok_or(NotReady::NoSums)?;
    Ok((exe, sums))
}

/// SHA-256 (lowercase hex) of `name` in a `SHA256SUMS` file (`<hex>  <name>` or `<hex> *<name>`).
pub fn sum_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let (h, n) = l.trim().split_once(char::is_whitespace)?;
        let n = n.trim_start().trim_start_matches('*').trim_end();
        (n == name && h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())).then(|| h.to_ascii_lowercase())
    })
}

pub fn sha256_hex(data: &[u8]) -> String {
    sha2::Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// Checks a downloaded kom.exe against SHA256SUMS of its release. Ok = may replace the running executable.
pub fn verify_exe(exe: &[u8], sums: &str) -> Result<(), Check> {
    let want = sum_for(sums, EXE_ASSET).ok_or(Check::NotListed)?;
    if exe.len() < 1024 || exe.len() > MAX_EXE || !exe.starts_with(b"MZ") {
        return Err(Check::NotExe);
    }
    let got = sha256_hex(exe);
    if got != want {
        return Err(Check::Mismatch { got, want });
    }
    Ok(())
}

/// first 12 characters of a checksum (window text; the full value goes to kom.log)
fn short(h: &str) -> &str { h.get(..12).unwrap_or(h) }

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Check {
    NotListed,
    NotExe,
    Mismatch { got: String, want: String },
}

impl Check {
    pub fn text(&self, fr: bool) -> String {
        match (self, fr) {
            (Check::NotListed, true) => "kom.exe absent de SHA256SUMS : mise à jour refusée.".into(),
            (Check::NotListed, false) => "kom.exe missing from SHA256SUMS: update refused.".into(),
            (Check::NotExe, true) => "Le fichier téléchargé n'est pas un exécutable Windows : mise à jour refusée.".into(),
            (Check::NotExe, false) => "The downloaded file is not a Windows executable: update refused.".into(),
            (Check::Mismatch { got, want }, true) => format!("Empreinte SHA-256 différente ({}… au lieu de {}…) : fichier supprimé.", short(got), short(want)),
            (Check::Mismatch { got, want }, false) => format!("SHA-256 mismatch ({}… instead of {}…): file discarded.", short(got), short(want)),
        }
    }
}

// --------------------------------------------------------------------------------------------------- notes ---

/// Release notes (simple Markdown of the releases) as plain text for a read-only edit box (CRLF): headings on their
/// own line, bullets "•", lines wrapped by hand joined again, bold / inline code markers removed.
pub fn notes_text(md: &str) -> String {
    #[derive(PartialEq)]
    enum B {
        Title(String),
        Bullet(String),
        Text(String),
    }
    let net = |t: &str| t.replace("**", "").replace('`', "").trim().to_string();
    let mut out: Vec<B> = vec![];
    for line in md.lines() {
        let l = line.trim_end();
        let t = l.trim_start();
        if t.is_empty() {
            out.push(B::Text(String::new()));
        } else if let Some(h) = t.strip_prefix("### ").or_else(|| t.strip_prefix("## ")).or_else(|| t.strip_prefix("# ")) {
            out.push(B::Title(net(h)));
        } else if let Some(b) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
            out.push(B::Bullet(net(b)));
        } else {
            match out.last_mut() {
                Some(B::Bullet(p)) if l.starts_with(' ') => {
                    p.push(' ');
                    p.push_str(&net(t));
                }
                Some(B::Text(p)) if !p.is_empty() => {
                    p.push(' ');
                    p.push_str(&net(t));
                }
                _ => out.push(B::Text(net(t))),
            }
        }
    }
    out.retain(|b| !matches!(b, B::Text(t) if t.is_empty()));
    let mut s = String::new();
    for (i, b) in out.iter().enumerate() {
        match b {
            B::Title(h) => {
                if i > 0 {
                    s.push_str("\r\n");
                }
                s.push_str(h);
            }
            B::Bullet(p) => {
                s.push_str("  \u{2022} ");
                s.push_str(p);
            }
            B::Text(p) => s.push_str(p),
        }
        s.push_str("\r\n");
    }
    s.trim_end().to_string()
}

// ------------------------------------------------------------------------------------------------- consent ---

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Consent {
    /// CheckAtStartup absent: the question has not been answered, nothing is sent.
    Ask,
    /// 1: at startup then every 24 h.
    Auto,
    /// 0: only on "Check now".
    Manual,
}

pub fn consent(check_at_startup: Option<u32>) -> Consent {
    match check_at_startup {
        None => Consent::Ask,
        Some(0) => Consent::Manual,
        Some(_) => Consent::Auto,
    }
}

/// Automatic check due? (consent given and last successful check older than 24 h, or never).
pub fn auto_due(c: Consent, last_check: Option<i64>, now: i64) -> bool {
    c == Consent::Auto && last_check.is_none_or(|t| now - t >= INTERVAL_SECS || t > now)
}

// --------------------------------------------------------------------------------------------------- texts ---

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum T {
    Title,
    Installed,
    Latest,
    LastCheck,
    Never,
    Unknown,
    Released,
    Auto,
    Privacy,
    Notes,
    CheckNow,
    Install,
    Page,
    Close,
    Checking,
    Downloading,
    Installing,
    UpToDate,
    Available,
    NoExe,
    NoSums,
    NoSource,
    ConsentTitle,
    ConsentText,
    FoundText,
    ReplaceFailed,
    Updated,
    NoNotes,
    CheckFailed,
}

pub const ALL: [T; 29] = [
    T::Title, T::Installed, T::Latest, T::LastCheck, T::Never, T::Unknown, T::Released, T::Auto, T::Privacy, T::Notes,
    T::CheckNow, T::Install, T::Page, T::Close, T::Checking, T::Downloading, T::Installing, T::UpToDate, T::Available,
    T::NoExe, T::NoSums, T::NoSource, T::ConsentTitle, T::ConsentText, T::FoundText, T::ReplaceFailed, T::Updated,
    T::NoNotes, T::CheckFailed,
];

/// Text of the *Updates* window and its messages. `{v}` / `{a}` / `{d}` / `{e}` are filled in by [`fill`].
pub fn tr(fr: bool, k: T) -> &'static str {
    let (f, e) = match k {
        T::Title => ("kom — Mise à jour", "kom — Updates"),
        T::Installed => ("Version installée", "Installed version"),
        T::Latest => ("Dernière version", "Latest version"),
        T::LastCheck => ("Dernière recherche", "Last check"),
        T::Never => ("jamais", "never"),
        T::Unknown => ("inconnue (cliquez sur « Rechercher maintenant »)", "unknown (click \u{201C}Check now\u{201D})"),
        T::Released => ("{v} (publiée le {d})", "{v} (released {d})"),
        T::Auto => ("&Rechercher automatiquement au démarrage puis toutes les 24 h", "Check &automatically at startup and every 24 hours"),
        T::Privacy => (
            "Sans cette case, kom ne contacte GitHub que sur « Rechercher maintenant ». Seuls api.github.com et github.com (port 443) sont contactés ; aucune donnée n'est envoyée (en-tête User-Agent : kom/{a}).",
            "Without this box, kom only contacts GitHub on \u{201C}Check now\u{201D}. Only api.github.com and github.com (port 443) are contacted; no data is sent (User-Agent header: kom/{a}).",
        ),
        T::Notes => ("&Notes de version", "Release n&otes"),
        T::CheckNow => ("Rechercher &maintenant", "Check &now"),
        T::Install => ("&Télécharger et installer", "&Download and install"),
        T::Page => ("&Page de la version", "Release &page"),
        T::Close => ("Fermer", "Close"),
        T::Checking => ("Recherche en cours…", "Checking…"),
        T::Downloading => ("Téléchargement… {d}", "Downloading… {d}"),
        T::Installing => ("Remplacement de kom.exe puis redémarrage…", "Replacing kom.exe, then restarting…"),
        T::UpToDate => ("kom {a} est à jour.", "kom {a} is up to date."),
        T::Available => (
            "kom {v} est disponible (installée : {a}). « Télécharger et installer » vérifie l'empreinte SHA-256 dans SHA256SUMS, remplace kom.exe et redémarre kom ; l'ancienne version est remise en place si la nouvelle ne démarre pas.",
            "kom {v} is available (installed: {a}). \u{201C}Download and install\u{201D} checks the SHA-256 in SHA256SUMS, replaces kom.exe and restarts kom; the previous version is restored if the new one does not start.",
        ),
        T::NoExe => ("kom {v} est publiée sans kom.exe : ouvrez la page de la version.", "kom {v} was released without kom.exe: open the release page."),
        T::NoSums => ("kom {v} est publiée sans SHA256SUMS : installation refusée, ouvrez la page de la version.", "kom {v} was released without SHA256SUMS: installation blocked, open the release page."),
        T::NoSource => ("Aucune source de mise à jour configurée (UpdateRepo vide) : kom ne contacte rien.", "No update source configured (empty UpdateRepo): kom contacts nothing."),
        T::ConsentTitle => ("kom — Mise à jour", "kom — Updates"),
        T::ConsentText => (
            "Rechercher les nouvelles versions de kom sur GitHub au démarrage puis toutes les 24 h ?\n\nSeuls api.github.com et github.com sont contactés, aucune donnée n'est envoyée. Rien n'est installé sans votre clic.\n\nNon = kom ne contacte GitHub que sur « Rechercher maintenant » (menu de l'icône › Mise à jour). Ce choix se change dans la fenêtre Mise à jour.",
            "Check GitHub for new kom versions at startup and every 24 hours?\n\nOnly api.github.com and github.com are contacted, no data is sent. Nothing is installed without your click.\n\nNo = kom only contacts GitHub on \u{201C}Check now\u{201D} (icon menu › Updates). This choice can be changed in the Updates window.",
        ),
        T::FoundText => ("kom {v} est disponible (installée : {a}).\n\nOuvrir la fenêtre Mise à jour ?", "kom {v} is available (installed: {a}).\n\nOpen the Updates window?"),
        T::ReplaceFailed => ("Mise à jour : kom.exe n'a pas pu être remplacé ou la nouvelle version n'a pas démarré ; version actuelle remise en place. {e}", "Update: kom.exe could not be replaced or the new version did not start; current version restored. {e}"),
        T::Updated => ("kom mis à jour : version {a}.", "kom updated: version {a}."),
        T::NoNotes => ("(pas de notes pour cette version)", "(no notes for this version)"),
        T::CheckFailed => ("Recherche impossible : {e}", "Check failed: {e}"),
    };
    if fr { f } else { e }
}

/// Fills `{v}` (latest version), `{a}` (installed version), `{d}` (date / amount), `{e}` (error).
pub fn fill(s: &str, v: &str, a: &str, d: &str, e: &str) -> String {
    s.replace("{v}", v).replace("{a}", a).replace("{d}", d).replace("{e}", e)
}

/// What the status line announces to screen readers (live region): a new text, except while downloading where
/// only the start is announced (the progress figures change several times a second).
pub fn live_key(downloading: bool, status: &str) -> String {
    if downloading { "\u{1}downloading".into() } else { status.to_string() }
}

/// Text without the `&` mnemonic markers (message boxes, logs).
pub fn plain(s: &str) -> String {
    s.replace('&', "")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn versions_comme_kconnect() {
        assert!(newer("0.2.10", "0.2.9"));
        assert!(newer("v0.3.0", "0.2.6"));
        assert!(!newer("0.2.6", "0.2.6"));
        assert!(!newer("0.2.5", "0.2.6"));
        assert!(!newer("0.2.6-beta.1", "0.2.6"));
        assert!(newer("1.0", "0.9.9"));
    }

    #[test]
    fn versions_semver_pre_versions() {
        assert!(newer("1.8.0", "1.8.0-beta.1"), "version finale > pré-version");
        assert!(newer("1.8.0-beta.2", "1.8.0-beta.1"));
        assert!(newer("1.8.0-beta.11", "1.8.0-beta.2"), "identifiants numériques comparés en nombres");
        assert!(newer("1.8.0-rc.1", "1.8.0-beta.9"));
        assert!(newer("1.8.0-alpha.1", "1.8.0-alpha"), "plus d'identifiants = plus récent");
        assert!(newer("1.8.0-alpha.beta", "1.8.0-alpha.1"), "alphanumérique > numérique");
        assert!(!newer("1.8.0+build.5", "1.8.0"), "métadonnées de construction ignorées");
        assert!(newer("1.10.0", "1.9.9"));
        assert!(newer("0.0.1", "0.0.1-alpha"));
        assert!(newer("0.0.2-alpha", "0.0.1-alpha"));
        assert!(newer("0.0.2-alpha", "0.0.1"));
        assert!(!newer("0.0.1-alpha", "0.0.1-alpha"));
        assert!(!newer("latest", "1.7.2"));
        assert!(newer("1.8.0", "illisible"));
        assert_eq!(parse_semver("1.2.3-beta..1"), None);
        assert_eq!(parse_semver("1.2.3.4"), None);
    }

    #[test]
    fn saved_repository() {
        assert_eq!(current_repo(&format!("{FORMER_OWNER}/kom")), "komavil/kom");
        assert_eq!(current_repo("me/kom"), "me/kom");
    }

    fn reponse() -> serde_json::Value {
        let dl = |n: &str| format!("https://github.com/komavil/kom/releases/download/v1.8.0/{n}");
        json!({
            "tag_name": "v1.8.0",
            "html_url": "https://github.com/komavil/kom/releases/tag/v1.8.0",
            "published_at": "2027-01-10T08:00:00Z",
            "body": "kom 1.8.0\n\n## Ajouté\n- fenêtre **Mise à jour**,\n  ligne coupée\n- `SHA256SUMS`",
            "assets": [
                {"name": "kom.exe", "browser_download_url": dl("kom.exe"), "size": 1100000},
                {"name": "SHA256SUMS", "browser_download_url": dl("SHA256SUMS"), "size": 160},
                {"name": "evil.exe", "browser_download_url": "https://example.org/evil.exe", "size": 1},
                {"name": "../x", "browser_download_url": dl("../x"), "size": 1},
                {"name": "kom.exe", "browser_download_url": "https://github.com/komavil/kom/releases/download/v1.7.2/kom.exe", "size": 1}
            ]
        })
    }

    #[test]
    fn lecture_de_la_release() {
        let r = parse_release(&reponse(), "komavil/kom").unwrap();
        assert_eq!(r.version, "1.8.0");
        assert_eq!(r.tag, "v1.8.0");
        assert_eq!(r.published, "2027-01-10");
        let noms: Vec<&str> = r.assets.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(noms, ["kom.exe", "SHA256SUMS"], "fichiers hors de cette release ignorés");
        assert!(parse_release(&reponse(), "autre/kom").is_none(), "page d'un autre dépôt refusée");
        assert!(parse_release(&reponse(), "pas un dépôt").is_none());
        for tag in ["v1.8.0; rm -rf /", "latest", "v1.8", "v1.8.0 "] {
            let mut bad = reponse();
            bad["tag_name"] = json!(tag);
            assert!(parse_release(&bad, "komavil/kom").is_none(), "{tag} accepté");
        }
        let mut bad = reponse();
        bad["html_url"] = json!("https://example.org/");
        assert!(parse_release(&bad, "komavil/kom").is_none());
        let mut beta = reponse();
        beta["tag_name"] = json!("v1.8.0-beta.1");
        assert_eq!(parse_release(&beta, "komavil/kom").unwrap().version, "1.8.0-beta.1");
    }

    #[test]
    fn installable_exige_exe_et_sha256sums() {
        let r = parse_release(&reponse(), "komavil/kom").unwrap();
        assert!(installable(&r, "1.7.2").is_ok());
        assert_eq!(installable(&r, "1.8.0").unwrap_err(), NotReady::UpToDate);
        assert_eq!(installable(&r, "1.9.0").unwrap_err(), NotReady::UpToDate);
        let mut sans = r.clone();
        sans.assets.retain(|a| a.name != SUMS_ASSET);
        assert_eq!(installable(&sans, "1.7.2").unwrap_err(), NotReady::NoSums);
        let mut sans = r.clone();
        sans.assets.retain(|a| a.name != EXE_ASSET);
        assert_eq!(installable(&sans, "1.7.2").unwrap_err(), NotReady::NoExe);
    }

    #[test]
    fn sha256sums_et_verification() {
        let mut exe = b"MZ".to_vec();
        exe.resize(4096, 7);
        let h = sha256_hex(&exe);
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let sums = format!("{}  kom-win64.zip\n{h}  kom.exe\n", "a".repeat(64));
        assert_eq!(sum_for(&sums, "kom.exe").unwrap(), h);
        assert_eq!(sum_for(&format!("{}  *kom.exe\r\n", h.to_uppercase()), "kom.exe").unwrap(), h);
        assert_eq!(sum_for(&sums, "kom.exe.sha256"), None);
        assert_eq!(sum_for("zz  kom.exe\n", "kom.exe"), None);
        assert_eq!(verify_exe(&exe, &sums), Ok(()));
        assert_eq!(verify_exe(&exe, "abc  kom-win64.zip\n"), Err(Check::NotListed));
        assert_eq!(verify_exe(b"<html>", &format!("{}  kom.exe\n", sha256_hex(b"<html>"))), Err(Check::NotExe));
        let mut autre = exe.clone();
        autre[100] = 8;
        let e = verify_exe(&autre, &sums).unwrap_err();
        assert!(matches!(e, Check::Mismatch { .. }));
        let t = e.text(true);
        assert!(t.contains(&format!("{}…", &h[..12])) && !t.contains(&h), "empreintes abrégées dans la fenêtre : {t}");
        assert!(Check::NotListed.text(true).contains("refusée") && Check::NotListed.text(false).contains("refused"));
    }

    #[test]
    fn annonce_de_la_ligne_d_etat() {
        assert_eq!(live_key(true, "Téléchargement… 0,1 Mo"), live_key(true, "Téléchargement… 0,9 Mo"), "progression : une seule annonce");
        assert_ne!(live_key(false, "kom 1.8.0 est à jour."), live_key(false, "Recherche en cours…"));
        assert_ne!(live_key(true, "x"), live_key(false, "x"));
    }

    #[test]
    fn notes_lisibles() {
        let n = notes_text("kom 1.8.0 : **gras**\nsuite\n\n### Modifié\n- Page Ports : source,\n  ligne coupée\n- `deux`\n");
        assert_eq!(n, "kom 1.8.0 : gras suite\r\n\r\nModifié\r\n  \u{2022} Page Ports : source, ligne coupée\r\n  \u{2022} deux");
        assert_eq!(notes_text(""), "");
    }

    #[test]
    fn consentement() {
        assert_eq!(consent(None), Consent::Ask);
        assert_eq!(consent(Some(0)), Consent::Manual);
        assert_eq!(consent(Some(1)), Consent::Auto);
        let now = 1_800_000_000;
        assert!(!auto_due(Consent::Ask, None, now), "aucune requête avant la réponse");
        assert!(!auto_due(Consent::Manual, None, now));
        assert!(auto_due(Consent::Auto, None, now));
        assert!(!auto_due(Consent::Auto, Some(now - 3600), now));
        assert!(auto_due(Consent::Auto, Some(now - INTERVAL_SECS), now));
        assert!(auto_due(Consent::Auto, Some(now + 999_999), now), "horloge revenue en arrière");
    }

    #[test]
    fn textes_fr_en() {
        for k in ALL {
            let (f, e) = (tr(true, k), tr(false, k));
            assert!(!f.is_empty() && !e.is_empty(), "{k:?}");
            for p in ["{v}", "{a}", "{d}", "{e}"] {
                assert_eq!(f.contains(p), e.contains(p), "{k:?} {p}");
            }
            assert_eq!(f.matches('&').count(), e.matches('&').count(), "{k:?} raccourci clavier");
            for tiers in ["NSX", "vCenter", "Clarity", "façon", "style "] {
                assert!(!f.contains(tiers) && !e.contains(tiers), "{k:?}");
            }
        }
        assert_eq!(fill(tr(true, T::UpToDate), "", "1.8.0", "", ""), "kom 1.8.0 est à jour.");
        assert_eq!(plain(tr(false, T::Install)), "Download and install");
    }
}
