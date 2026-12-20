use std::io::Write;
use std::os::unix::fs::symlink;

use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use super::*;

fn game(root: &Path) -> Game {
    let flavor = root.join("_forever_");
    fs::create_dir(&flavor).unwrap();
    fs::create_dir(root.join("Data")).unwrap();
    fs::write(root.join(".build.info"), "Product!STRING:0\nwowf\n").unwrap();
    fs::write(flavor.join("Wow-arm64.exe"), "").unwrap();
    game_at(root).unwrap().unwrap()
}

fn archive(path: &Path, files: &[(&str, &str)]) {
    let mut zip = ZipWriter::new(File::create(path).unwrap());
    for (name, data) in files {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(data.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

#[test]
fn reviewed_imports_preserve_collisions_and_back_up_only_owned_folders() {
    let temp = tempfile::tempdir().unwrap();
    let game = game(temp.path());
    let addons = game.flavor().join("Interface/AddOns");
    fs::create_dir_all(addons.join("sHARED")).unwrap();
    fs::write(addons.join("sHARED/keep"), "existing").unwrap();
    let saved = game.flavor().join("WTF/Account/A/SavedVariables");
    fs::create_dir_all(&saved).unwrap();
    fs::write(saved.join("One.lua"), "user settings").unwrap();
    let source = temp.path().join("selected.zip");
    archive(
        &source,
        &[
            (
                "outer/One/One_Forever.toc",
                "## Title: |cffffaa00First|r\n## Version: 1.2\n## Interface: 16001\n",
            ),
            ("outer/One/main.lua", "-- original"),
            ("outer/Shared/Shared.toc", "## Interface: 16001\n"),
            (
                "outer/Blizzard_Test/Blizzard_Test.toc",
                "## Interface: 16001\n",
            ),
        ],
    );
    let review = Review::read(&game, vec![source.clone()]).unwrap();
    assert!(review.errors.is_empty());
    let one = review
        .candidates
        .iter()
        .find(|entry| entry.name == "One")
        .unwrap();
    assert_eq!(one.manifest.title, "First");
    assert_eq!(one.manifest.version, "1.2");
    assert!(one.manifest.compatible);
    assert_eq!(
        review
            .candidates
            .iter()
            .filter(|entry| entry.blocked.is_some())
            .count(),
        2
    );
    assert!(!addons.join("One").exists());

    archive(
        &source,
        &[("Different/Different.toc", "## Title: Replacement")],
    );
    review.install(&game).unwrap();
    assert_eq!(
        fs::read_to_string(addons.join("One/main.lua")).unwrap(),
        "-- original"
    );
    assert_eq!(
        fs::read_to_string(addons.join("sHARED/keep")).unwrap(),
        "existing"
    );
    assert!(!addons.join("Blizzard_Test").exists());
    assert_eq!(Inventory::read(&game).unwrap().imports[0].name, "One");
    assert!(Removal::Imported("sHARED".into()).remove(&game).is_err());
    Removal::Imported("One".into()).remove(&game).unwrap();
    assert!(!addons.join("One").exists());
    let backup = fs::read_dir(&addons)
        .unwrap()
        .flatten()
        .find(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(".dsf-backup-")
        })
        .unwrap();
    assert_eq!(
        fs::read_to_string(backup.path().join("One/main.lua")).unwrap(),
        "-- original"
    );
    assert_eq!(
        fs::read_to_string(saved.join("One.lua")).unwrap(),
        "user settings"
    );
}

#[test]
fn import_rechecks_destinations_and_rejects_symlinked_game_directories() {
    let temp = tempfile::tempdir().unwrap();
    let game = game(temp.path());
    let source = temp.path().join("race.zip");
    archive(&source, &[("One/One.toc", ""), ("Two/Two.toc", "")]);
    let review = Review::read(&game, vec![source.clone()]).unwrap();
    let addons = game.flavor().join("Interface/AddOns");
    fs::create_dir(addons.join("tWO")).unwrap();
    assert_eq!(
        review.install(&game).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert!(!addons.join("One").exists());
    drop(review);
    let moved = temp.path().join("outside");
    fs::rename(&addons, &moved).unwrap();
    symlink(&moved, &addons).unwrap();
    assert!(Review::read(&game, vec![source]).is_err());
}

#[test]
fn archive_boundaries_reject_unsafe_names_types_and_limits() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("bad.zip");
    let cancel = AtomicBool::new(false);
    let reject = || {
        assert!(
            Archive::open(
                &path,
                MAX_IMPORT_BYTES,
                MAX_UNPACKED_BYTES,
                MAX_IMPORT_ENTRIES,
                &cancel
            )
            .is_err()
        );
    };
    for names in [
        ["Misc/Okay.txt", "Misc/COM1.txt"],
        ["Misc/Okay.txt", "Misc/.dsf-addon-owner"],
        ["Misc/Okay.txt", "misc/Conflict.txt"],
        ["Misc", "Misc/Child"],
    ] {
        archive(&path, &[(names[0], "data"), (names[1], "data")]);
        reject();
    }
    for (original, rejected) in [
        ("Misc/zz/escaped", "Misc/../escaped"),
        ("Misc/Okax.txt", "Misc/Okay.txt"),
    ] {
        archive(&path, &[("Misc/Okay.txt", "data"), (original, "data")]);
        // ZipWriter disallows duplicate names. Change both headers in the fixture.
        let mut bytes = fs::read(&path).unwrap();
        let offsets: Vec<_> = bytes
            .windows(original.len())
            .enumerate()
            .filter_map(|(index, name)| (name == original.as_bytes()).then_some(index))
            .collect();
        for offset in offsets {
            bytes[offset..offset + original.len()].copy_from_slice(rejected.as_bytes());
        }
        fs::write(&path, bytes).unwrap();
        reject();
    }
    let mut zip = ZipWriter::new(File::create(&path).unwrap());
    zip.add_symlink("Misc/linked", "../elsewhere", SimpleFileOptions::default())
        .unwrap();
    zip.finish().unwrap();
    reject();
    archive(&path, &[("One/One.toc", "longer than limit")]);
    for (compressed, expanded, entries) in [(1, 100, 1), (1000, 1, 1), (1000, 100, 0)] {
        assert!(Archive::open(&path, compressed, expanded, entries, &cancel).is_err());
    }
}

#[test]
fn catalog_pins_match_verified_archives() {
    assert_eq!(MANNERS.version, "1.15.25");
    assert_eq!(MANNERS.size, 20_661_874);
    assert_eq!(
        MANNERS.sha256,
        "212bc5e01c5baa97f912b3a338b33bcdf034535d83caba4c4cab42ab4b3470a5"
    );
    assert_eq!(
        MANNERS.url,
        "https://github.com/fpsacha/Manners/releases/download/v1.15.25/Manners-v1.15.25.zip"
    );

    assert_eq!(SPARKLES.version, "2.2.0");
    assert_eq!(SPARKLES.size, 28_288);
    assert_eq!(
        SPARKLES.sha256,
        "b546e46b0bc1c70c6bfd506678f1ac7e82fe1be8814e0aeba9d06d7fac437aec"
    );
    assert_eq!(
        SPARKLES.url,
        "https://github.com/svengabr/ForeverLootSparkles/releases/download/v2.2.0/ForeverLootSparkles-v2.2.0-forever.zip"
    );

    assert_eq!(LEVELSMITH.version, "1.13.0");
    assert_eq!(
        LEVELSMITH.folders,
        &["LevelSmith", "LevelSmith_DSForever"][..]
    );
    assert_eq!(LEVELSMITH.size, 144_548);
    assert_eq!(
        LEVELSMITH.sha256,
        "aa8f5d9d1891ff42824314a9e50d5c06de364b0eefab50c5b159158d64b3968b"
    );
    assert_eq!(
        LEVELSMITH.url,
        "https://github.com/tsnider92/LevelSmith/releases/download/1.13.0/LevelSmith-DSForever-1.13.0.zip"
    );

    assert_eq!(QUESTTRAIL.version, "4.9.1");
    assert_eq!(QUESTTRAIL.folders.len(), 11);
    assert_eq!(QUESTTRAIL.size, 21_336_616);
    assert_eq!(
        QUESTTRAIL.sha256,
        "03115f243d096407c8df10d4534d216f082346d4450b73cec7636d4583aab5b7"
    );
    assert_eq!(
        QUESTTRAIL.url,
        "https://edge.forgecdn.net/files/10205/341/QuestTrail-4.9.1.zip"
    );

    assert!(std::ptr::eq(PACKAGES[5], &LEVELSMITH));
    assert!(std::ptr::eq(PACKAGES[6], &QUESTTRAIL));
    assert_eq!(PACKAGES.len(), 7);
}

#[test]
fn spoken_updates_use_the_matching_track_for_each_installed_pack() {
    let releases = serde_json::json!([
        {"tag_name":"manager/v99.0.0","draft":false,"prerelease":false,"assets":[]},
        {"tag_name":"spoken/v3.15.0","draft":false,"prerelease":false,"assets":[
            {"name":"Spoken-3.15.0.zip","size":72663339,"digest":format!("sha256:{}", "ab".repeat(32))}
        ]},
        {"tag_name":"places-audio/v2.2.0","draft":false,"prerelease":false,"assets":[
            {"name":"SpokenPlacesAudio-2.2.0.zip","size":12345678,"digest":format!("sha256:{}", "cd".repeat(32))}
        ]}
    ]);
    let spoken = pick_release(&SPOKEN, &Version::parse("3.13.2").unwrap(), &releases).unwrap();
    assert_eq!(
        spoken.download.url,
        "https://github.com/rusty-key/spoken-wow/releases/download/spoken/v3.15.0/Spoken-3.15.0.zip"
    );
    let installed = Version::parse("2.1.0").unwrap();
    let places = pick_release(&catalog::SPOKEN_PLACES, &installed, &releases).unwrap();
    assert_eq!(places.version, "2.2.0");
    assert!(pick_release(&catalog::SPOKEN_BOSSES, &installed, &releases).is_none());
}

#[test]
fn addon_options_round_trip_and_keep_defaults() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("addon-options.json");
    let stop_close = &SPOKEN.options[0];
    let stop_accept = &SPOKEN.options[1];

    let mut options = Options::default();
    assert!(options.get(&SPOKEN, stop_close));
    assert!(!options.get(&SPOKEN, stop_accept));
    options.set(&path, &SPOKEN, stop_close, false).unwrap();
    options.set(&path, &SPOKEN, stop_accept, true).unwrap();

    let read = Options::read(&path).unwrap();
    assert!(!read.get(&SPOKEN, stop_close));
    assert!(read.get(&SPOKEN, stop_accept));
    assert!(read.auto_update());
    let missing = Options::read(&temp.path().join("none.json")).unwrap();
    assert!(missing.get(&SPOKEN, stop_close));
    assert!(missing.auto_update());
}

#[test]
fn global_addon_updates_override_legacy_choices_and_preserve_other_options() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("addon-options.json");
    let legacy = br#"{
        "retired-addon.auto_update": false,
        "spoken.auto_update": true,
        "spoken.stop_close": false
    }"#;
    fs::write(&path, legacy).unwrap();
    let options = Options::read(&path).unwrap();
    let mut spoken_options = Options::read(&path).unwrap();
    assert!(!options.auto_update());
    assert_eq!(fs::read(&path).unwrap(), legacy.as_slice());

    Options::set_auto_update(&path, true).unwrap();
    spoken_options
        .set(&path, &SPOKEN, &SPOKEN.options[1], true)
        .unwrap();
    assert!(spoken_options.auto_update());
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        saved,
        serde_json::json!({
            "auto_update": true,
            "retired-addon.auto_update": false,
            "spoken.auto_update": true,
            "spoken.stop_close": false,
            "spoken.stop_accept": true,
        })
    );

    fs::write(&path, br#"{"spoken.auto_update":true}"#).unwrap();
    assert!(Options::read(&path).unwrap().auto_update());
    Options::set_auto_update(&path, false).unwrap();
    assert!(!Options::read(&path).unwrap().auto_update());
}

#[test]
fn backup_cap_keeps_newest_two_per_addon_and_leaves_young_and_unmanaged_alone() {
    let temp = tempfile::tempdir().unwrap();
    let game = game(temp.path());
    let directory = Directory::open(game.flavor(), true).unwrap();
    let addons = directory.path();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let make = |name: String| fs::create_dir(addons.join(name)).unwrap();

    make(format!(".dsf-backup-Manners-{}", now - 300_000)); // oldest: gone
    make(format!(".dsf-backup-Manners-{}", now - 200_000)); // kept
    make(format!(".dsf-backup-Manners-{}", now - 100_000)); // kept
    make(format!(".dsf-backup-Polestar-{}", now - 300_000)); // under the cap: kept
    make(format!(".dsf-backup-Polestar-{}", now - 10)); // young: kept
    make(".dsf-backup-Notours".into()); // not our shape: ignored
    fs::write(
        addons.join(format!(".dsf-backup-Spoken-{}", now - 300_000)),
        "file",
    )
    .unwrap();

    let deleted = directory.cap_backups().unwrap();
    assert_eq!(
        deleted,
        vec![format!(".dsf-backup-Manners-{}", now - 300_000)]
    );
    assert!(
        !addons
            .join(format!(".dsf-backup-Manners-{}", now - 300_000))
            .exists()
    );
    assert!(
        addons
            .join(format!(".dsf-backup-Manners-{}", now - 200_000))
            .is_dir()
    );
    assert!(
        addons
            .join(format!(".dsf-backup-Manners-{}", now - 100_000))
            .is_dir()
    );
    assert!(addons.join(".dsf-backup-Notours").is_dir());
}

#[test]
fn versions_compare_numeric_components_and_require_plain_numbers() {
    assert!(Version::parse("1.10").unwrap() > Version::parse("1.2").unwrap());
    assert_eq!(Version::parse("v1.2.0"), Version::parse("1.2"));
    for malformed in ["v", "1..2", "1.2.", "1.2.0-beta.1", "18446744073709551616"] {
        assert!(Version::parse(malformed).is_none());
    }
}

#[test]
fn update_check_picks_the_newest_plain_release_on_the_package_track() {
    let digest = format!("sha256:{}", "ab".repeat(32));
    let releases = serde_json::json!([
        {"tag_name": 100},
        {"draft": false, "prerelease": false, "tag_name": "other/v9.0", "assets": []},
        {
            "draft": false,
            "prerelease": false,
            "tag_name": "v1.15.25",
            "assets": [{
                "name": "Manners-v1.15.25.zip",
                "digest": digest.clone(),
                "size": MANNERS.size,
                "browser_download_url": "https://example.invalid/1.15.25"
            }]
        },
        {
            "draft": false,
            "prerelease": true,
            "tag_name": "v1.16.0-beta.1",
            "assets": []
        },
        {
            "draft": false,
            "prerelease": false,
            "tag_name": "v1.15.26",
            "assets": [{
                "name": "Manners-v1.15.26.zip",
                "digest": digest,
                "size": MANNERS.size + 1_000,
                "browser_download_url": "https://example.invalid/1.15.26"
            }]
        }
    ]);
    let installed = Version::parse("v1.15.9").unwrap();
    let release = pick_release(&MANNERS, &installed, &releases).unwrap();
    assert_eq!(release.version, "1.15.26");
    assert_eq!(
        release.download.url,
        "https://github.com/fpsacha/Manners/releases/download/v1.15.26/Manners-v1.15.26.zip"
    );
    assert_eq!(release.download.size, MANNERS.size + 1_000);
    assert_eq!(release.download.sha256, "ab".repeat(32));
    assert_eq!(
        release.notice(&MANNERS, "v1.15.9"),
        "A newer version is out: Manners 1.15.26 (you have v1.15.9)."
    );
    assert!(pick_release(&MANNERS, &Version::parse("1.16").unwrap(), &releases).is_none());
    assert_eq!(
        pick_release(
            &MANNERS,
            &installed,
            &serde_json::json!([releases[2].clone()])
        )
        .unwrap()
        .version,
        MANNERS.version
    );
}

fn owned_folders(directory: &Path, package: &Package, folders: &[&str], version: &str) {
    for &name in folders {
        let folder = directory.join(name);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(".dsf-addon-owner"), package.owner()).unwrap();
        fs::write(folder.join(format!("{name}.toc")), toc(version)).unwrap();
    }
}

fn toc(version: &str) -> String {
    format!("## Interface: 16001\n## Version: {version}\n")
}

#[test]
fn automatic_updates_skip_incomplete_external_ambiguous_parked_and_disabled_sets() {
    let temp = tempfile::tempdir().unwrap();
    let game = game(temp.path());
    let flavor = game.flavor();
    let active = flavor.join("Interface/AddOns");
    let package = &LEVELSMITH;
    let eligible = || {
        Inventory::read(&game)
            .unwrap()
            .update_version(package)
            .is_some()
    };
    owned_folders(&active, package, &package.folders[..1], "v1.3");
    assert!(!eligible());
    owned_folders(&active, package, &package.folders[1..], "1.2");
    assert!(!eligible());
    owned_folders(&active, package, &package.folders[1..], "1.3");
    assert!(eligible());
    let secondary = active.join(package.folders[1]);
    fs::write(secondary.join(".dsf-addon-owner"), IMPORT_OWNER).unwrap();
    assert!(!eligible());
    fs::write(secondary.join(".dsf-addon-owner"), package.owner()).unwrap();
    let duplicate = active.join(package.folders[1].to_ascii_lowercase());
    symlink(&secondary, &duplicate).unwrap();
    assert!(!eligible());
    fs::remove_file(duplicate).unwrap();
    let parked = flavor.join("Interface/.dsf-disabled-addons");
    owned_folders(&parked, package, &package.folders[1..], "1.3");
    assert!(!eligible());
    fs::remove_dir_all(parked).unwrap();
    assert!(eligible());
    let path = temp.path().join("addon-options.json");
    Options::set_auto_update(&path, false).unwrap();
    update_dependencies(flavor, &path, &AtomicBool::new(false), &|_| {
        panic!("an opted-out install must not start a Play-time update check");
    })
    .unwrap();
    assert_eq!(
        Inventory::read(&game).unwrap().version(package),
        Some("v1.3")
    );
}

#[test]
fn play_skips_addon_scanning_when_updates_are_off_or_unreadable() {
    let temp = tempfile::tempdir().unwrap();
    let game = game(temp.path());
    let flavor = game.flavor();
    fs::write(flavor.join("Interface"), "not a directory").unwrap();
    let path = temp.path().join("addon-options.json");
    let update = || {
        update_dependencies(flavor, &path, &AtomicBool::new(false), &|_| {
            panic!("must not check for updates")
        })
    };
    fs::write(&path, br#"{"old-addon.auto_update":false}"#).unwrap();
    assert!(update().is_ok());
    fs::write(&path, b"{").unwrap();
    assert_eq!(update().unwrap_err().kind(), io::ErrorKind::Other);
    fs::write(
        &path,
        br#"{"auto_update":true,"old-addon.auto_update":false}"#,
    )
    .unwrap();
    assert_eq!(update().unwrap_err().kind(), io::ErrorKind::NotADirectory);
}

#[test]
fn polestar_upgrades_the_legacy_layout_and_backs_up_all_old_folders() {
    let temp = tempfile::tempdir().unwrap();
    let game = game(temp.path());
    let flavor = game.flavor();
    let package = &POLESTAR;
    let (old_version, old_folders) = package.legacy_layout().unwrap();
    let active = flavor.join("Interface/AddOns");
    owned_folders(&active, package, old_folders, old_version);
    owned_folders(&active, package, &["Polestar_Arcade"], old_version);
    let archive_version = toc(package.version);
    let names: Vec<_> = package
        .folders
        .iter()
        .map(|name| format!("{name}/{name}.toc"))
        .collect();
    let mut files: Vec<_> = names
        .iter()
        .map(|name| (name.as_str(), archive_version.as_str()))
        .collect();
    let candidate = Release {
        version: package.version.into(),
        number: Version::parse(package.version).unwrap(),
        download: package.into(),
    };
    let cancel = AtomicBool::new(false);
    let directory = Directory::open(flavor, false).unwrap();
    let installed = Installed::read(package, &directory, &directory.index().unwrap());
    let version = installed.update_version(&directory).unwrap();
    let stage = directory.stage().unwrap();
    let zip = stage.path().join("download.zip");
    files.push(("Foreign/Foreign.toc", &archive_version));
    archive(&zip, &files);
    assert!(
        unpack(
            package,
            fs::metadata(&zip).unwrap().len(),
            stage.path(),
            Some(&candidate.number),
            &cancel
        )
        .is_err()
    );
    drop(stage);
    files.pop();
    let stage = Directory::open(flavor, false).unwrap().stage().unwrap();
    let zip = stage.path().join("download.zip");
    archive(&zip, &files);
    unpack(
        package,
        fs::metadata(&zip).unwrap().len(),
        stage.path(),
        Some(&candidate.number),
        &cancel,
    )
    .unwrap();
    let arrival = active.join("polestar_groundtrail");
    fs::create_dir(&arrival).unwrap();
    fs::write(arrival.join("foreign.lua"), "keep").unwrap();
    assert!(
        !publish_update(
            flavor, package, &candidate, &installed, &version, &stage, &cancel
        )
        .unwrap()
    );
    assert!(active.join("Polestar_Arcade").is_dir());
    assert_eq!(
        fs::read_to_string(arrival.join("foreign.lua")).unwrap(),
        "keep"
    );
    fs::rename(&arrival, active.join("Unrelated")).unwrap();
    assert!(
        publish_update(
            flavor, package, &candidate, &installed, &version, &stage, &cancel
        )
        .unwrap()
    );
    assert!(active.join("Polestar_Arcade").is_dir());
    assert!(active.join("Polestar_GroundTrail").is_dir());
    assert!(active.join("Unrelated/foreign.lua").is_file());
    assert_eq!(
        Inventory::read(&game).unwrap().version(package),
        Some(package.version)
    );
    let backup = fs::read_dir(&active)
        .unwrap()
        .flatten()
        .find(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(".dsf-backup-Polestar-")
        })
        .unwrap()
        .path();
    assert!(old_folders.iter().all(|name| backup.join(name).is_dir()));
    assert!(!backup.join("Polestar_Arcade").exists());
    assert!(
        !publish_update(
            flavor, package, &candidate, &installed, &version, &stage, &cancel
        )
        .unwrap()
    );
}

#[test]
fn replacement_rolls_back_the_full_old_set_when_publication_fails_midway() {
    let temp = tempfile::tempdir().unwrap();
    let game = game(temp.path());
    let flavor = game.flavor();
    let active = flavor.join("Interface/AddOns");
    let package = &LEVELSMITH;
    owned_folders(&active, package, package.folders, "1.3");
    let directory = Directory::open(flavor, false).unwrap();
    let installed = Installed::read(package, &directory, &directory.index().unwrap());
    let stage = directory.stage().unwrap();
    let directory = stage.current(flavor).unwrap();
    directory.lock().unwrap();
    let primary = stage.path().join("parent");
    let second = primary.join("nested");
    fs::create_dir_all(&second).unwrap();
    let folders = [
        (package.folders[0].into(), primary),
        (package.folders[1].into(), second),
    ];
    assert!(
        stage
            .replace(
                &directory,
                package.folders[0],
                &folders,
                &package.owner(),
                &installed.owned
            )
            .is_err()
    );
    let inventory = Inventory::read(&game).unwrap();
    assert_eq!(inventory.version(package), Some("1.3"));
    assert_eq!(inventory.package(package), PackageState::Owned);
    assert!(!fs::read_dir(active).unwrap().flatten().any(|entry| {
        entry
            .file_name()
            .to_string_lossy()
            .starts_with(".dsf-backup-")
    }));
}

#[test]
fn managed_repair_preserves_matching_external_folders() {
    let temp = tempfile::tempdir().unwrap();
    let game = game(temp.path());
    let directory = Directory::open(game.flavor(), true).unwrap();
    let package = &POLESTAR;
    let path = directory.path().join("Polestar");
    fs::create_dir(&path).unwrap();
    fs::write(
        path.join("Polestar.toc"),
        format!("## Version: {}", package.version),
    )
    .unwrap();
    let owned = Installed::read(package, &directory, &directory.index().unwrap());
    assert!(owned.installable());
    assert!(!owned.missing.contains(&"Polestar"));
    assert!(owned.owned.is_empty());

    fs::write(path.join("Polestar.toc"), "## Version: different").unwrap();
    let owned = Installed::read(package, &directory, &directory.index().unwrap());
    assert!(!owned.installable());
    assert!(Removal::Managed(package).remove(&game).is_err());
    assert!(path.is_dir());
}

#[test]
fn managed_folders_remain_protected_until_play_restores_parked_addons() {
    let temp = tempfile::tempdir().unwrap();
    let game = game(temp.path());
    let interface = game.flavor().join("Interface");
    let parked = interface.join(".dsf-disabled-addons/foreversmartgraphics");
    let active = interface.join("AddOns/ForeverSmartGraphics");
    fs::create_dir_all(&parked).unwrap();
    fs::write(parked.join(".dsf-addon-owner"), "foreversmartgraphics").unwrap();
    fs::write(parked.join("settings.lua"), "original").unwrap();

    assert!(Inventory::read(&game).unwrap().is_parked(&SMART_GRAPHICS));
    let retry = AtomicBool::new(false);
    assert!(
        install_package(game.flavor(), &SMART_GRAPHICS, &retry, &|_| {
            panic!("the parked add-on must not reach download")
        })
        .is_err()
    );
    assert!(!active.exists());

    fs::create_dir_all(&active).unwrap();
    fs::write(active.join(".dsf-addon-owner"), "foreversmartgraphics").unwrap();
    assert!(Removal::Managed(&SMART_GRAPHICS).remove(&game).is_err());
    assert!(active.is_dir());
    assert_eq!(
        fs::read_to_string(parked.join("settings.lua")).unwrap(),
        "original"
    );

    fs::remove_dir_all(active.parent().unwrap()).unwrap();
    reconcile_launch_addons(game.flavor(), &BTreeSet::new(), false).unwrap();
    let inventory = Inventory::read(&game).unwrap();
    assert!(!inventory.is_parked(&SMART_GRAPHICS));
    assert_eq!(inventory.package(&SMART_GRAPHICS), PackageState::Owned);
}

#[test]
fn first_run_handles_optional_install_preferences_without_addons() {
    let temp = tempfile::tempdir().unwrap();
    let game = game(temp.path());
    let cancelled = AtomicBool::new(true);
    let progress = |_: &str| panic!("a cancelled launch must not download add-ons");

    install_dependencies(game.flavor(), false, false, false, &cancelled, progress).unwrap();
    for (polestar, smart_graphics) in [(true, false), (false, true)] {
        assert_eq!(
            install_dependencies(
                game.flavor(),
                polestar,
                smart_graphics,
                false,
                &cancelled,
                progress
            ),
            Err("Add-on download cancelled".to_owned())
        );
    }
    assert!(!game.flavor().join("Interface").exists());
}
