//! What keeping the history costs: copying and replacing 5,000 small files.
use bifold_core::{history, job::JobCtl, ops::*};
use std::{fs, time::Instant};

fn main() {
    let run = |on: bool| {
        let (t, h) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (a, b) = (t.path().join("a"), t.path().join("b"));
        fs::create_dir(&a).unwrap();
        fs::create_dir(&b).unwrap();
        (0..5000).for_each(|i| fs::write(a.join(i.to_string()), [7; 4000]).unwrap());
        history::configure(h.path(), true).unwrap();
        let o = Options { conflict: Conflict::Replace, private: !on, ..Options::default() };
        [(); 2].map(|_| {
            let s = Instant::now();
            copy(&JobCtl::silent(), std::slice::from_ref(&a), &b, &o).unwrap();
            s.elapsed().as_millis()
        })
    };
    let mut all = [vec![], vec![], vec![], vec![]];
    for _ in 0..7 {
        for on in [0, 1] {
            let r = run(on == 1);
            all[on].push(r[0]);
            all[on + 2].push(r[1]);
        }
    }
    let [a, b, c, d] = all.map(|mut v| {
        v.sort();
        v[3]
    });
    println!("copy: {a} ms, with history {b} ms\nreplace: {c} ms, with history {d} ms");
}
