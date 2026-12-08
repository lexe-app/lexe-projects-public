//! The promises that hold across the workspace.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use toml::{Table, Value};

/// The CLI's crate, which alone turns `raw-page` on.
const CLI: &str = "lexe-cloud-client";
/// The crates that may depend on [`CLI`], by their directory from the
/// monorepo's root: the root workspace's backend, which shares its code.
const CLI_DEPENDENTS: &[&str] = &["lexe-cloud/backend"];
/// The crates of lexe.bot's that may reach [`CLI`], through
/// [`CLI_DEPENDENTS`]: lexe.bot's backend, in its tests, and its end-to-end
/// tests, which run a `lexebot` beside lexe.cloud's backend.
const CLI_REACHERS: &[&str] = &["lexe-bot/backend", "lexe-bot/e2e"];
/// The kinds of dependency a crate's dependents are built with too, unlike
/// its tests' own.
const BUILT_WITH: &[&str] = &["dependencies", "build-dependencies"];
/// Every kind of dependency.
const ANY: &[&str] =
    &["dependencies", "dev-dependencies", "build-dependencies"];

/// No crate that a released `lexebot` is built with turns `raw-page` on, a
/// released `lexebot` is built as that package alone, and the source of
/// lexe.bot's crates names none of the feature's steps: so a released
/// `lexebot` has none of them.
///
/// A crate built in one with the CLI's crate, as in a build of a whole
/// workspace, has the feature on too: so both workspaces are read, the
/// root one in the monorepo alone ([`raw_page_holes`]).
#[test]
fn raw_page_is_the_clis_alone() {
    let repo = Repo::here();
    let root = repo.root.is_some();
    let holes = raw_page_holes(&|path| repo.read(path), root);
    assert!(holes.is_empty(), "{holes:#?}");

    // The source of lexe.bot's crates, file by file.
    let names = [
        "raw-page",
        "raw_page",
        ".screenshot(",
        ".eval(",
        ".selects(",
    ];
    let mut files = Vec::new();
    for prefix in workspaces(root) {
        let workspace = parse(&repo.read(&format!("{prefix}Cargo.toml")));
        let lexe_bot = members(&workspace).into_iter();
        let lexe_bot =
            lexe_bot.filter(|member| member.starts_with("lexe-bot/"));
        let lexe_bot =
            lexe_bot.map(|member| repo.path(&format!("{prefix}{member}/src")));
        files.extend(lexe_bot);
    }
    let lexebot = repo.path("public/lexe-bot/lexebot/src");
    assert!(files.contains(&lexebot), "{files:?}");
    let mut read = 0;
    while let Some(path) = files.pop() {
        if path.is_dir() {
            let entries = fs::read_dir(&path).unwrap();
            files.extend(entries.map(|entry| entry.unwrap().path()));
            continue;
        }
        let Ok(source) = fs::read_to_string(&path) else {
            continue;
        };
        read += 1;
        for name in names {
            assert!(!source.contains(name), "{}: {name}", path.display());
        }
    }
    assert!(read > 50, "{read}");
}

/// Each way a manifest could give a released `lexebot` the steps of
/// `raw-page` is found, however its TOML is written.
#[test]
fn raw_page_holes_are_found() {
    let repo = Repo::here();
    let client = "\"../../lexe-cloud/client\"";
    let from_root = "{ path = \"../../public/lexe-cloud/client\" }";
    // A manifest, the line a hole goes after ("" for its end), the hole,
    // and what is found.
    let public = [
        (
            "public/lexe-bot/core/Cargo.toml",
            "[dependencies]",
            format!("{CLI}.path = {client}"),
            "public/lexe-bot/core depends on lexe-cloud-client",
        ),
        (
            "public/lexe-bot/lexebot/Cargo.toml",
            "[dependencies]",
            format!("cloud={{package=\"{CLI}\",path={client}}}"),
            "public/lexe-bot/lexebot reaches lexe-cloud-client",
        ),
        (
            "public/lexe-cloud/core/Cargo.toml",
            "",
            format!("[dependencies.lexe-cloud-client]\npath = {client}"),
            "public/lexe-cloud/core depends on lexe-cloud-client",
        ),
        (
            "public/Cargo.toml",
            "[workspace.dependencies]",
            "lexe-cloud-browser = { path = \"lexe-cloud/browser\", features = \
             [\"raw-page\"] }"
                .to_owned(),
            "public/Cargo.toml names raw-page",
        ),
        (
            "public/lexe-cloud/core/Cargo.toml",
            "",
            "[features]\ncloud = [\n  \"lexe-cloud-browser/raw-page\",\n]"
                .to_owned(),
            "public/lexe-cloud/core/Cargo.toml names raw-page",
        ),
    ];
    let root = [
        (
            "lexe-bot/e2e/Cargo.toml",
            "[dependencies]",
            format!("lexe-cloud-client = {from_root}"),
            "lexe-bot/e2e depends on lexe-cloud-client",
        ),
        (
            "lexe-bot/entity/Cargo.toml",
            "",
            "[dev-dependencies]\nbackend = { package = \"lexe-cloud-backend\", \
             path = \"../../lexe-cloud/backend\" }"
                .to_owned(),
            "lexe-bot/entity reaches lexe-cloud-client",
        ),
        (
            "lexe-crm/server/Cargo.toml",
            "",
            format!(
                "[target.'cfg(unix)'.dev-dependencies]\n{CLI} = {from_root}"
            ),
            "lexe-crm/server depends on lexe-cloud-client",
        ),
    ];
    let root = root.into_iter().filter(|_| repo.root.is_some());

    for (manifest, after, hole, found) in public.into_iter().chain(root) {
        let read = |path: &str| {
            let text = repo.read(path);
            if path != manifest {
                return text;
            }
            match after {
                "" => format!("{text}\n{hole}\n"),
                after => {
                    let line = format!("\n{after}\n");
                    assert!(text.contains(&line), "{manifest}: {after}");
                    text.replacen(&line, &format!("{line}{hole}\n"), 1)
                }
            }
        };
        let holes = raw_page_holes(&read, repo.root.is_some());
        assert!(
            holes.iter().any(|hole| hole == found),
            "{found}: {holes:#?}"
        );
    }
}

/// Why a released `lexebot` could have the steps of `raw-page`, by the
/// manifests `read` gives by their paths from the monorepo's root, the root
/// workspace's among them if `root`:
/// - a manifest of the public workspace's but the CLI's crate's names the
///   feature, as a feature to turn on;
/// - a crate depends on the CLI's crate, but those of [`CLI_DEPENDENTS`];
/// - a crate of lexe.bot's reaches the CLI's crate, by any path, but those of
///   [`CLI_REACHERS`].
fn raw_page_holes(read: &dyn Fn(&str) -> String, root: bool) -> Vec<String> {
    let mut holes = Vec::new();
    let mut crates = BTreeMap::<String, Crate>::new();
    for prefix in workspaces(root) {
        let path = format!("{prefix}Cargo.toml");
        let workspace = parse(&read(&path));
        let public = prefix == "public/";
        if public && workspace.values().any(names_raw_page) {
            holes.push(format!("{path} names raw-page"));
        }
        let shared = workspace
            .get("workspace")
            .and_then(|w| w.get("dependencies"));
        for member in members(&workspace) {
            let dir = format!("{prefix}{member}");
            let path = format!("{dir}/Cargo.toml");
            let manifest = parse(&read(&path));
            let name = manifest["package"]["name"].as_str().unwrap().to_owned();
            let names = manifest.values().any(names_raw_page);
            if public && name != CLI && names {
                holes.push(format!("{path} names raw-page"));
            }
            let depends = dependencies(&manifest, shared, ANY);
            if depends.contains(CLI) && !CLI_DEPENDENTS.contains(&dir.as_str())
            {
                holes.push(format!("{dir} depends on {CLI}"));
            }
            let built_with = dependencies(&manifest, shared, BUILT_WITH);
            let krate = Crate {
                name,
                depends,
                built_with,
            };
            crates.insert(dir, krate);
        }
    }

    // From each crate of lexe.bot's, what it and its tests are built with,
    // then what each of those is built with, to the CLI's crate.
    let by_name = crates
        .values()
        .map(|krate| (krate.name.as_str(), &krate.built_with));
    let by_name = by_name.collect::<BTreeMap<_, _>>();
    let lexe_bot = crates.iter().filter(|(dir, _)| {
        let lexe_bot =
            dir.starts_with("public/lexe-bot/") || dir.starts_with("lexe-bot/");
        lexe_bot && !CLI_REACHERS.contains(&dir.as_str())
    });
    for (dir, krate) in lexe_bot {
        let next = krate.depends.iter().map(String::as_str);
        let mut next = next.collect::<Vec<_>>();
        let mut seen = BTreeSet::new();
        while let Some(name) = next.pop() {
            if name == CLI {
                holes.push(format!("{dir} reaches {CLI}"));
                break;
            }
            if seen.insert(name)
                && let Some(built_with) = by_name.get(name)
            {
                next.extend(built_with.iter().map(String::as_str));
            }
        }
    }
    holes
}

/// A crate of a workspace's, by its manifest.
struct Crate {
    name: String,
    /// What it and its tests are built with.
    depends: BTreeSet<String>,
    /// What it is built with, and its dependents with it.
    built_with: BTreeSet<String>,
}

/// The names of the packages `manifest` depends on, in its tables of
/// `kinds` of dependency, for any target, those it takes from its
/// workspace's, `shared`, among them.
fn dependencies(
    manifest: &Table,
    shared: Option<&Value>,
    kinds: &[&str],
) -> BTreeSet<String> {
    let targets = manifest.get("target").and_then(Value::as_table);
    let targets = targets.into_iter().flat_map(|targets| targets.values());
    let tables = [manifest]
        .into_iter()
        .chain(targets.filter_map(Value::as_table));
    let tables = tables
        .flat_map(|table| kinds.iter().filter_map(|kind| table.get(*kind)));
    let entries = tables.filter_map(Value::as_table).flatten();
    entries
        .map(|(key, entry)| {
            // The workspace's entry, if it is taken from there.
            let entry = match entry.get("workspace").and_then(Value::as_bool) {
                Some(true) =>
                    shared.and_then(|shared| shared.get(key)).unwrap_or(entry),
                _ => entry,
            };
            let package = entry.get("package").and_then(Value::as_str);
            package.unwrap_or(key).to_owned()
        })
        .collect()
}

/// Whether a string of `value`, not a key, names `raw-page`, as a feature
/// to turn on does.
fn names_raw_page(value: &Value) -> bool {
    match value {
        Value::String(string) => string.contains("raw-page"),
        Value::Array(values) => values.iter().any(names_raw_page),
        Value::Table(table) => table.values().any(names_raw_page),
        _ => false,
    }
}

/// Each workspace's folder from the monorepo's root, the root one's if
/// `root`.
fn workspaces(root: bool) -> impl Iterator<Item = &'static str> {
    [Some("public/"), root.then_some("")].into_iter().flatten()
}

/// The members of `workspace`'s manifest, by their directories.
fn members(workspace: &Table) -> Vec<&str> {
    let members = workspace["workspace"]["members"].as_array().unwrap();
    members
        .iter()
        .map(|member| member.as_str().unwrap())
        .collect()
}

fn parse(text: &str) -> Table {
    text.parse::<Table>().unwrap()
}

/// The public workspace, and the monorepo's root, if it is in one.
struct Repo {
    public: PathBuf,
    root: Option<PathBuf>,
}

impl Repo {
    fn here() -> Self {
        let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let public = crate_dir.join("../..").canonicalize().unwrap();
        // Published alone, the public workspace has no `public/` folder.
        let in_monorepo =
            public.file_name().is_some_and(|name| name == "public");
        let root = public.parent().filter(|_| in_monorepo);
        let root = root.filter(|root| root.join("Cargo.toml").exists());
        Self {
            root: root.map(Path::to_owned),
            public,
        }
    }

    /// The file at `path` from the monorepo's root.
    fn read(&self, path: &str) -> String {
        let file = self.path(path);
        fs::read_to_string(&file).unwrap_or_else(|e| panic!("{path}: {e}"))
    }

    /// Where `path` from the monorepo's root is.
    fn path(&self, path: &str) -> PathBuf {
        match path.strip_prefix("public/") {
            Some(path) => self.public.join(path),
            None => self.root.as_ref().expect("In the monorepo").join(path),
        }
    }
}
