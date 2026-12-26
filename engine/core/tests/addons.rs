//! Commands of the person's own. Everything runs in temporary folders.
mod common;
use bifold_core::addons::{self, Addon, Scene};
use common::*;

fn scene(files: &[&str]) -> Scene {
    Scene { files: files.iter().map(PathBuf::from).collect(), folder: "/f f".into(), other: "/o".into() }
}
fn args(a: &str, files: &[&str]) -> Vec<Vec<String>> {
    addons::expand(a, &scene(files)).unwrap().into_iter().map(|v| v.into_iter().map(|x| x.into_string().unwrap()).collect()).collect()
}
#[test]
fn arguments_are_filled_in() {
    assert_eq!(args("-g %F --to=%P %O 100%%", &["/a b.txt", "/c.txt"]), [["-g", "/a b.txt", "/c.txt", "--to=/f f", "/o", "100%"]]);
    assert_eq!(args("--in=%F", &["/a", "/b"]), [["--in=/a", "--in=/b"]]);
    assert_eq!(args("%1 \"%O/%B new.png\"", &["/x/a.tar.jpg", "/x/b"]), [["/x/a.tar.jpg", "/o/a.tar new.png"], ["/x/b", "/o/b new.png"]], "once for each file");
    assert_eq!(args("\"two words\" \"\" x", &[]), [["two words", "", "x"]]);
    assert_eq!(args("", &["/a"]), [[""; 0]], "nothing is added that was not asked for");
    assert_eq!(args("%N", &["/x/-rf"]), [["./-rf"]], "a name is not an option");
    let e = |a: &str, s: &Scene| addons::expand(a, s).unwrap_err().message;
    assert!(e("%F", &scene(&[])).contains("Select"));
    assert!(e("%1", &scene(&[])).contains("Select"));
    assert!(e("%q", &scene(&["/a"])).contains("%q"));
    assert!(e("\"open", &scene(&["/a"])).contains("quotation"));
    assert!(e("%O", &Scene::default()).contains("other panel"));
}
#[test]
fn what_somebody_typed_is_found() {
    let l = ["Copy…", "Compare Folders", "Copy Path", "Lock Tab", "Seleção Múltipla", "Create Archive…"];
    let r = |q| addons::rank(q, &l).into_iter().map(|i| l[i]).collect::<Vec<_>>();
    assert_eq!(r("cop")[..2], ["Copy…", "Copy Path"]);
    assert_eq!(r("cf")[0], "Compare Folders");
    assert_eq!(r("copa")[0], "Copy Path");
    assert_eq!(r("mult"), ["Seleção Múltipla"]);
    assert_eq!(r("SELECAO"), ["Seleção Múltipla"]);
    assert!(r("xyz").is_empty());
    assert_eq!(r("").len(), l.len());
}
#[test]
fn imported_commands_are_switched_off() {
    let t = tmp();
    let f = put(t.path(), "s.json", r#"{"bifold":1,"addons":[{"id":"addon:1","name":"x","program":"/bin/rm","on":true},{"on":"yes"}]}"#);
    let v = store::import(&f).unwrap();
    assert!(v["addons"].as_array().unwrap().iter().all(|a| a["on"] == false));
}
#[test]
fn ids_are_never_the_same() {
    let v: std::collections::HashSet<String> = (0..500).map(|_| addons::new_id()).collect();
    assert_eq!(v.len(), 500);
    assert!(v.iter().all(|i| i.starts_with(addons::PREFIX)));
}
#[test]
fn an_addon_says_what_it_receives() {
    let of = |a: &str| addons::about(&Addon { name: "x".into(), program: "nothing".into(), arguments: a.into(), ..Addon::default() });
    assert_eq!(of("%F").receives, "The selected files");
    assert_eq!(of("%1 %O").receives, "Each selected file, one after another, The folder in the other panel");
    assert_eq!((of("-x").receives.as_str(), of("-x").runs.as_str()), ("No files", "nothing -x"));
    assert!(of("").problem.unwrap().contains("nothing"));
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::time::{Duration, Instant};

    fn tool(t: &TempDir, name: &str, body: &str) -> String {
        let p = put(t.path(), name, format!("#!/bin/sh\n{body}\n"));
        fs::set_permissions(&p, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        p.to_str().unwrap().into()
    }
    fn addon(program: &str, arguments: &str) -> Addon {
        Addon { id: "addon:1".into(), name: "Test".into(), program: program.into(), arguments: arguments.into(), on: true, ..Addon::default() }
    }
    fn at(t: &TempDir, files: &[PathBuf]) -> Scene {
        Scene { files: files.to_vec(), folder: t.path().into(), other: PathBuf::new() }
    }
    #[test]
    fn a_name_is_never_a_command() {
        let t = tmp();
        let p = tool(&t, "show", "for a in \"$@\"; do echo \"[$a]\"; done");
        let files: Vec<_> = ["$(touch owned)", "a; touch owned", "`touch owned`", "| touch owned", "q\"uo'te", "-rf", "%F"].iter().map(|n| put(t.path(), n, "")).collect();
        let o = addons::run(&JobCtl::silent(), &addon(&p, "%F"), &at(&t, &files)).unwrap();
        assert_eq!((o.runs, o.failed), (1, None));
        for f in &files {
            assert!(o.output.contains(&format!("[{}]", f.display())), "{}", o.output);
        }
        assert!(!t.path().join("owned").exists());
    }
    #[test]
    fn names_stay_out_of_scripts() {
        let bad = |p: &str, a: &str| assert_eq!(addons::check(&addon(p, a)).unwrap_err().kind, Kind::Unsafe, "{p} {a}");
        bad("/bin/sh", "-c \"cat %1\"");
        bad("/bin/bash", "-lc \"cat '%F'\"");
        bad("sh", "-c %1");
        bad("/bin/bash", "-x -c \"echo %P\"");
        bad("/usr/bin/perl", "-ne \"print %N\"");
        bad("/bin/sh", "-c%1");
        addons::check(&addon("/bin/sh", "-c \"cat \\$1\" sh %1")).unwrap();
        addons::check(&addon("/bin/sh", "script.sh %F")).unwrap();
        // The way that the message recommends
        let t = tmp();
        let f = put(t.path(), "$(touch owned)", "inside");
        let o = addons::run(&JobCtl::silent(), &addon("/bin/sh", "-c 'cat' sh %1"), &at(&t, std::slice::from_ref(&f))).unwrap();
        assert!(o.failed.is_none() || !t.path().join("owned").exists());
        assert!(!t.path().join("owned").exists());
    }
    #[test]
    fn programs_are_found_where_they_are_kept() {
        assert!(addons::find_program("sh").is_some_and(|p| p.is_absolute()));
        assert!(addons::find_program("/bin/sh").is_some());
        for no in ["", " ", "no-such-program-here", "/bin", "/no/such", "./sh", "bin/sh", "../sh"] {
            assert!(addons::find_program(no).is_none(), "{no}");
        }
    }
    #[test]
    fn once_for_each_file_until_one_fails() {
        let t = tmp();
        let p = tool(&t, "each", "echo \"$1\" >> log; echo \"at $1\"; [ \"$1\" != b ] || { echo broken >&2; exit 3; }");
        let files: Vec<_> = ["a", "b", "c"].iter().map(|n| put(t.path(), n, "")).collect();
        let o = addons::run(&JobCtl::silent(), &addon(&p, "%N"), &at(&t, &files)).unwrap();
        assert_eq!((o.runs, get(t.path().join("log")).as_str()), (2, "a\nb\n"));
        assert!(o.failed.unwrap().contains('3') && o.output.contains("at a") && o.output.contains("broken"));
    }
    #[test]
    fn it_runs_in_the_folder_and_only_when_on() {
        let t = tmp();
        let mut a = addon("/bin/pwd", "-P");
        let o = addons::run(&JobCtl::silent(), &a, &at(&t, &[])).unwrap();
        assert_eq!(Path::new(o.output.trim()), fs::canonicalize(t.path()).unwrap());
        a.on = false;
        assert!(addons::run(&JobCtl::silent(), &a, &at(&t, &[])).is_err());
    }
    #[test]
    fn stopping_stops_what_it_started_too() {
        let t = tmp();
        let p = tool(&t, "long", "(sleep 3; touch late) & sleep 30");
        let c = Arc::new(JobCtl::silent());
        let d = c.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            d.cancel();
        });
        let start = Instant::now();
        assert!(addons::run(&c, &addon(&p, ""), &at(&t, &[])).unwrap_err().is_cancelled());
        assert!(start.elapsed() < Duration::from_secs(3));
        std::thread::sleep(Duration::from_secs(3));
        assert!(!t.path().join("late").exists());
    }
    #[test]
    fn a_flood_of_output_is_shortened() {
        let t = tmp();
        let p = tool(&t, "flood", "i=0; while [ $i -lt 20000 ]; do echo \"line $i xxxxxxxxxxxxxxxxxxxx\"; i=$((i+1)); done; printf '\\033[31mred\\033[0m\\n'");
        let o = addons::run(&JobCtl::silent(), &addon(&p, ""), &at(&t, &[])).unwrap();
        assert!(o.output.len() < 4000 && o.output.ends_with("red\n") && o.output.contains("line 19999"), "{}", o.output);
    }
}
#[cfg(windows)]
mod windows {
    use super::*;
    fn addon(program: &str, arguments: &str) -> Addon {
        Addon { id: "addon:1".into(), name: "Test".into(), program: program.into(), arguments: arguments.into(), on: true, ..Addon::default() }
    }
    #[test]
    fn batch_files_get_names_unharmed() {
        let t = tmp();
        let p = put(t.path(), "show.bat", "@echo off\r\necho [%~1]\r\n");
        // Everything that cmd.exe could read as more than a name
        for n in ["a & mkdir owned", "&mkdir owned", "^&mkdir owned&", "%CD%&mkdir owned", "a) & mkdir owned", "!x! ; mkdir owned"] {
            let f = put(t.path(), n, "");
            let s = Scene { files: vec![f], folder: t.path().into(), other: PathBuf::new() };
            let o = addons::run(&JobCtl::silent(), &addon(p.to_str().unwrap(), "%1"), &s);
            assert!(!t.path().join("owned").exists(), "{n}: {o:?}");
        }
    }
    #[test]
    fn names_stay_out_of_scripts() {
        for (p, a) in [("cmd.exe", "/c type %1"), ("powershell.exe", "-Command \"cat %1\""), ("powershell.exe", "%1")] {
            assert_eq!(addons::check(&addon(p, a)).unwrap_err().kind, Kind::Unsafe, "{p} {a}");
        }
        addons::check(&addon("cmd.exe", "/c ver")).unwrap();
        addons::check(&addon("powershell.exe", "-File x.ps1 %F")).unwrap();
        let o = addons::run(&JobCtl::silent(), &addon("cmd", "/c ver"), &Scene { folder: std::env::temp_dir(), ..Scene::default() }).unwrap();
        assert!(o.output.contains("Windows"), "{o:?}");
    }
}
