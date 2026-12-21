mod archive;
mod catalog;
mod storage;
pub(crate) use storage::validate_bundled_folder;
#[cfg(test)]
mod tests;
mod updates;

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use regex::Regex;
use sha2::{Digest, Sha256};

#[cfg(test)]
use crate::launch::game_at;
use crate::launch::{Game, OptionalAddon, Settings};
use crate::localization::{tr, tr_format};

pub(crate) use archive::Manifest;
use archive::{Archive, MAX_IMPORT_BYTES, MAX_IMPORT_ENTRIES, MAX_UNPACKED_BYTES};
#[cfg(test)]
pub(crate) use catalog::{LEVELSMITH, MANNERS, QUESTTRAIL, SPARKLES};
pub(crate) use catalog::{PACKAGES, Package, PackageOption, SPOKEN, SPOKEN_MODULES};
use catalog::{POLESTAR, QUESTIEDB, SMART_GRAPHICS};
use storage::{Directory, Stage, fold, owns};
#[cfg(test)]
use updates::pick_release;
use updates::{Download, Version};
pub(crate) use updates::{Release, check_releases, transfer};

const IMPORT_OWNER: &str = "imported";

#[derive(Debug)]
pub(crate) struct Imported {
    pub name: String,
    pub manifest: Manifest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PackageState {
    Missing,
    Owned,
    Partial { repairable: bool, removable: bool },
    External { complete: bool, removable: bool },
}

#[derive(Debug, Default)]
pub(crate) struct Inventory {
    pub imports: Vec<Imported>,
    packages: BTreeMap<&'static str, PackageEntry>,
    parked: BTreeSet<String>,
}

#[derive(Debug)]
struct PackageEntry {
    state: PackageState,
    version: Option<String>,
    updatable: Option<Version>,
}

#[derive(Debug, Default)]
pub(crate) struct Options(BTreeMap<String, bool>);

impl Options {
    const AUTO_UPDATE: &str = "auto_update";

    pub(crate) fn read(path: &Path) -> io::Result<Self> {
        match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Self)
                .map_err(|error| io::Error::other(error)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn auto_update(&self) -> bool {
        self.0.get(Self::AUTO_UPDATE).copied().unwrap_or_else(|| {
            !self
                .0
                .iter()
                .any(|(key, enabled)| !enabled && key.ends_with(".auto_update"))
        })
    }

    pub(crate) fn set_auto_update(path: &Path, enabled: bool) -> io::Result<()> {
        Self::save(path, Self::AUTO_UPDATE.to_owned(), enabled).map(|_| ())
    }

    fn save(path: &Path, key: String, value: bool) -> io::Result<Self> {
        let directory = path.parent().expect("add-on options path has a directory");
        fs::create_dir_all(directory)?;
        let lock = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.with_extension("lock"))?;
        lock.lock()?;
        let mut options = Self::read(path)?;
        options.0.insert(key, value);
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        serde_json::to_writer(&mut file, &options.0).map_err(|error| io::Error::other(error))?;
        file.write_all(b"\n")?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(options)
    }

    pub(crate) fn get(&self, package: &Package, option: &PackageOption) -> bool {
        self.0
            .get(&Self::key(package, option))
            .copied()
            .unwrap_or(option.default)
    }

    pub(crate) fn set(
        &mut self,
        path: &Path,
        package: &Package,
        option: &PackageOption,
        value: bool,
    ) -> io::Result<()> {
        *self = Self::save(path, Self::key(package, option), value)?;
        Ok(())
    }

    fn key(package: &Package, option: &PackageOption) -> String {
        format!("{}.{}", package.folders[0].to_ascii_lowercase(), option.key)
    }
}

impl Inventory {
    pub(crate) fn read(game: &Game) -> io::Result<Self> {
        let parked = Directory::parked(game.flavor())?;
        let parked_index = parked
            .as_ref()
            .map(Directory::index)
            .transpose()?
            .unwrap_or_default();
        let mut inventory = Self {
            parked: parked_index.keys().cloned().collect(),
            ..Self::default()
        };
        let Some(directory) = open_existing(game.flavor())? else {
            if let Some(parked) = parked {
                for package in PACKAGES.into_iter().chain(SPOKEN_MODULES) {
                    if inventory.is_parked(package) {
                        inventory.packages.insert(
                            package.folders[0],
                            PackageEntry {
                                state: PackageState::Missing,
                                version: primary_version(package, &parked, &parked_index),
                                updatable: None,
                            },
                        );
                    }
                }
            }
            return Ok(inventory);
        };
        let index = directory.index()?;
        for (key, names) in &index {
            if names.len() != 1 {
                continue;
            }
            let name = &names[0];
            let path = directory.path().join(name);
            if !protected(key) && owns(&path, IMPORT_OWNER) {
                let manifest =
                    archive::installed_manifest(&path, name).unwrap_or_else(|_| Manifest {
                        title: name.clone(),
                        version: String::new(),
                        compatible: false,
                    });
                inventory.imports.push(Imported {
                    name: name.clone(),
                    manifest,
                });
            }
        }
        for package in PACKAGES.into_iter().chain(SPOKEN_MODULES) {
            let installed = Installed::read(package, &directory, &index);
            let updatable = (!inventory.is_parked(package))
                .then(|| installed.update_version(&directory))
                .flatten();
            let state = installed.state();
            let version = installed
                .version
                .or_else(|| primary_version(package, parked.as_ref()?, &parked_index));
            inventory.packages.insert(
                package.folders[0],
                PackageEntry {
                    state,
                    version,
                    updatable,
                },
            );
        }
        Ok(inventory)
    }

    pub(crate) fn package(&self, package: &Package) -> PackageState {
        self.packages
            .get(package.folders[0])
            .map(|install| install.state)
            .unwrap_or(PackageState::Missing)
    }

    pub(crate) fn version(&self, package: &Package) -> Option<&str> {
        self.packages.get(package.folders[0])?.version.as_deref()
    }

    pub(crate) fn update_version(&self, package: &Package) -> Option<&Version> {
        self.packages.get(package.folders[0])?.updatable.as_ref()
    }

    pub(crate) fn is_parked(&self, package: &Package) -> bool {
        is_parked(package, &self.parked)
    }
}

fn is_parked(package: &Package, parked: &BTreeSet<String>) -> bool {
    package
        .known_folders()
        .any(|name| parked.contains(&fold(name)))
        || (std::ptr::eq(package, &SPOKEN)
            && SPOKEN_MODULES
                .iter()
                .any(|module| is_parked(module, parked)))
}

fn check_parked(flavor: &Path, package: &Package) -> io::Result<()> {
    if is_parked(package, &Directory::parked_names(flavor)?) {
        return Err(io::Error::other(
            "Play once to restore the parked add-on folders.",
        ));
    }
    Ok(())
}

fn open_existing(flavor: &Path) -> io::Result<Option<Directory>> {
    match Directory::open(flavor, false) {
        Ok(directory) => Ok(Some(directory)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) fn reconcile_launch_addons(
    flavor: &Path,
    bundled: &BTreeSet<String>,
    enabled: bool,
) -> io::Result<()> {
    let owners = PACKAGES
        .into_iter()
        .chain(SPOKEN_MODULES)
        .chain([&QUESTIEDB])
        .flat_map(|package| {
            package
                .known_folders()
                .map(move |name| (fold(name), package.owner()))
        })
        .collect();
    let bundled = bundled
        .iter()
        .map(|name| (fold(name), name.as_str()))
        .collect();
    Directory::reconcile_launch_addons(flavor, &bundled, &owners, enabled)
}

fn protected(key: &str) -> bool {
    if ["wowcompanion", "blizzard_", ".dsf-", "spoken"]
        .iter()
        .any(|prefix| key.starts_with(prefix))
    {
        return true;
    }
    [
        "respecvoice",
        "questtrail",
        "questiedb",
        "polestar",
        "foreversmartgraphics",
        "foreverlootsparkles",
        "manners",
        "levelsmith",
    ]
    .iter()
    .any(|root| {
        key.strip_prefix(root)
            .is_some_and(|suffix| suffix.is_empty() || suffix.starts_with(['_', '-']))
    })
}

#[derive(Debug)]
pub(crate) struct Candidate {
    pub name: String,
    pub manifest: Manifest,
    pub size: u64,
    pub blocked: Option<&'static str>,
    source: PathBuf,
}

#[derive(Debug)]
pub(crate) struct Review {
    stage: Stage,
    pub candidates: Vec<Candidate>,
    pub errors: Vec<String>,
}

impl Review {
    pub(crate) fn read(game: &Game, paths: Vec<PathBuf>) -> io::Result<Self> {
        let directory = Directory::open(game.flavor(), true)?;
        let mut existing: BTreeSet<_> = directory.index()?.into_keys().collect();
        existing.extend(Directory::parked_names(game.flavor())?);
        let mut review = Self {
            stage: directory.stage()?,
            candidates: Vec::new(),
            errors: Vec::new(),
        };
        let mut bytes = MAX_UNPACKED_BYTES;
        let mut entries = MAX_IMPORT_ENTRIES;
        let cancel = AtomicBool::new(false);
        for (number, path) in paths.into_iter().enumerate() {
            let stage = review.stage.path().join(number.to_string());
            let result = Archive::open(&path, MAX_IMPORT_BYTES, bytes, entries, &cancel).and_then(
                |mut archive| {
                    let candidates = inspect(&mut archive, &stage, &existing)?;
                    bytes -= archive.bytes;
                    entries -= archive.entries;
                    Ok(candidates)
                },
            );
            match result {
                Ok(candidates) => {
                    existing.extend(
                        candidates
                            .iter()
                            .filter(|folder| folder.blocked.is_none())
                            .map(|folder| fold(&folder.name)),
                    );
                    review.candidates.extend(candidates);
                }
                Err(error) => {
                    match fs::remove_dir_all(&stage) {
                        Ok(()) => {}
                        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                        Err(error) => return Err(error),
                    }
                    review.errors.push(format!(
                        "{} · {error}",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    ));
                }
            }
        }
        Ok(review)
    }

    pub(crate) fn install(&self, game: &Game) -> io::Result<()> {
        let folders: Vec<_> = self
            .candidates
            .iter()
            .filter(|folder| folder.blocked.is_none())
            .map(|folder| (folder.name.clone(), folder.source.clone()))
            .collect();
        let directory = self.stage.current(game.flavor())?;
        directory.lock()?;
        let parked = Directory::parked_names(game.flavor())?;
        if folders.iter().any(|(name, _)| parked.contains(&fold(name))) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "A reviewed add-on now conflicts with a parked folder. Review the ZIPs again.",
            ));
        }
        self.stage.publish(&directory, &folders, IMPORT_OWNER)
    }
}

fn inspect(
    archive: &mut Archive,
    stage: &Path,
    existing: &BTreeSet<String>,
) -> io::Result<Vec<Candidate>> {
    let layout: BTreeMap<_, _> = archive
        .layout()?
        .into_iter()
        .map(|(root, (name, toc))| (root.to_owned(), (name, archive.files[toc], Vec::new())))
        .collect();
    let mut layout = layout;
    for (path, &entry) in &archive.files {
        for root in path.ancestors().skip(1) {
            if let Some((_, _, files)) = layout.get_mut(root) {
                files.push((path.strip_prefix(root).unwrap().to_owned(), entry));
                break;
            }
        }
    }
    let mut candidates = Vec::with_capacity(layout.len());
    let mut names = BTreeSet::new();
    for (name, toc, files) in layout.into_values() {
        let key = fold(&name);
        if !names.insert(key.clone()) {
            return Err(invalid("Duplicate add-on folder name."));
        }
        let blocked = if protected(&key) {
            Some("Reserved add-on name")
        } else if existing.contains(&key) {
            Some("Existing folder will be kept")
        } else {
            None
        };
        let manifest = archive.manifest(toc, &name)?;
        let source = stage.join(&name);
        let size = files.iter().map(|(_, entry)| entry.size).sum();
        if blocked.is_none() {
            for (path, entry) in files {
                archive.extract(entry, &source.join(path))?;
            }
        }
        candidates.push(Candidate {
            name,
            manifest,
            size,
            blocked,
            source,
        });
    }
    Ok(candidates)
}

fn primary_version(
    package: &Package,
    directory: &Directory,
    index: &BTreeMap<String, Vec<String>>,
) -> Option<String> {
    let [name] = index.get(&fold(package.folders[0]))?.as_slice() else {
        return None;
    };
    let path = directory.path().join(name);
    if !path.symlink_metadata().ok()?.is_dir() {
        return None;
    }
    let version = archive::installed_manifest(&path, name).ok()?.version;
    (!version.is_empty()).then_some(version)
}

fn layout(package: &Package, version: Option<&Version>) -> &'static [&'static str] {
    if let Some((legacy, folders)) = package.legacy_layout()
        && version.is_some()
        && version == Version::parse(legacy).as_ref()
    {
        return folders;
    }
    package.folders
}

struct Installed {
    folders: &'static [&'static str],
    version: Option<String>,
    missing: Vec<&'static str>,
    owned: BTreeMap<String, String>,
    owned_in_layout: usize,
    unexpected: bool,
    repairable: bool,
}

impl Installed {
    fn read(
        package: &Package,
        directory: &Directory,
        index: &BTreeMap<String, Vec<String>>,
    ) -> Self {
        let version = primary_version(package, directory, index);
        let folders = layout(
            package,
            version.as_deref().and_then(Version::parse).as_ref(),
        );
        let mut installed = Self {
            folders,
            version,
            missing: Vec::new(),
            owned: BTreeMap::new(),
            owned_in_layout: 0,
            unexpected: false,
            repairable: package.repair && folders == package.folders,
        };
        let owner = package.owner();
        for name in package.known_folders() {
            let in_layout = folders.contains(&name);
            match index.get(&fold(name)).map(Vec::as_slice) {
                None if in_layout => installed.missing.push(name),
                None => (),
                Some(names) => {
                    installed.unexpected |= !in_layout;
                    if let [actual] = names {
                        let path = directory.path().join(actual);
                        if owns(&path, &owner) {
                            installed.owned.insert(actual.clone(), owner.clone());
                            installed.owned_in_layout += usize::from(in_layout);
                        }
                        if installed.repairable && in_layout {
                            let toc = path.join(format!("{name}.toc"));
                            installed.repairable = !path.is_symlink()
                                && !toc.is_symlink()
                                && Manifest::from_file(&toc, name)
                                    .is_ok_and(|manifest| manifest.version == package.version);
                        }
                    } else {
                        installed.repairable = false;
                    }
                }
            }
        }
        installed.repairable &= !installed.unexpected;
        installed
    }

    fn state(&self) -> PackageState {
        let present = self.folders.len() - self.missing.len();
        match (
            present,
            self.missing.is_empty(),
            self.owned_in_layout == present,
        ) {
            (0, _, _) if !self.unexpected => PackageState::Missing,
            (_, true, true) => PackageState::Owned,
            (_, true, false) => PackageState::External {
                complete: true,
                removable: !self.owned.is_empty(),
            },
            (_, false, false) if !self.repairable && self.owned.is_empty() => {
                PackageState::External {
                    complete: false,
                    removable: false,
                }
            }
            _ => PackageState::Partial {
                repairable: self.repairable,
                removable: !self.owned.is_empty(),
            },
        }
    }

    fn installable(&self) -> bool {
        !self.unexpected
            && !self.missing.is_empty()
            && (self.repairable || self.missing.len() == self.folders.len())
    }

    fn update_version(&self, directory: &Directory) -> Option<Version> {
        if self.unexpected || self.state() != PackageState::Owned {
            return None;
        }
        let version = Version::parse(self.version.as_deref()?)?;
        self.owned
            .keys()
            .all(|name| matches_version(&directory.path().join(name), name, &version))
            .then_some(version)
    }
}

fn matches_version(path: &Path, folder: &str, version: &Version) -> bool {
    archive::installed_manifest(path, folder).is_ok_and(|manifest| {
        manifest.compatible && Version::parse(&manifest.version).as_ref() == Some(version)
    })
}

#[derive(Clone, Debug)]
pub(crate) enum Removal {
    Imported(String),
    Managed(&'static Package),
}

#[derive(Clone, Debug)]
pub(crate) struct AddonChange {
    pub message: String,
    pub preference: Option<(OptionalAddon, bool)>,
}

impl AddonChange {
    pub(crate) fn new(message: String) -> Self {
        Self {
            message,
            preference: None,
        }
    }

    fn remember(mut self, game: &Game, package: &Package, enabled: bool) -> Self {
        if let Some(preference) = package.preference {
            self.preference = Some((preference, enabled));
            if let Err(error) = Settings::remember_addon(game, preference, enabled) {
                self.message.push(' ');
                self.message.push_str(&error);
            }
        }
        self
    }
}

impl Removal {
    pub(crate) fn remove(&self, game: &Game) -> Result<AddonChange, String> {
        let directory = Directory::open(game.flavor(), false).map_err(|error| error.to_string())?;
        directory.lock().map_err(|error| error.to_string())?;
        let index = directory.index().map_err(|error| error.to_string())?;
        let removals = match self {
            Self::Imported(name) => {
                if protected(&fold(name))
                    || index.get(&fold(name)).map(Vec::as_slice) != Some(std::slice::from_ref(name))
                {
                    return Err("The add-on folder changed. Reopen Add-ons and try again.".into());
                }
                BTreeMap::from([(name.clone(), IMPORT_OWNER.to_owned())])
            }
            Self::Managed(package) => {
                check_parked(game.flavor(), package).map_err(|error| error.to_string())?;
                let mut owned = Installed::read(package, &directory, &index).owned;
                if !owned.is_empty() && std::ptr::eq(*package, &SPOKEN) {
                    for module in SPOKEN_MODULES {
                        owned.extend(Installed::read(module, &directory, &index).owned);
                    }
                }
                owned
            }
        };
        if removals.is_empty() {
            return Err("No Respec-owned add-on folders were found.".into());
        }
        let backup = directory
            .backup(&removals)
            .map_err(|error| error.to_string())?;
        let cap = directory.cap_backups().err().map(|error| error.to_string());
        drop(directory);
        let mut message = format!("Moved to Interface/AddOns/{backup}.");
        if let Some(error) = cap {
            message.push_str(&format!(" Backups not capped. {error}"));
        }
        let change = AddonChange::new(message);
        Ok(match self {
            Self::Managed(package) => change.remember(game, package, false),
            Self::Imported(_) => change,
        })
    }
}

pub fn install_dependencies(
    flavor: &Path,
    polestar: bool,
    smart_graphics: bool,
    questiedb: bool,
    cancel: &AtomicBool,
    progress: impl Fn(&str),
) -> Result<(), String> {
    let requested = [
        questiedb.then_some(&QUESTIEDB),
        polestar.then_some(&POLESTAR),
        smart_graphics.then_some(&SMART_GRAPHICS),
    ];
    let mut first_error = None;
    for package in requested.into_iter().flatten() {
        check_cancel(cancel).map_err(|error| error.to_string())?;
        if let Err(error) = install_package(flavor, package, cancel, &progress) {
            if error.kind() == io::ErrorKind::Interrupted {
                return Err(error.to_string());
            }
            first_error.get_or_insert_with(|| format!("{}: {error}", package.title));
        }
    }
    first_error.map_or(Ok(()), Err)
}

pub(crate) fn update_dependencies(
    flavor: &Path,
    options_path: &Path,
    cancel: &AtomicBool,
    progress: &impl Fn(&str),
) -> io::Result<()> {
    check_cancel(cancel)?;
    if !Options::read(options_path)?.auto_update() {
        return Ok(());
    }
    let Some(directory) = open_existing(flavor)? else {
        return Ok(());
    };
    let index = directory.index()?;
    let parked = Directory::parked_names(flavor)?;
    let installed: Vec<_> = PACKAGES
        .into_iter()
        .chain(SPOKEN_MODULES)
        .filter(|package| !is_parked(package, &parked))
        .filter_map(|package| {
            Installed::read(package, &directory, &index)
                .update_version(&directory)
                .map(|version| (package, version))
        })
        .collect();
    if installed.is_empty() {
        return Ok(());
    }
    progress(tr("Checking for add-on updates…"));
    let mut releases = check_releases(installed, cancel);
    releases.sort_by_key(|(_, release)| release.download.size);
    let deadline = Instant::now() + Duration::from_secs(120);
    for (package, release) in releases {
        check_cancel(cancel)?;
        let result = update_package(flavor, package, &release, deadline, cancel, progress);
        match result {
            Ok(true) => progress(&tr_format(
                "Updated {name} to {version}.",
                &[("name", &package.title), ("version", &release.version)],
            )),
            Ok(false) => (),
            Err(error) => eprintln!("Could not update {}. {error}", package.title),
        }
    }
    check_cancel(cancel)
}

fn update_package(
    flavor: &Path,
    package: &Package,
    release: &Release,
    deadline: Instant,
    cancel: &AtomicBool,
    progress: &impl Fn(&str),
) -> io::Result<bool> {
    check_parked(flavor, package)?;
    let directory = Directory::open(flavor, false)?;
    let installed = Installed::read(package, &directory, &directory.index()?);
    let Some(version) = installed.update_version(&directory) else {
        return Ok(false);
    };
    if !release.is_newer(&version) {
        return Ok(false);
    }
    let Some(timeout) = deadline.checked_duration_since(Instant::now()) else {
        return Ok(false);
    };
    let stage = directory.stage()?;
    progress(&tr_format(
        "Downloading {name}…",
        &[("name", &format!("{} {}", package.title, release.version))],
    ));
    download(
        &release.download,
        &stage.path().join("download.zip"),
        Some(timeout),
        cancel,
    )?;
    progress(&tr_format("Preparing {name}…", &[("name", &package.title)]));
    unpack(
        package,
        release.download.size,
        stage.path(),
        Some(&release.number),
        cancel,
    )?;
    publish_update(
        flavor, package, release, &installed, &version, &stage, cancel,
    )
}

fn publish_update(
    flavor: &Path,
    package: &Package,
    release: &Release,
    installed: &Installed,
    version: &Version,
    stage: &Stage,
    cancel: &AtomicBool,
) -> io::Result<bool> {
    let directory = stage.current(flavor)?;
    directory.lock()?;
    check_cancel(cancel)?;
    check_parked(flavor, package)?;
    let now = Installed::read(package, &directory, &directory.index()?);
    if now.owned != installed.owned
        || now.update_version(&directory).as_ref() != Some(version)
        || !release.is_newer(version)
    {
        return Ok(false);
    }
    let folders: Vec<_> = layout(package, Some(&release.number))
        .iter()
        .map(|&name| (name.to_owned(), stage.path().join(name)))
        .collect();
    stage.replace(
        &directory,
        package.folders[0],
        &folders,
        &package.owner(),
        &now.owned,
    )?;
    let _ = directory.cap_backups_for(Some(package.folders[0]));
    Ok(true)
}

pub(crate) fn install_managed(
    game: &Game,
    package: &Package,
    cancel: &AtomicBool,
) -> Result<AddonChange, String> {
    if game.product != "wowf" {
        return Err("These packages are pinned for WoW Forever.".into());
    }
    match install_package(game.flavor(), package, cancel, &|_| {}) {
        Ok(true) => {
            Ok(AddonChange::new(format!("Installed {}.", package.title))
                .remember(game, package, true))
        }
        Ok(false) => Ok(AddonChange::new(format!(
            "Existing {} folders were kept.",
            package.title
        ))),
        Err(error) if error.kind() == io::ErrorKind::Interrupted => {
            Ok(AddonChange::new("Add-on installation cancelled.".into()))
        }
        Err(error) => Err(error.to_string()),
    }
}

fn install_package(
    flavor: &Path,
    package: &Package,
    cancel: &AtomicBool,
    progress: &impl Fn(&str),
) -> io::Result<bool> {
    check_parked(flavor, package)?;
    let directory = Directory::open(flavor, true)?;
    if !Installed::read(package, &directory, &directory.index()?).installable() {
        return Ok(false);
    }
    let stage = directory.stage()?;
    let archive = stage.path().join("download.zip");
    progress(&tr_format(
        "Downloading {name}…",
        &[("name", &package.title)],
    ));
    download(&package.into(), &archive, None, cancel)?;
    progress(&tr_format("Preparing {name}…", &[("name", &package.title)]));
    unpack(package, package.size, stage.path(), None, cancel)?;
    let directory = stage.current(flavor)?;
    directory.lock()?;
    check_cancel(cancel)?;
    check_parked(flavor, package)?;
    let installed = Installed::read(package, &directory, &directory.index()?);
    if !installed.installable() {
        return Ok(false);
    }
    let folders: Vec<_> = installed
        .missing
        .iter()
        .map(|&name| (name.to_owned(), stage.path().join(name)))
        .collect();
    stage.publish(&directory, &folders, &package.owner())?;
    let _ = directory.cap_backups();
    Ok(true)
}

fn unpack(
    package: &Package,
    size: u64,
    stage: &Path,
    expected: Option<&Version>,
    cancel: &AtomicBool,
) -> io::Result<()> {
    static NOTICE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(licen[cs]e|copying|third[_-]?party|notices?|credits)([._-].*)?$")
            .unwrap()
    });
    let folders = layout(package, expected);
    let limit = (size * 8).clamp(MAX_UNPACKED_BYTES, 4_000_000_000);
    let mut archive = Archive::open(&stage.join("download.zip"), size, limit, 40_000, cancel)?;
    let mut notices = Vec::new();
    let mut manifests = BTreeSet::new();
    for (path, entry) in std::mem::take(&mut archive.files) {
        check_cancel(cancel)?;
        let root = path.iter().next().unwrap().to_str().unwrap();
        let depth = path.iter().count();
        if depth == 1 && NOTICE.is_match(root) {
            archive.extract(entry, &stage.join(&path))?;
            notices.push(path);
        } else if depth > 1 && folders.contains(&root) {
            if depth == 2 && archive::is_manifest(&path) {
                manifests.insert(root.to_owned());
            }
            archive.extract(entry, &stage.join(path))?;
        } else if expected.is_some() && (depth > 1 || archive::is_manifest(&path)) {
            return Err(invalid(format!(
                "Unexpected add-on path in update: {}.",
                path.display()
            )));
        }
    }
    for &folder in folders {
        if !manifests.contains(folder) {
            return Err(invalid(format!("Missing {folder} add-on manifest.")));
        }
        let directory = stage.join(folder);
        if let Some(version) = expected
            && !matches_version(&directory, folder, version)
        {
            return Err(invalid(format!(
                "Unexpected version or interface in {folder}."
            )));
        }
        let names: BTreeSet<_> = directory
            .read_dir()?
            .filter_map(Result::ok)
            .map(|entry| fold(&entry.file_name().to_string_lossy()))
            .collect();
        for notice in &notices {
            if !names.contains(&fold(&notice.to_string_lossy())) {
                fs::copy(stage.join(notice), directory.join(notice))?;
            }
        }
    }
    if std::ptr::eq(package, &QUESTIEDB) {
        let config = fs::read_to_string(stage.join("QuestieDB/src/config.lua"))?;
        let contract = |pattern: &str| -> Option<u32> {
            Regex::new(pattern)
                .ok()?
                .captures(&config)?
                .get(1)?
                .as_str()
                .parse()
                .ok()
        };
        if !matches!(
            (contract(r"\bminSupportedContract\s*=\s*(\d+)"), contract(r"\bcontractVersion\s*=\s*(\d+)")),
            (Some(lower), Some(upper)) if lower <= 1 && 1 <= upper
        ) {
            return Err(invalid("QuestieDB does not advertise contract 1."));
        }
    }
    Ok(())
}

fn check_cancel(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Add-on download cancelled",
        ))
    } else {
        Ok(())
    }
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}
fn download(
    addon: &Download,
    destination: &Path,
    timeout: Option<Duration>,
    cancel: &AtomicBool,
) -> io::Result<()> {
    {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(destination)?;
        transfer(&addon.url, &mut file, addon.size, timeout, cancel)?;
    }
    let mut file = File::open(destination)?;
    if file.metadata()?.len() != addon.size {
        return Err(invalid("Add-on download size mismatch"));
    }
    let mut digest = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        check_cancel(cancel)?;
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
    }
    if format!("{:x}", digest.finalize()) != addon.sha256 {
        return Err(invalid("Add-on download checksum mismatch"));
    }
    Ok(())
}
