use super::tests::{connection, put, select};
use super::*;

const A: &str = "Games/First.sav";
const B: &str = "roms/nds/First.sav";
const ID: &str = "Nintendo 3DS/abcdabcdabcdabcdabcdabcdabcdabcd";

struct Fixture {
    tmp: tempfile::TempDir,
    c: Connection,
}
fn simulated_uuid(_: &str) -> Option<String> {
    Some("beefbeefbeefbeef".into())
}
impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let c = connection(tmp.path());
        let root = Path::new(&c.aura);
        fs::rename(
            root.join("Nintendo 3DS/00000000000000000000000000000000"),
            root.join(ID),
        )
        .unwrap();
        Self { tmp, c }
    }
    fn sync(&self, approval: Option<Approval>) -> Result<Pair> {
        run_with_identity(
            self.c.clone(),
            Some(select()),
            approval,
            self.tmp.path(),
            simulated_uuid,
        )
    }
    fn compare(&self) -> Pair {
        self.sync(None).unwrap()
    }
    fn save(&self, path: &str, data: &[u8]) {
        put(
            Path::new(if path == A {
                &self.c.aura
            } else {
                &self.c.lite
            }),
            path,
            data,
        );
    }
    fn check(&self, state: &str, source: Option<&str>, tracked: bool) {
        let view = self.compare();
        let game = first(&view);
        assert_eq!(game.state, state);
        assert_eq!(game.same, state == "same");
        assert_eq!(game.suggested.as_deref(), source);
        assert_eq!(game.tracked, tracked);
        let skipped = view.games.iter().find(|g| g.code == "ABCD").unwrap();
        assert!(!skipped.tracked && skipped.suggested.is_none());
    }
    fn apply(&self, source: Option<&str>, track: bool) -> Pair {
        self.sync(Some(approve(self.compare(), source, track)))
            .unwrap()
    }
    fn remember(&self) {
        assert!(self.apply(Some("aura"), true).backup.is_some());
        self.check("same", None, true);
    }
}
fn first(view: &Pair) -> &Game {
    view.games.iter().find(|g| g.code == "AMCE").unwrap()
}
fn approve(view: Pair, source: Option<&str>, track: bool) -> Approval {
    Approval {
        token: view.token,
        tracked: Some(if track { vec!["AMCE".into()] } else { vec![] }),
        choices: source
            .map(|s| BTreeMap::from([("AMCE".into(), s.into())]))
            .unwrap_or_default(),
    }
}

#[test]
fn opt_in_on_apply_only_and_suggestions_are_never_writes() {
    let f = Fixture::new();
    f.check("unknown", None, false);
    assert!(f.sync(Some(approve(f.compare(), None, true))).is_err());
    for selection in [vec!["NOPE"], vec!["AMCE", "AMCE"], vec!["AMCE", "ABCD"]] {
        let mut a = approve(f.compare(), Some("aura"), true);
        a.tracked = Some(selection.into_iter().map(String::from).collect());
        assert!(f.sync(Some(a)).is_err());
        assert_eq!(fs::read(Path::new(&f.c.lite).join(B)).unwrap(), b"lite");
    }
    f.remember();
    let recorded = f.compare();
    let game = first(&recorded);
    assert!(
        game.last_sync.is_some() && game.aura_modified.is_some() && game.lite_modified.is_some()
    );
    f.save(A, b"game");
    f.check("aura_changed", Some("aura"), true);
    f.apply(None, true);
    f.check("aura_changed", Some("aura"), true);
    assert_eq!(fs::read(Path::new(&f.c.lite).join(B)).unwrap(), b"aura");
    f.apply(Some("aura"), true);
    f.save(B, b"lite");
    f.check("lite_changed", Some("lite"), true);
    f.apply(Some("lite"), true);
    assert_eq!(fs::read(Path::new(&f.c.aura).join(A)).unwrap(), b"lite");
    f.save(A, b"mine");
    f.save(B, b"ours");
    f.check("conflict", None, true);
    f.apply(None, true);
    f.check("conflict", None, true);
    f.apply(Some("lite"), true);
    f.check("same", None, true);
    f.apply(None, false);
    f.save(B, b"next");
    f.check("unknown", None, false);
}

#[test]
fn changed_sizes_missing_saves_and_legacy_locations_need_review() {
    let f = Fixture::new();
    f.remember();
    f.save(B, b"longer");
    f.check("size_mismatch", None, true);
    f.save(A, b"longer");
    f.save(B, b"second");
    f.check("size_mismatch", None, true);
    f.save(A, b"aura");
    f.save(B, b"next");
    let l = Path::new(&f.c.lite);
    let a = Path::new(&f.c.aura);
    put(l, "roms/nds/saves/First.sav", b"old");
    f.check("unknown", None, true);
    assert!(!first(&f.compare()).trackable);
    fs::remove_file(l.join("roms/nds/saves/First.sav")).unwrap();
    let checksum = serde_json::json!({"sha256":sha256_hex(b"prev"),"sizeBytes":4}).to_string();
    put(l, &format!("{B}.sha256"), checksum.as_bytes());
    f.check("unknown", None, true);
    fs::remove_file(l.join(format!("{B}.sha256"))).unwrap();
    fs::remove_file(a.join(A)).unwrap();
    f.check("only_lite", None, true);
    fs::remove_file(l.join(B)).unwrap();
    f.check("missing", None, true);
    f.save(A, b"aura");
    f.check("only_aura", None, true);
    f.apply(Some("aura"), true);
    f.check("same", None, true);
}

#[test]
fn unreliable_identity_changed_volume_console_revision_or_path_cannot_inherit_tracking() {
    assert_eq!(
        tracking::volume_id("1e-2.1234abcd1234abcd").unwrap(),
        "1234abcd1234abcd"
    );
    for id in [
        "1e-2",
        "1.1234abcd1234abcd",
        "abc-123.not-a-uuid",
        "a-b.0000000000000000",
    ] {
        assert!(tracking::volume_id(id).is_none());
    }
    let f = Fixture::new();
    let unknown = run(f.c.clone(), Some(select()), None, f.tmp.path()).unwrap();
    assert!(!first(&unknown).trackable);
    assert!(run(
        f.c.clone(),
        Some(select()),
        Some(approve(unknown, Some("aura"), true)),
        f.tmp.path()
    )
    .is_err());
    f.remember();
    f.save(B, b"next");
    let other = run_with_identity(f.c.clone(), Some(select()), None, f.tmp.path(), |_| {
        Some("cafecafecafecafe".into())
    })
    .unwrap();
    assert!(!first(&other).tracked && first(&other).suggested.is_none());
    let a = Path::new(&f.c.aura);
    let id = a.join("Nintendo 3DS/22222222222222222222222222222222");
    fs::create_dir(&id).unwrap();
    assert!(!first(&f.compare()).trackable);
    fs::remove_dir(a.join(ID)).unwrap();
    f.check("unknown", None, false);
    fs::rename(id, a.join(ID)).unwrap();
    f.check("lite_changed", Some("lite"), true);
    for root in [
        a.join("Games/First.nds"),
        Path::new(&f.c.lite).join("roms/nds/First.nds"),
    ] {
        let mut bytes = fs::read(&root).unwrap();
        bytes[30] = 1;
        fs::write(root, bytes).unwrap();
    }
    f.check("unknown", None, false);
    f.apply(Some("lite"), true);
    f.save(B, b"more");
    fs::rename(a.join("Games/First.nds"), a.join("Games/Rename.nds")).unwrap();
    fs::rename(a.join(A), a.join("Games/Rename.sav")).unwrap();
    f.check("unknown", None, false);
}

#[test]
fn history_changes_invalidate_approval_and_failed_copies_never_advance_the_baseline() {
    let f = Fixture::new();
    f.save(B, b"aura");
    let old = approve(f.compare(), None, true);
    assert!(f.apply(None, true).backup.is_none());
    assert!(f.sync(Some(old)).is_err());
    f.save(A, b"test");
    let stale = approve(f.compare(), Some("aura"), true);
    f.save(A, b"news");
    assert!(f.sync(Some(stale)).is_err());
    let blocked = f.tmp.path().join("sync");
    fs::write(&blocked, b"blocked").unwrap();
    assert!(f
        .sync(Some(approve(f.compare(), Some("aura"), true)))
        .is_err());
    f.check("aura_changed", Some("aura"), true);
    fs::remove_file(blocked).unwrap();
    let old_request: Approval = serde_json::from_value(
        serde_json::json!({"token":f.compare().token,"choices":{"AMCE":"lite"}}),
    )
    .unwrap();
    f.sync(Some(old_request)).unwrap();
    f.check("same", None, true);
}

#[test]
fn remembered_hashes_are_private_and_bound_to_each_player_pair() {
    let f = Fixture::new();
    f.remember();
    f.save(A, b"next");
    let file = fs::read_dir(f.tmp.path())
        .unwrap()
        .flatten()
        .find(|e| e.file_name().to_string_lossy().starts_with("ds-saves-v1-"))
        .unwrap()
        .path();
    let data = fs::read_to_string(&file).unwrap();
    for private in [
        "AMCE", "owner001", "Games/", "ABAB", "abcdabcd", "Sky", "aura", "lite",
    ] {
        assert!(!data.contains(private));
    }
    let root = Path::new(&f.c.lite);
    let mut m: ProfilesManifest =
        serde_json::from_slice(&fs::read(root.join(PROFILES_MANIFEST_REL)).unwrap()).unwrap();
    let mut guest = m.profiles[0].clone();
    guest.is_owner = false;
    guest.display_name = "Guest".into();
    guest.uid8 = "guest001".into();
    m.profiles.push(guest);
    put(root, PROFILES_MANIFEST_REL, &json(&m).unwrap());
    let rom = "roms/nds/First.nds";
    let save = resolve_effective_ds_sav_rel_path(false, "guest001", "AMCE", rom).unwrap();
    put(root, &save, b"aura");
    let guest_preview = || {
        run_with_identity(
            f.c.clone(),
            Some(Selection {
                lite: "guest001".into(),
                ..select()
            }),
            None,
            f.tmp.path(),
            simulated_uuid,
        )
        .unwrap()
    };
    assert!(!first(&guest_preview()).trackable);
    put(
        root,
        &format!("{save}.meta"),
        canonicalize_rom_path(rom).unwrap().as_bytes(),
    );
    let other = guest_preview();
    assert!(first(&other).trackable);
    assert!(!first(&other).tracked && first(&other).suggested.is_none());
    f.check("aura_changed", Some("aura"), true);
    let reviewed = approve(f.compare(), Some("aura"), true);
    fs::write(file, b"{}").unwrap();
    assert!(f.sync(Some(reviewed)).is_err());
    assert_eq!(fs::read(root.join(B)).unwrap(), b"aura");
    f.check("unknown", None, false);
}
