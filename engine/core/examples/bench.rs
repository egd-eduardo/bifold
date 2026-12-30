//! Measures the engine on generated data: `cargo run --release --example bench`.
//! Uses a temporary folder and removes it afterwards.
use bifold_core::{archive, criteria::Criteria, job::JobCtl, listing::*, ops, search, tools};
use std::{fs, hint::black_box, path::Path, time::Instant};

fn timed<T>(name: &str, runs: u32, mut f: impl FnMut() -> T) {
    let mut t: Vec<f64> = (0..runs)
        .map(|_| {
            let s = Instant::now();
            black_box(f());
            s.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    t.sort_by(f64::total_cmp);
    println!("| {name} | {:.1} ms |", t[t.len() / 2]);
}

fn main() {
    let n: usize = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(100_000);
    let t = tempfile::tempdir().unwrap();
    let big = t.path().join("many");
    fs::create_dir(&big).unwrap();
    std::thread::scope(|s| {
        for k in 0..8 {
            let big = &big;
            s.spawn(move || (k..n).step_by(8).for_each(|i| fs::write(big.join(format!("file {i}.{}", ["txt", "jpg", "rs", "log"][i % 4])), "needle in a file").unwrap()));
        }
    });
    let blob = t.path().join("blob");
    let mut x = 1u64;
    let data: Vec<u8> = (0..256 << 17).flat_map(|_| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x.to_le_bytes() }).collect();
    fs::write(&blob, &data).unwrap();
    drop(data);

    let open = |p: &Path| Listing::open(Location { path: p.into(), inner: None, found: None }, None).unwrap();
    println!("| Operation ({n} files; 256 MB blob) | Median |\n|---|---|");
    timed("Open and sort folder", 5, || open(&big).len());
    let mut l = open(&big);
    timed("Sort by size", 5, || l.set_sort(SortKey::Size, false));
    timed("Filter `*.jpg`", 5, || l.set_filter(Criteria { pattern: "*.jpg".into(), ..Criteria::default() }, false));
    l.set_filter(Criteria::default(), false).unwrap();
    timed("Read 60 visible rows", 5, || (0..60).map(|i| l.row(n / 2 + i).unwrap().0.name.len()).sum::<usize>());
    let ctl = JobCtl::silent();
    let q = |text: &str| search::Query { roots: vec![big.clone()], criteria: Criteria { pattern: "*7*".into(), ..Criteria::default() }, text: text.into(), ..Default::default() };
    timed("Search names", 3, || search::search(&ctl, &q("")).unwrap().hits);
    timed("Search content", 3, || search::search(&ctl, &q("needle")).unwrap().hits);
    let dst = t.path().join("dst");
    timed("Copy 256 MB, same volume", 3, || {
        let _ = fs::remove_dir_all(&dst);
        fs::create_dir(&dst).unwrap();
        ops::copy(&ctl, std::slice::from_ref(&blob), &dst, &ops::Options::default()).unwrap().done
    });
    timed("SHA-256 of 256 MB", 3, || tools::checksum(&ctl, &blob, tools::Algorithm::Sha256).unwrap());
    let c = archive::Create { sources: vec![blob.clone()], output: t.path().join("b.zip"), format: archive::Format::Zip, level: 1, password: None, overwrite: true };
    timed("ZIP 256 MB of noise, level 1", 1, || archive::create(&ctl, &c).unwrap());
}
