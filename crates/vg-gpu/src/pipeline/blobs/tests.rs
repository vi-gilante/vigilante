use std::cell::RefCell;
use std::fs;

use windows::Win32::Foundation::{E_ABORT, E_INVALIDARG};

use super::*;

const PSO: &str = "0123456789abcdef0123456789abcdef";
const A: WindowsIdentity = WindowsIdentity {
    adapter: [0xA1; 32],
    driver: 10,
    pix: false,
};
const BLOB_A: &[u8] = b"driver blob made by A";
const BLOB_B: &[u8] = b"driver blob made by B";

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target")
            .join(format!("vg-pso-test-{}-{nonce}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Call<T> {
    Accepted(T),
    Rejected(T),
    Compiled,
}

#[derive(Default)]
struct Driver(RefCell<Vec<Call<Vec<u8>>>>);

impl Driver {
    fn request(&self, store: &Store, own: &[u8], warmup: bool) -> bool {
        let (result, skipped) = unless_on_disk(warmup, || {
            pipeline_in(
                Some(store),
                PSO,
                "graphics",
                |cached| {
                    let mut calls = self.0.borrow_mut();
                    match cached {
                        Some(cached) if cached == own => {
                            calls.push(Call::Accepted(cached.to_vec()))
                        }
                        Some(cached) => {
                            calls.push(Call::Rejected(cached.to_vec()));
                            return Err(E_INVALIDARG.into());
                        }
                        None => calls.push(Call::Compiled),
                    }
                    Ok(Arc::<[u8]>::from(own))
                },
                |pso| Ok(pso.clone()),
            )
        });
        if skipped {
            assert_eq!(result.unwrap_err().code(), E_ABORT);
        } else {
            assert_eq!(&*result.unwrap(), own);
        }
        skipped
    }

    fn assert_calls(&self, expected: &[Call<&[u8]>]) {
        let calls = self.0.take();
        let actual: Vec<_> = calls
            .iter()
            .map(|call| match call {
                Call::Accepted(blob) => Call::Accepted(blob.as_slice()),
                Call::Rejected(blob) => Call::Rejected(blob.as_slice()),
                Call::Compiled => Call::Compiled,
            })
            .collect();
        assert_eq!(actual, expected);
    }
}

fn disk(root: &Path, identity: WindowsIdentity) -> Store {
    Store::new(root, Scope::NativeWindows(Some(identity)))
}

fn entry(store: &Store) -> PathBuf {
    path_of(store.entries.as_deref().unwrap(), PSO)
}

fn await_persistence(store: &Store, blob: &[u8]) {
    let path = entry(store);
    let bytes = [header(blob).as_slice(), blob].concat();
    let began = Instant::now();
    loop {
        if fs::read(&path).is_ok_and(|actual| actual == bytes) {
            break;
        }
        assert!(
            began.elapsed() < Duration::from_secs(5),
            "entry did not reach disk: {path:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn a_b_a(identity_b: WindowsIdentity) {
    let scratch = Scratch::new();
    let driver = Driver::default();

    let a = disk(&scratch.0, A);
    assert!(
        !driver.request(&a, BLOB_A, true),
        "A's initial warmup must miss"
    );
    driver.assert_calls(&[Call::Compiled]);
    await_persistence(&a, BLOB_A);
    drop(a);

    let b = disk(&scratch.0, identity_b);
    assert!(
        !b.on_disk(PSO),
        "A's on-disk blob must not be a warmup hit for B"
    );
    assert!(!driver.request(&b, BLOB_B, true));
    driver.assert_calls(&[Call::Compiled]);
    await_persistence(&b, BLOB_B);
    drop(b);

    // Reopen with empty in-memory queues. Both entries must survive on disk.
    let a = disk(&scratch.0, A);
    let b = disk(&scratch.0, identity_b);
    for (store, blob) in [(&a, BLOB_A), (&b, BLOB_B)] {
        assert!(
            driver.request(store, blob, true),
            "warmup must find this configuration's file"
        );
        driver.assert_calls(&[]);
        assert!(!driver.request(store, blob, false));
        driver.assert_calls(&[Call::Accepted(blob)]);
    }
}

#[test]
fn adapter_change_preserves_both_blob_sets() {
    a_b_a(WindowsIdentity {
        adapter: [0xB2; 32],
        ..A
    });
}

#[test]
fn driver_change_preserves_both_blob_sets() {
    a_b_a(WindowsIdentity { driver: 20, ..A });
}

#[test]
fn pix_change_preserves_both_blob_sets() {
    a_b_a(WindowsIdentity { pix: true, ..A });
}

#[test]
fn legacy_windows_blobs_are_ignored_and_incomplete_identity_reuses_only_memory() {
    let scratch = Scratch::new();
    let driver = Driver::default();
    let legacy_blobs = [
        ("blobs", b"legacy default blob".as_slice()),
        ("blobs-pix", b"legacy PIX blob".as_slice()),
    ];
    for (folder, blob) in legacy_blobs {
        write(&scratch.0.join(folder), PSO, blob, false);
    }

    let memory = Store::new(&scratch.0, Scope::NativeWindows(None));
    assert!(memory.entries.is_none());
    assert!(!driver.request(&memory, BLOB_A, true));
    driver.assert_calls(&[Call::Compiled]);
    assert!(driver.request(&memory, BLOB_A, true));
    assert!(!driver.request(&memory, BLOB_A, false));
    driver.assert_calls(&[Call::Accepted(BLOB_A)]);
    drop(memory);

    let next_process = Store::new(&scratch.0, Scope::NativeWindows(None));
    assert!(!next_process.on_disk(PSO));
    assert_eq!(
        fs::read_dir(&scratch.0).unwrap().count(),
        legacy_blobs.len()
    );
    assert!(!driver.request(&next_process, BLOB_B, false));
    driver.assert_calls(&[Call::Compiled]);

    for pix in [false, true] {
        let store = disk(&scratch.0, WindowsIdentity { pix, ..A });
        assert!(!driver.request(&store, BLOB_A, true));
        driver.assert_calls(&[Call::Compiled]);
        await_persistence(&store, BLOB_A);
    }
    for (folder, blob) in legacy_blobs {
        assert_eq!(
            fs::read(path_of(&scratch.0.join(folder), PSO)).unwrap(),
            [header(blob).as_slice(), blob].concat()
        );
    }
}

#[test]
fn corrupt_or_refused_blob_is_repaired_once_and_other_scope_stays_warm() {
    let scratch = Scratch::new();
    let driver = Driver::default();
    let identity_b = WindowsIdentity { driver: 20, ..A };
    for (identity, blob) in [(A, BLOB_A), (identity_b, BLOB_B)] {
        let store = disk(&scratch.0, identity);
        driver.request(&store, blob, false);
        driver.assert_calls(&[Call::Compiled]);
        await_persistence(&store, blob);
    }

    let a = disk(&scratch.0, A);
    let path = entry(&a);
    let mut broken = fs::read(&path).unwrap();
    broken[HEADER] ^= 1;
    fs::write(&path, broken).unwrap();
    assert!(
        a.on_disk(PSO),
        "prewarm stat still sees a file of the expected size"
    );
    driver.request(&a, BLOB_A, false);
    driver.assert_calls(&[Call::Compiled]); // The failed checksum stopped the driver call.
    await_persistence(&a, BLOB_A);
    drop(a);

    let a = disk(&scratch.0, A);
    driver.request(&a, BLOB_A, false);
    driver.assert_calls(&[Call::Accepted(BLOB_A)]);

    let incompatible = b"intact blob the test driver will reject";
    write(a.entries.as_deref().unwrap(), PSO, incompatible, true);
    driver.request(&a, BLOB_A, false);
    driver.assert_calls(&[Call::Rejected(incompatible), Call::Compiled]);
    await_persistence(&a, BLOB_A);
    drop(a);

    let a = disk(&scratch.0, A);
    let b = disk(&scratch.0, identity_b);
    driver.request(&a, BLOB_A, false);
    driver.request(&b, BLOB_B, false);
    driver.assert_calls(&[Call::Accepted(BLOB_A), Call::Accepted(BLOB_B)]);
}

#[test]
fn wine_preserves_existing_blob_paths_and_reads() {
    let scratch = Scratch::new();
    let driver = Driver::default();
    let build = "0123456789abcdef";
    for (pix, vkd3d, folder) in [
        (false, None, "blobs"),
        (false, Some(build), "blobs-0123456789abcdef"),
        (true, Some(build), "blobs-pix"),
    ] {
        let legacy = scratch.0.join(folder);
        write(&legacy, PSO, BLOB_A, false);
        let store = Store::new(&scratch.0, Scope::Wine { pix, vkd3d });
        assert_eq!(store.entries.as_deref(), Some(legacy.as_path()));
        assert!(driver.request(&store, BLOB_A, true));
        driver.assert_calls(&[]);
        driver.request(&store, BLOB_A, false);
        driver.assert_calls(&[Call::Accepted(BLOB_A)]);
    }
}

#[test]
fn name_with_suffix_matches_concatenated_state() {
    let root = b"serialized-root-signature";
    let vs = b"vs-dxil-payload";
    let ps = b"ps-dxil-payload";
    let state = "graphics-state-description";
    assert_eq!(
        name("graphics", root, &[vs, ps], state),
        name_with_suffix("graphics", root, &[vs, ps], state, "")
    );
    assert_eq!(
        name("graphics", root, &[vs, ps], &format!("{state} quad mask")),
        name_with_suffix("graphics", root, &[vs, ps], state, " quad mask")
    );
}

#[test]
fn sharded_store_persists_many_entries_in_parallel_and_reopens_warm() {
    let scratch = Scratch::new();
    let store = disk(&scratch.0, A);
    let keys: Vec<String> = (0u32..64)
        .map(|i| name("graphics", b"root", &[&i.to_le_bytes()], "state"))
        .collect();
    for (i, key) in keys.iter().enumerate() {
        let payload = format!("compiled-blob-payload-{i:04}").into_bytes();
        assert!(!store.on_disk(key));
        let (res, skipped) = unless_on_disk(true, || {
            pipeline_in(
                Some(&store),
                key,
                "graphics",
                |cached| {
                    assert!(cached.is_none());
                    Ok(Arc::<[u8]>::from(payload.as_slice()))
                },
                |pso| Ok(pso.clone()),
            )
        });
        assert!(!skipped);
        assert_eq!(&*res.unwrap(), payload.as_slice());
        assert!(store.on_disk(key));
    }
    flush_queue(Duration::from_secs(5));
    assert_eq!(COUNTS.queue.load(Relaxed), 0);
    drop(store);

    let reopened = disk(&scratch.0, A);
    for (i, key) in keys.iter().enumerate() {
        let expected = format!("compiled-blob-payload-{i:04}").into_bytes();
        assert!(reopened.on_disk(key), "reopened shard index must see {key}");
        let (res, skipped) = unless_on_disk(true, || {
            pipeline_in(
                Some(&reopened),
                key,
                "graphics",
                |_| -> windows::core::Result<Arc<[u8]>> {
                    panic!("warm graphics pipeline should be skipped")
                },
                |pso| Ok(pso.clone()),
            )
        });
        assert!(skipped);
        assert_eq!(res.unwrap_err().code(), E_ABORT);

        let loaded = pipeline_in(
            Some(&reopened),
            key,
            "graphics",
            |cached| {
                let bytes = cached.expect("disk blob must be passed to driver");
                assert_eq!(bytes, expected.as_slice());
                Ok(Arc::<[u8]>::from(bytes))
            },
            |pso| Ok(pso.clone()),
        )
        .unwrap();
        assert_eq!(&*loaded, expected.as_slice());
    }
}

/// The migration tool (`vigilante shaders migrate`) reads loose blob files with `unframe_blob`: it must take exactly
/// what the writer's `header` frames, and nothing cut or altered.
#[test]
fn unframe_blob_reads_what_the_writer_frames() {
    let blob = b"a driver blob, long enough to have a body".to_vec();
    let mut file = header(&blob).to_vec();
    file.extend_from_slice(&blob);
    assert_eq!(unframe_blob(&file), Some(&blob[..]));
    assert_eq!(unframe_blob(&file[..file.len() - 1]), None, "a cut file");
    let mut altered = file.clone();
    altered[HEADER + 3] ^= 0x40;
    assert_eq!(unframe_blob(&altered), None, "a changed byte");
    assert_eq!(unframe_blob(&file[..HEADER]), None, "a header alone");
    assert_eq!(unframe_blob(&[]), None);
}


#[test]
fn archive_keys_come_from_the_32_hex_name_only() {
    assert_eq!(archive_key(PSO), Some([0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef]));
    assert_eq!(archive_key("0123"), None);
    assert_eq!(archive_key("zz23456789abcdef0123456789abcdef"), None);
}

#[test]
fn the_packed_cache_serves_what_a_pipeline_stored_and_no_loose_file_is_made() {
    let scratch = Scratch::new();
    let open = |dir: &Path| Store {
        entries: None,
        shards: None,
        pending: Arc::default(),
        archive: Some(vg_pipeline::archive::Archive::open(dir, "scope", "9.9.9").unwrap()),
    };
    {
        let store = open(&scratch.0);
        assert!(!store.on_disk(PSO));
        let made = pipeline_in(
            Some(&store),
            PSO,
            "graphics",
            |cached| {
                assert!(cached.is_none());
                Ok(Arc::<[u8]>::from(BLOB_A))
            },
            |pso| Ok(pso.clone()),
        )
        .unwrap();
        assert_eq!(&*made, BLOB_A);
        // Readable at once, before the writer has it on disk.
        assert!(store.on_disk(PSO));
        store.archive.as_ref().unwrap().flush(Duration::from_secs(10));
    }
    let store = open(&scratch.0);
    assert!(store.on_disk(PSO));
    let loaded = pipeline_in(
        Some(&store),
        PSO,
        "graphics",
        |cached| {
            assert_eq!(cached, Some(BLOB_A), "the stored blob is handed back");
            Ok(Arc::<[u8]>::from(cached.unwrap()))
        },
        |pso| Ok(pso.clone()),
    )
    .unwrap();
    assert_eq!(&*loaded, BLOB_A);
    let names: Vec<_> = fs::read_dir(&scratch.0).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert!(names.iter().all(|n| n.starts_with("scope.")), "only the archive's files: {names:?}");
}

#[test]
fn the_early_scan_lists_the_same_files_a_lookup_would_find() {
    let scratch = Scratch::new();
    let dir = scratch.0.join("folder");
    for (shard, name) in [("0a", "aaaa.bin"), ("0a", "bbbb.bin"), ("ff", "cccc.bin")] {
        fs::create_dir_all(dir.join(shard)).unwrap();
        fs::write(dir.join(shard).join(name), vec![7u8; HEADER + 8]).unwrap();
    }
    // A temporary file is not an entry, and a file too short for a header is listed but not valid.
    fs::write(dir.join("0a").join("dddd.tmp"), vec![7u8; HEADER + 8]).unwrap();
    fs::write(dir.join("ff").join("eeee.bin"), b"x").unwrap();
    let shards = Shards::new(dir);
    assert_eq!(shards.scan_all(), 4);
    assert_eq!(shards.contains_valid("0aaaaa.bin"), Some(true));
    assert_eq!(shards.contains_valid("ffeeee.bin"), Some(false));
    assert_eq!(shards.contains_any("ffeeee.bin"), Some(true));
    // Scanning again changes nothing (the shards are made once).
    assert_eq!(shards.scan_all(), 4);
}

#[test]
fn the_early_scan_is_off_without_its_switch() {
    if std::env::var_os("VIGILANTE_BLOB_EARLY_SCAN").is_none() {
        assert!(!crate::ports::blob_early_scan());
    }
}
