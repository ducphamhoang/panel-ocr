//! Task SD-2 (shared detect, Fable ruling D1-D4 + grafts G1/G2, 2026-12-13; ratification
//! pending) -- `pc-cli` wires SD-1's detect store into `clean` and `ocr`.
//!
//! Requirements traced here (SD-2 brief, "Scope" items 1-6 and "Known hazards" 1-3):
//! - R1 store location/lifetime: `{cache_root}/detect-store`, not inside the per-run images
//!   directory, so `clean`'s end-of-run cleanup never removes it.
//! - R2 wrap the detector in `clean` (and `ocr`, see `sd2_store_wiring_inprocess.rs`) for managed
//!   onnx, a model-file override and `replay:DIR`; never for `mock`, never in Memory mode.
//! - R3 identities (G2): managed onnx = the pinned `COMIC_TEXT_DETECTOR.sha256` with no file read;
//!   override = sha256 of the file; replay = sha256 over the sorted names and bytes of the
//!   directory (with the input stem folded in, hazard 3); the key config from the FINAL profile.
//! - R5 `cache clear` and `cache clear --images` remove the store; `--models` keeps it;
//!   `cache show` already counts it.
//!
//! Binary-level tests run the real `panel-ocr` (cookbook rule 12) and count the FULL log prefixes
//! `detect store: hit ` / `detect store: miss ` in the PROCESS stderr at `-v`, because a
//! thread-scoped subscriber cannot see the rayon workers (hazard 4). Hermetic: every discovery
//! variable points into the test's own directory and the cache root is passed explicitly.
//!
//! FROZEN once committed.
//!
//! **Amended 2026-12-14 (maintainer decision "mỗi lần mở app, app kiểm tra model, nếu chưa có thì
//! tải"; brief `router-required-autodownload_v01`):** an ONNX `clean` now starts by verifying the
//! required models and downloading the missing ones, so the two onnx-tier tests that run
//! `--detector onnx` with no model on disk would reach the real network instead of the store hit
//! they pin. `panel_ocr` therefore sets `PANEL_OCR_SKIP_MODEL_CHECK=1` (the switch that turns the
//! startup check off; no effect on the mock / replay runs), and
//! `a_managed_onnx_clean_hits_the_store_with_no_detector_model_on_disk` is renamed with the
//! `with_the_model_check_skipped_` prefix, because a default managed-onnx `clean` now downloads
//! the model first. Its doc's pointer `x1_cli.rs:299` (a line number that moved) now names the
//! test. No assertion changed.

use image::{GrayImage, Luma, Rgb, RgbImage};
use pc_cli::args::DetectorSpec;
use pc_cli::detect_store::{
    detector_identity, replay_dir_sha256, router_identity, router_store_enabled, store_for,
    DetectorIdentity, StoreSource,
};
use pc_core::device::Device;
use pc_core::Rect;
use pc_pipeline::Checkpointing;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// `pc_models::COMIC_TEXT_DETECTOR.sha256`, typed out (not read from the crate under test), so a
/// drift of either the registry or the identity turns this red.
const MANAGED_DETECTOR_SHA256: &str =
    "1a86ace74961413cbd650002e7bb4dcec4980ffa21b2f19b86933372071d718f";
/// `pc_models::BALLOON_TEXT_ROUTER.sha256`, typed out (the same literal `br5_router_cli.rs` pins).
const ROUTER_SHA256: &str = "065744e91c0594ad8663aa8b870ce3fb27222942eded5a3cc388ce23421bd195";
/// `printf 'sd2 toy detector model\n' | sha256sum` (an independent oracle, run by hand).
const TOY_MODEL_BYTES: &[u8] = b"sd2 toy detector model\n";
const TOY_MODEL_SHA256: &str = "88b27fe324cecee77c2c15b2860a7403bec32fe73fee01b25a4815ea4b7731d4";
/// The replay-dir digest scheme (sorted '/'-joined relative names; per file: u64-LE name length,
/// name, u64-LE content length, content) over `{a/c.txt: "13", b.txt: "2"}`, computed by an
/// independent Python `hashlib` re-implementation, and the per-input identity
/// `sha256("replay-dir:" + dir + "\nstem:page01")` from the same script.
const TOY_REPLAY_DIR_SHA256: &str =
    "705a0aad9276aaa919e380da4042123da844396197afb9e0137a5304f3d72d3e";
const TOY_REPLAY_PAGE01_SHA256: &str =
    "22507dfa9528dd354ddc6d6a123fcb4b254d6c131c69ed474a2c6d0c2475db67";

const HIT: &str = "detect store: hit ";
const MISS: &str = "detect store: miss ";

fn panel_ocr(dir: &Path, args: &[&OsStr]) -> Output {
    let home = dir.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_panel-ocr"));
    for key in [
        "XDG_CONFIG_HOME",
        "XDG_CACHE_HOME",
        "HOME",
        "APPDATA",
        "LOCALAPPDATA",
    ] {
        command.env(key, &home);
    }
    command
        // Amended 2026-12-14 (module comment): never the startup download.
        .env("PANEL_OCR_SKIP_MODEL_CHECK", "1")
        .env_remove("RUST_LOG")
        .args(args)
        .output()
        .expect("run panel-ocr")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn count(output: &Output, prefix: &str) -> usize {
    stderr(output).matches(prefix).count()
}

/// A 64 x 64 white page with one dark square, saved as `{dir}/{name}`. 64 <= every target height
/// used here, so the base image the detector receives IS this page (no resize), and the replay
/// mask below has its size (hazard 2: a mask of another size is never stored).
fn write_page(dir: &Path, name: &str) -> PathBuf {
    let mut image = RgbImage::from_pixel(64, 64, Rgb([255, 255, 255]));
    for y in 16..32 {
        for x in 16..32 {
            image.put_pixel(x, y, Rgb([20, 20, 20]));
        }
    }
    let page = dir.join(name);
    image.save(&page).unwrap();
    page
}

/// A replay fixture for `stem` in `replay`: a 64 x 64 mask white under the square, and `blocks`.
fn write_replay(replay: &Path, stem: &str, blocks: &[Rect]) {
    let mut mask = GrayImage::new(64, 64);
    for y in 16..32 {
        for x in 16..32 {
            mask.put_pixel(x, y, Luma([255]));
        }
    }
    let blocks: Vec<pc_detect::RawBlock> = blocks
        .iter()
        .map(|rect| pc_detect::RawBlock {
            rect: *rect,
            class_index: 0,
            confidence: 0.9,
        })
        .collect();
    pc_detect::write_replay_fixture(replay, stem, &mask, &blocks);
}

const BLOCK: Rect = Rect {
    x1: 14,
    y1: 14,
    x2: 34,
    y2: 34,
};
/// A second block, so a fixture with `[BLOCK, OTHER]` reports 2 detected blocks where `[BLOCK]`
/// reports 1 (a fixture with NO block would make the page `SKIPPED`, with no `detect` row).
const OTHER: Rect = Rect {
    x1: 40,
    y1: 40,
    x2: 60,
    y2: 60,
};

/// OCR and inpainting off (no model needed), plus `extra` TOML appended.
fn write_profile(dir: &Path, name: &str, extra: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(
        &path,
        format!("[preprocessor]\nocr_enabled = false\n\n[inpainter]\ninpainting_enabled = false\n\n{extra}"),
    )
    .unwrap();
    path
}

fn cache_root(dir: &Path) -> PathBuf {
    dir.join("cache")
}

/// `panel-ocr -v clean <pages> --detector <detector> --profile-path <profile> --cache-dir <c>
/// --output-dir <dir>/<out> [extra...]`.
fn clean_with(
    dir: &Path,
    pages: &[&Path],
    detector: &str,
    profile: &Path,
    out: &str,
    extra: &[&str],
) -> Output {
    let cache = cache_root(dir);
    let out = dir.join(out);
    let mut args: Vec<&OsStr> = vec![OsStr::new("-v"), OsStr::new("clean")];
    args.extend(pages.iter().map(|p| p.as_os_str()));
    args.extend([
        OsStr::new("--detector"),
        OsStr::new(detector),
        OsStr::new("--profile-path"),
        profile.as_os_str(),
        OsStr::new("--cache-dir"),
        cache.as_os_str(),
        OsStr::new("--output-dir"),
        out.as_os_str(),
    ]);
    args.extend(extra.iter().map(OsStr::new));
    panel_ocr(dir, &args)
}

fn replay_spec(replay: &Path) -> String {
    format!("replay:{}", replay.display())
}

/// Non-temporary detector entries under `{cache_root}/detect-store/detector/`.
fn detector_entries(dir: &Path) -> Vec<PathBuf> {
    let root = pc_cli::paths::detect_store_dir(&cache_root(dir)).join("detector");
    let Ok(entries) = std::fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir() && !p.file_name().unwrap().to_string_lossy().starts_with('.'))
        .collect();
    found.sort();
    found
}

fn read(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

// ------------------------------------------------------------------------------ R1 location

#[test]
// R1. The store root is literally `{cache_root}/detect-store`, outside `images/` (deleted at the
// end of every `clean`) and outside `models/`. Red if the store is moved under either.
fn the_store_dir_is_cache_root_detect_store_outside_images_and_models() {
    let root = Path::new("/some/cache");
    let store = pc_cli::paths::detect_store_dir(root);
    assert_eq!(store, PathBuf::from("/some/cache/detect-store"));
    assert!(!store.starts_with(pc_cli::paths::image_cache_dir(root)));
    assert!(!store.starts_with(pc_cli::paths::models_dir(root)));
}

#[test]
// R1 + R2 (case a), at the binary. A plain `clean` (no `--keep-cache`) deletes `{root}/images`
// as before and leaves exactly ONE detector entry in the store, holding the three SD-1 files.
// Red if `clean` does not wrap the provider (no entry), or the store lives under `images/`
// (deleted by the cleanup).
fn a_plain_clean_deletes_the_per_run_cache_and_keeps_one_store_entry() {
    let dir = tempfile::tempdir().unwrap();
    let page = write_page(dir.path(), "page01.png");
    let replay = dir.path().join("replay");
    write_replay(&replay, "page01", &[BLOCK]);
    let profile = write_profile(dir.path(), "p.toml", "");

    let output = clean_with(
        dir.path(),
        &[&page],
        &replay_spec(&replay),
        &profile,
        "out",
        &[],
    );

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(
        !pc_cli::paths::image_cache_dir(&cache_root(dir.path())).exists(),
        "the per-run cache must still be deleted"
    );
    let entries = detector_entries(dir.path());
    assert_eq!(entries.len(), 1, "{entries:?}\n{}", stderr(&output));
    for file in ["entry.json", "blocks.json", "mask.png"] {
        assert!(entries[0].join(file).is_file(), "{file} in {entries:?}");
    }
}

// ------------------------------------------------------------------------ R2 hit / miss

#[test]
// R2 (case b) + "same per-run outputs as a store-less run". Run 1 logs exactly one
// `detect store: miss ` and no hit; run 2 exactly one `detect store: hit ` and no miss; both
// export `page01_clean.png` and `page01_mask.png` byte-identical to a `--no-cache` run (Memory
// mode: never wrapped, so it is the store-less reference). Red if `clean` is not wrapped (no
// line at all), a hit serves different data, or the hit run detects again.
fn a_second_clean_of_the_same_page_hits_and_exports_what_a_store_less_run_exports() {
    let dir = tempfile::tempdir().unwrap();
    let page = write_page(dir.path(), "page01.png");
    let replay = dir.path().join("replay");
    write_replay(&replay, "page01", &[BLOCK]);
    let profile = write_profile(dir.path(), "p.toml", "");
    let spec = replay_spec(&replay);

    let first = clean_with(dir.path(), &[&page], &spec, &profile, "out1", &[]);
    let second = clean_with(dir.path(), &[&page], &spec, &profile, "out2", &[]);
    let reference = clean_with(
        dir.path(),
        &[&page],
        &spec,
        &profile,
        "ref",
        &["--no-cache"],
    );

    for output in [&first, &second, &reference] {
        assert_eq!(output.status.code(), Some(0), "{}", stderr(output));
    }
    assert_eq!(
        (count(&first, MISS), count(&first, HIT)),
        (1, 0),
        "{}",
        stderr(&first)
    );
    assert_eq!(
        (count(&second, HIT), count(&second, MISS)),
        (1, 0),
        "{}",
        stderr(&second)
    );
    assert_eq!(
        (count(&reference, HIT), count(&reference, MISS)),
        (0, 0),
        "a --no-cache run is never wrapped: {}",
        stderr(&reference)
    );
    for file in ["page01_clean.png", "page01_mask.png"] {
        let reference_bytes = read(&dir.path().join("ref").join(file));
        assert_eq!(
            read(&dir.path().join("out1").join(file)),
            reference_bytes,
            "{file}"
        );
        assert_eq!(
            read(&dir.path().join("out2").join(file)),
            reference_bytes,
            "{file}"
        );
    }
    // Anti-vacuity: the page really had a block to clean (a store that served "no blocks"
    // would export the untouched page and could still compare equal to nothing).
    assert!(
        stdout(&second).contains(&format!("detect\t{}\t1\t1", page.display())),
        "{}",
        stdout(&second)
    );
}

#[test]
// R3 (case d): the replay identity follows the fixture CONTENT. After the fixture gains a second
// block, the next run misses, detects 2 blocks, and a second entry appears. Red if the
// replay identity ignores the fixture bytes (the stale block would be served as a hit).
fn an_edited_replay_fixture_is_a_different_detector_and_misses() {
    let dir = tempfile::tempdir().unwrap();
    let page = write_page(dir.path(), "page01.png");
    let replay = dir.path().join("replay");
    write_replay(&replay, "page01", &[BLOCK]);
    let profile = write_profile(dir.path(), "p.toml", "");
    let spec = replay_spec(&replay);

    let first = clean_with(dir.path(), &[&page], &spec, &profile, "out1", &[]);
    write_replay(&replay, "page01", &[BLOCK, OTHER]);
    let second = clean_with(dir.path(), &[&page], &spec, &profile, "out2", &[]);

    assert_eq!(first.status.code(), Some(0), "{}", stderr(&first));
    assert_eq!(second.status.code(), Some(0), "{}", stderr(&second));
    assert_eq!(
        (count(&second, MISS), count(&second, HIT)),
        (1, 0),
        "{}",
        stderr(&second)
    );
    assert!(
        stdout(&second).contains(&format!("detect\t{}\t2\t", page.display())),
        "the edited fixture (2 blocks) must be what run 2 detected: {}",
        stdout(&second)
    );
    assert_eq!(detector_entries(dir.path()).len(), 2);
}

#[test]
// Hazard 1 / R3: the key config comes from the run's profile. A profile with other target
// heights (that still leave a 64 px page unresized, so the base and the replay mask are
// unchanged) misses; the original profile then still hits its own entry. Red if the key ignores
// the run's `[general]` target heights (run 2 would hit).
fn a_profile_with_other_target_heights_misses_and_the_first_profile_still_hits() {
    let dir = tempfile::tempdir().unwrap();
    let page = write_page(dir.path(), "page01.png");
    let replay = dir.path().join("replay");
    write_replay(&replay, "page01", &[BLOCK]);
    let spec = replay_spec(&replay);
    let a = write_profile(dir.path(), "a.toml", "");
    let b = write_profile(
        dir.path(),
        "b.toml",
        "[general]\ninput_height_lower_target = 999\ninput_height_upper_target = 4001\n",
    );

    let run_a = clean_with(dir.path(), &[&page], &spec, &a, "out1", &[]);
    let run_b = clean_with(dir.path(), &[&page], &spec, &b, "out2", &[]);
    let run_a_again = clean_with(dir.path(), &[&page], &spec, &a, "out3", &[]);

    for output in [&run_a, &run_b, &run_a_again] {
        assert_eq!(output.status.code(), Some(0), "{}", stderr(output));
    }
    assert_eq!(
        (count(&run_a, MISS), count(&run_a, HIT)),
        (1, 0),
        "{}",
        stderr(&run_a)
    );
    assert_eq!(
        (count(&run_b, MISS), count(&run_b, HIT)),
        (1, 0),
        "{}",
        stderr(&run_b)
    );
    assert_eq!(
        (count(&run_a_again, HIT), count(&run_a_again, MISS)),
        (1, 0),
        "{}",
        stderr(&run_a_again)
    );
    assert_eq!(detector_entries(dir.path()).len(), 2);
}

#[test]
// Hazard 3: replay output depends on the input STEM, the key on the input BYTES. Two pages with
// identical bytes but different stems (`a.png`: one block, `b.png`: two) must never share an
// entry. Run `a`, then `b`: `b` misses and reports its own 2 blocks. Red if the replay identity
// does not distinguish stems (`b` would hit `a`'s entry and report 1 block).
fn two_inputs_with_identical_bytes_and_different_stems_do_not_share_an_entry() {
    let dir = tempfile::tempdir().unwrap();
    let a = write_page(dir.path(), "a.png");
    let b = write_page(dir.path(), "b.png");
    assert_eq!(read(&a), read(&b), "premise: identical input bytes");
    let replay = dir.path().join("replay");
    write_replay(&replay, "a", &[BLOCK]);
    write_replay(&replay, "b", &[BLOCK, OTHER]);
    let profile = write_profile(dir.path(), "p.toml", "");
    let spec = replay_spec(&replay);

    let run_a = clean_with(dir.path(), &[&a], &spec, &profile, "out1", &[]);
    let run_b = clean_with(dir.path(), &[&b], &spec, &profile, "out2", &[]);

    assert_eq!(run_a.status.code(), Some(0), "{}", stderr(&run_a));
    assert_eq!(run_b.status.code(), Some(0), "{}", stderr(&run_b));
    assert!(
        stdout(&run_a).contains(&format!("detect\t{}\t1\t1", a.display())),
        "{}",
        stdout(&run_a)
    );
    assert_eq!(
        (count(&run_b, MISS), count(&run_b, HIT)),
        (1, 0),
        "{}",
        stderr(&run_b)
    );
    assert!(
        stdout(&run_b).contains(&format!("detect\t{}\t2\t", b.display())),
        "`b` must be detected with its own fixture: {}",
        stdout(&run_b)
    );
    assert_eq!(detector_entries(dir.path()).len(), 2);
}

// ------------------------------------------------------------------- R2 never wrapped

#[test]
// R2 (case g) at the binary: a single-page `--no-cache` run (Memory mode) and a `mock` run never
// touch the store: no `detect store:` line, no `detect-store/` directory. Red if either is
// wrapped. (Multi-page `--no-cache`, which runs in Disk mode, is the next test.)
fn a_single_page_no_cache_run_and_a_mock_run_never_create_the_store() {
    let dir = tempfile::tempdir().unwrap();
    let page = write_page(dir.path(), "page01.png");
    let replay = dir.path().join("replay");
    write_replay(&replay, "page01", &[BLOCK]);
    let profile = write_profile(dir.path(), "p.toml", "");

    let memory = clean_with(
        dir.path(),
        &[&page],
        &replay_spec(&replay),
        &profile,
        "out1",
        &["--no-cache"],
    );
    let mock = clean_with(dir.path(), &[&page], "mock", &profile, "out2", &[]);

    for output in [&memory, &mock] {
        assert_eq!(output.status.code(), Some(0), "{}", stderr(output));
        assert!(
            !stderr(output).contains("detect store:"),
            "{}",
            stderr(output)
        );
    }
    assert!(!pc_cli::paths::detect_store_dir(&cache_root(dir.path())).exists());
}

#[test]
// R2 (case g), review F1: `--no-cache` is "never touch the cache" (`args.rs`), but with more than
// one page `select_checkpointing` gives Disk mode, not Memory. A two-page `--no-cache` replay run
// must still log no `detect store:` line and leave no `detect-store/` directory. Red if the wrap
// decision looks only at the checkpointing mode (it would log two misses and publish two entries).
fn a_multi_page_no_cache_run_never_creates_the_store() {
    let dir = tempfile::tempdir().unwrap();
    let p1 = write_page(dir.path(), "page01.png");
    let p2 = write_page(dir.path(), "page02.png");
    let replay = dir.path().join("replay");
    write_replay(&replay, "page01", &[BLOCK]);
    write_replay(&replay, "page02", &[BLOCK]);
    let profile = write_profile(dir.path(), "p.toml", "");

    let output = clean_with(
        dir.path(),
        &[&p1, &p2],
        &replay_spec(&replay),
        &profile,
        "out",
        &["--no-cache"],
    );

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(
        stdout(&output).contains("2 completed"),
        "premise: both pages ran: {}",
        stdout(&output)
    );
    assert!(
        !stderr(&output).contains("detect store:"),
        "{}",
        stderr(&output)
    );
    assert!(!pc_cli::paths::detect_store_dir(&cache_root(dir.path())).exists());
}

#[test]
// R2 (case g), pure: the wrap decision. onnx (managed), onnx + override, replay -> wrapped with
// the right identity source; mock -> never; Memory checkpointing -> never, and the `--no-cache`
// FLAG -> never even in Disk mode (review F1), for every backend, detector and router alike.
// Replay ignores a model override (the replay backend never reads one). Red if mock, Memory or
// `--no-cache` is wrapped, or a backend gets another's identity source.
fn store_for_wraps_onnx_override_and_replay_and_never_mock_memory_or_no_cache() {
    let model = Path::new("/m/model.onnx");
    let replay = PathBuf::from("/r");
    let disk = Checkpointing::Disk;
    assert_eq!(
        store_for(&DetectorSpec::Onnx, None, disk, false),
        Some(StoreSource::ManagedOnnx)
    );
    assert_eq!(
        store_for(&DetectorSpec::Onnx, Some(model), disk, false),
        Some(StoreSource::ModelFile(model.to_path_buf()))
    );
    assert_eq!(
        store_for(
            &DetectorSpec::Replay(replay.clone()),
            Some(model),
            disk,
            false
        ),
        Some(StoreSource::ReplayDir(replay.clone()))
    );
    assert_eq!(store_for(&DetectorSpec::Mock, None, disk, false), None);
    for spec in [
        DetectorSpec::Onnx,
        DetectorSpec::Mock,
        DetectorSpec::Replay(replay.clone()),
    ] {
        for no_cache in [false, true] {
            assert_eq!(
                store_for(&spec, None, Checkpointing::Memory, no_cache),
                None,
                "{spec:?}"
            );
            assert_eq!(
                store_for(&spec, Some(model), Checkpointing::Memory, no_cache),
                None,
                "{spec:?}"
            );
        }
        assert_eq!(
            store_for(&spec, None, disk, true),
            None,
            "--no-cache in Disk mode: {spec:?}"
        );
        assert_eq!(
            store_for(&spec, Some(model), disk, true),
            None,
            "--no-cache in Disk mode: {spec:?}"
        );
    }
    assert!(router_store_enabled(Checkpointing::Disk, false));
    assert!(!router_store_enabled(Checkpointing::Disk, true));
    assert!(!router_store_enabled(Checkpointing::Memory, false));
    assert!(!router_store_enabled(Checkpointing::Memory, true));
}

// --------------------------------------------------------------------------- R3 identities

#[test]
// R3 / G2 (case e), pure. Managed onnx = the pinned detector digest, needing no file (the source
// carries no path at all; the binary-level proof is the onnx-tier test below); override = the
// sha256 of the file's bytes; replay = a per-input identity over the directory digest and the
// stem. All literals come from independent oracles. Red if any backend's identity is computed
// from something else, or two backends collide.
fn detector_identities_are_the_g2_digests_per_backend() {
    let dir = tempfile::tempdir().unwrap();
    let model = dir.path().join("toy.onnx");
    std::fs::write(&model, TOY_MODEL_BYTES).unwrap();
    let replay = dir.path().join("replay");
    std::fs::create_dir_all(replay.join("a")).unwrap();
    std::fs::write(replay.join("a").join("c.txt"), b"13").unwrap();
    std::fs::write(replay.join("b.txt"), b"2").unwrap();
    let page = Path::new("/elsewhere/page01.png");

    let managed = detector_identity(&StoreSource::ManagedOnnx, Device::Cpu).unwrap();
    let managed = managed.for_input(page).expect("an input with a stem");
    assert_eq!(managed.model_sha256, MANAGED_DETECTOR_SHA256);
    assert_eq!(managed.device, "cpu");
    let cuda = detector_identity(&StoreSource::ManagedOnnx, Device::Cuda).unwrap();
    assert_eq!(cuda.for_input(page).unwrap().device, "cuda");

    let file = detector_identity(&StoreSource::ModelFile(model.clone()), Device::Cpu).unwrap();
    assert_eq!(file.for_input(page).unwrap().model_sha256, TOY_MODEL_SHA256);

    assert_eq!(replay_dir_sha256(&replay).unwrap(), TOY_REPLAY_DIR_SHA256);
    let replayed = detector_identity(&StoreSource::ReplayDir(replay.clone()), Device::Cpu).unwrap();
    assert_eq!(
        replayed,
        DetectorIdentity::Replay {
            dir_sha256: TOY_REPLAY_DIR_SHA256.to_string(),
            device: "cpu".to_string()
        }
    );
    let replayed_page01 = replayed.for_input(page).unwrap();
    assert_eq!(replayed_page01.model_sha256, TOY_REPLAY_PAGE01_SHA256);
    assert_eq!(replayed_page01.device, "cpu");
    assert_ne!(
        replayed
            .for_input(Path::new("/elsewhere/page02.png"))
            .unwrap(),
        replayed_page01,
        "hazard 3: another stem is another identity"
    );
}

#[test]
// R3 / G2 (case e): identities FOLLOW backend content. One byte more in the override file or in
// any replay file changes the identity; an unchanged directory gives the same digest twice; a
// missing override file or replay directory is an error (the caller then runs unwrapped and the
// inner provider gives its own refusal). Red if an identity is a path, a name or a constant.
fn detector_identities_follow_the_backend_content() {
    let dir = tempfile::tempdir().unwrap();
    let model = dir.path().join("toy.onnx");
    std::fs::write(&model, TOY_MODEL_BYTES).unwrap();
    let replay = dir.path().join("replay");
    write_replay(&replay, "page01", &[BLOCK]);
    let page = Path::new("page01.png");
    let id = |source: &StoreSource| {
        detector_identity(source, Device::Cpu)
            .unwrap()
            .for_input(page)
            .unwrap()
    };
    let file_source = StoreSource::ModelFile(model.clone());
    let replay_source = StoreSource::ReplayDir(replay.clone());

    let file_before = id(&file_source);
    let replay_before = id(&replay_source);
    assert_eq!(
        id(&replay_source),
        replay_before,
        "stable when nothing changed"
    );
    assert_ne!(file_before, replay_before);
    assert_ne!(file_before, id(&StoreSource::ManagedOnnx));
    assert_ne!(replay_before, id(&StoreSource::ManagedOnnx));

    std::fs::write(&model, [TOY_MODEL_BYTES, b"x"].concat()).unwrap();
    assert_ne!(id(&file_source), file_before);
    write_replay(&replay, "page01", &[Rect::new(14, 14, 34, 35)]);
    assert_ne!(id(&replay_source), replay_before);

    assert!(detector_identity(
        &StoreSource::ModelFile(dir.path().join("absent.onnx")),
        Device::Cpu
    )
    .is_err());
    assert!(detector_identity(
        &StoreSource::ReplayDir(dir.path().join("absent")),
        Device::Cpu
    )
    .is_err());
}

#[test]
// R4: the router identity is the injected router file's pinned digest (no file read) and the
// device. Red if it is another digest or ignores the device.
fn the_router_identity_is_the_pinned_router_digest_and_the_device() {
    let id = router_identity(&pc_cli::router::BALLOON_ROUTER_MODEL, Device::Cpu);
    assert_eq!(id.model_sha256, ROUTER_SHA256);
    assert_eq!(id.device, "cpu");
    let toy = pc_cli::router::RouterModelFile {
        name: "toy",
        file_name: "toy.onnx",
        sha256: TOY_MODEL_SHA256,
    };
    let id = router_identity(&toy, Device::Cuda);
    assert_eq!(id.model_sha256, TOY_MODEL_SHA256);
    assert_eq!(id.device, "cuda");
}

// --------------------------------------------------------------------------- R5 cache clear

#[test]
// R5 (case f): plain `cache clear` empties images, models and the store; `--images` empties
// images and the store and keeps models; `--models` empties models and keeps images and the
// store. Red if the store is left out of the default or `--images` clear, or `--models` takes
// it, or `--images` takes models.
fn cache_clear_and_clear_images_remove_the_store_and_clear_models_keeps_it() {
    let dir = tempfile::tempdir().unwrap();
    let root = cache_root(dir.path());
    let subs = ["images", "models", "detect-store"];
    let seed = || {
        for sub in subs {
            std::fs::create_dir_all(root.join(sub).join("x")).unwrap();
            std::fs::write(root.join(sub).join("x").join("f"), b"1").unwrap();
        }
    };
    let non_empty = |sub: &str| {
        std::fs::read_dir(root.join(sub))
            .map(|mut e| e.next().is_some())
            .unwrap_or(false)
    };
    let state = || (non_empty(subs[0]), non_empty(subs[1]), non_empty(subs[2]));
    let clear = |extra: &[&str]| {
        let mut args: Vec<&OsStr> = vec![
            OsStr::new("cache"),
            OsStr::new("clear"),
            OsStr::new("--cache-dir"),
            root.as_os_str(),
        ];
        args.extend(extra.iter().map(OsStr::new));
        let output = panel_ocr(dir.path(), &args);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    };

    seed();
    assert_eq!(state(), (true, true, true), "premise: seeded");
    clear(&[]);
    assert_eq!(state(), (false, false, false), "plain clear");
    seed();
    clear(&["--images"]);
    assert_eq!(state(), (false, true, false), "--images");
    seed();
    clear(&["--models"]);
    assert_eq!(state(), (true, false, true), "--models");
}

#[test]
// R5: `cache show` already sums the whole root, so the store's bytes are counted (verified, not
// changed). 7 bytes in the store + 5 in images = 12. Red if `show` stops at known categories.
fn cache_show_counts_the_store() {
    let dir = tempfile::tempdir().unwrap();
    let root = cache_root(dir.path());
    let store = pc_cli::paths::detect_store_dir(&root)
        .join("detector")
        .join("k");
    std::fs::create_dir_all(&store).unwrap();
    std::fs::write(store.join("entry.json"), b"1234567").unwrap();
    std::fs::create_dir_all(root.join("images")).unwrap();
    std::fs::write(root.join("images").join("f"), b"12345").unwrap();

    let output = panel_ocr(
        dir.path(),
        &[
            OsStr::new("cache"),
            OsStr::new("show"),
            OsStr::new("--cache-dir"),
            root.as_os_str(),
        ],
    );

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stdout(&output), format!("{}\t12 bytes\n", root.display()));
}

#[test]
// R3, review F3: the device reaches the key through `wrap_detector`, from the profile it is given.
// One page, one store: a `cpu` profile misses (inner detector call 1) and publishes; a `cuda`
// profile must miss again (call 2, a second entry); the `cpu` profile then hits (still 2 calls).
// No GPU is involved: the inner detector is a mock and only the key differs. Red if
// `wrap_detector` ignores the profile's device (the `cuda` run would hit the `cpu` entry).
fn the_profile_device_is_part_of_the_detector_key() {
    use pc_pipeline::{DetectorProvider, SharedDetector};
    use std::sync::Arc;

    let dir = tempfile::tempdir().unwrap();
    let page = write_page(dir.path(), "page01.png");
    let base = image::open(&page).unwrap().to_rgb8();
    let mock = Arc::new(pc_detect::MockDetector::new());
    let inner = SharedDetector::new(mock.clone());
    let detect_with = |device: Device| {
        let mut profile = pc_config::Profile::default();
        profile.general.device = device;
        let wrapped = pc_cli::detect_store::wrap_detector(
            &inner,
            Some(StoreSource::ManagedOnnx),
            &cache_root(dir.path()),
            &profile,
        )
        .expect("managed onnx is wrapped");
        wrapped.detector_for(&page).unwrap().detect(&base).unwrap();
        mock.calls()
    };

    assert_eq!(detect_with(Device::Cpu), 1, "cpu: miss");
    assert_eq!(detect_with(Device::Cuda), 2, "cuda: another key, miss");
    assert_eq!(detect_with(Device::Cpu), 2, "cpu again: hit");
    assert_eq!(detector_entries(dir.path()).len(), 2);
}

// ------------------------------------------------------------- R3 managed onnx, no file read

/// G2 + `x1_cli.rs`'s `with_the_model_check_skipped_a_resumed_run_needs_no_model_when_detection_is_skipped` property: a managed-onnx `clean` whose page is in the store runs with NO
/// detector model anywhere. The entry is seeded through SD-1's own wrapper under the identity G2
/// pins (the typed-out digest, device `cpu`) and the key config of the profile the binary loads.
/// The run then exits 0 and logs one hit and no miss. Red if the managed identity is not the
/// pinned digest (miss -> the model is resolved -> refused, exit 1), or if wrapping reads the
/// model file (it does not exist).
#[cfg(feature = "onnx")]
#[test]
fn with_the_model_check_skipped_a_managed_onnx_clean_hits_the_store_with_no_detector_model_on_disk()
{
    use pc_pipeline::detect_store::{
        DetectKeyConfig, DetectStore, ModelIdentity, StoreBackedProvider,
    };
    use pc_pipeline::{DetectorProvider, SharedDetector};
    use std::sync::Arc;

    let dir = tempfile::tempdir().unwrap();
    let page = write_page(dir.path(), "page01.png");
    let profile = write_profile(dir.path(), "p.toml", "");
    let root = cache_root(dir.path());
    let model = pc_cli::paths::models_dir(&root).join("comictextdetector.pt.onnx");
    assert!(!model.exists(), "premise: no detector model");

    let loaded =
        pc_cli::setup::load_profile(None, Some(&profile), &pc_config::Config::default()).unwrap();
    let inner = SharedDetector::new(Arc::new(pc_detect::MockDetector::new()));
    let seeding = StoreBackedProvider::new(
        &inner,
        DetectStore::new(pc_cli::paths::detect_store_dir(&root)),
        ModelIdentity {
            model_sha256: MANAGED_DETECTOR_SHA256.to_string(),
            device: "cpu".to_string(),
        },
        DetectKeyConfig::from_profile(&loaded),
    );
    let base = image::open(&page).unwrap().to_rgb8();
    seeding.detector_for(&page).unwrap().detect(&base).unwrap();
    assert_eq!(detector_entries(dir.path()).len(), 1, "premise: seeded");

    let output = clean_with(dir.path(), &[&page], "onnx", &profile, "out", &[]);

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(
        (count(&output, HIT), count(&output, MISS)),
        (1, 0),
        "{}",
        stderr(&output)
    );
    assert!(!model.exists());
}

/// Review F2: the profile's `[text_detector] model_path` reaches `clean`'s identity. The profile
/// names a toy file (not a model); an entry is seeded under THAT file's sha256 (typed-out
/// literal), not the managed digest. `clean --detector onnx` with that profile then exits 0 with
/// one hit and no miss. The same command over an EMPTY store must fail (the toy file cannot be
/// loaded), so the hit is what made the first run pass. Red if the profile override is dropped on
/// the way to the identity (the run keys under the managed digest, misses, and loads the toy).
#[cfg(feature = "onnx")]
#[test]
fn a_profile_model_path_is_the_clean_identity() {
    use pc_pipeline::detect_store::{
        DetectKeyConfig, DetectStore, ModelIdentity, StoreBackedProvider,
    };
    use pc_pipeline::{DetectorProvider, SharedDetector};
    use std::sync::Arc;

    let dir = tempfile::tempdir().unwrap();
    let page = write_page(dir.path(), "page01.png");
    let toy = dir.path().join("toy.onnx");
    std::fs::write(&toy, TOY_MODEL_BYTES).unwrap();
    let profile = write_profile(
        dir.path(),
        "p.toml",
        &format!(
            "[text_detector]\nmodel_path = {:?}\n",
            toy.display().to_string()
        ),
    );
    let loaded =
        pc_cli::setup::load_profile(None, Some(&profile), &pc_config::Config::default()).unwrap();
    assert_eq!(
        loaded.text_detector.model_path(),
        Some(toy.as_path()),
        "premise"
    );
    assert_ne!(TOY_MODEL_SHA256, MANAGED_DETECTOR_SHA256);

    let inner = SharedDetector::new(Arc::new(pc_detect::MockDetector::new()));
    StoreBackedProvider::new(
        &inner,
        DetectStore::new(pc_cli::paths::detect_store_dir(&cache_root(dir.path()))),
        ModelIdentity {
            model_sha256: TOY_MODEL_SHA256.to_string(),
            device: "cpu".to_string(),
        },
        DetectKeyConfig::from_profile(&loaded),
    )
    .detector_for(&page)
    .unwrap()
    .detect(&image::open(&page).unwrap().to_rgb8())
    .unwrap();

    let hit = clean_with(dir.path(), &[&page], "onnx", &profile, "out", &[]);
    assert_eq!(hit.status.code(), Some(0), "{}", stderr(&hit));
    assert_eq!(
        (count(&hit, HIT), count(&hit, MISS)),
        (1, 0),
        "{}",
        stderr(&hit)
    );

    let empty = dir.path().join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let page_elsewhere = write_page(&empty, "page01.png");
    let miss = clean_with(&empty, &[&page_elsewhere], "onnx", &profile, "out", &[]);
    assert_eq!(
        miss.status.code(),
        Some(1),
        "premise: a miss loads the toy file and fails: {}",
        stderr(&miss)
    );
    assert_eq!(count(&miss, MISS), 1, "{}", stderr(&miss));
}
