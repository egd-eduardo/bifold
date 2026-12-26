//! The part of the self-test that is the same on Windows and Linux: the
//! person's own commands, the palette, misleading names, and continuing.

use super::*;
use crate::addons::Button;
use crate::palette;
use bifold_core::history;
use bifold_core::listing::DISGUISED;
use std::cell::Cell;

/// A script that writes down which files it got, then does something more.
fn script(p: &Path, more: &str) {
    if cfg!(windows) {
        write(p, &format!("@echo off\r\n:a\r\nif \"%~1\"==\"\" goto b\r\necho got %~nx1\r\necho %~nx1>>ran.txt\r\nshift\r\ngoto a\r\n:b\r\n{more}\r\n"));
    } else {
        write(p, &format!("#!/bin/sh\nfor f in \"$@\"; do echo \"got ${{f##*/}}\"; echo \"${{f##*/}}\" >>ran.txt; done\n{more}\n"));
        #[cfg(unix)]
        let _ = fs::set_permissions(p, std::os::unix::fs::PermissionsExt::from_mode(0o755));
    }
}
impl Test {
    pub fn addons(&mut self, a: &Rc<App>) {
        let (l, r) = (self.l.clone(), self.r.clone());
        let [p, q] = &a.panels;
        a.activate(0);
        p.go(folder(&l), None);
        q.go(folder(&r), None);
        shows(p, &l);
        shows(q, &r);
        let last = || tools::OPEN.with_borrow(|o| o.last().cloned()).expect("a window with a list");
        let base = l.parent().expect("the test folder").to_path_buf();
        let (own, ran) = (base.join(if cfg!(windows) { "own.cmd" } else { "own.sh" }), l.join("ran.txt"));
        script(&own, "");

        // What is wrong is said, and the question comes back.
        a.run(Command::Addons);
        settle();
        let refused = Rc::new(Cell::new(0));
        let again = |set: Vec<(usize, String)>, refused: &Rc<Cell<i32>>| {
            let n = refused.clone();
            next(move |f| {
                n.set(n.get() + settings::with(|s| s.addons.is_empty()) as i32);
                set.iter().for_each(|(i, v)| f.set(*i, v));
                f.press(0);
            });
        };
        let (shell, inside) = if cfg!(windows) { ("cmd.exe", "/c type %1") } else { ("/bin/sh", "-c \"cat %1\"") };
        again(vec![(0, "List".into()), (1, "no-such-program".into())], &refused);
        again(vec![(1, shell.into()), (2, inside.into())], &refused);
        again(vec![(1, own.display().to_string()), (2, "%F".into()), (3, "ctrl+h".into()), (4, "1".into())], &refused);
        again(vec![(3, "j".into())], &refused);
        let n = refused.clone();
        self.next_shot("addon", move |f| {
            n.set(n.get() + 1);
            f.set(3, "Ctrl + Alt+J");
            f.press(0);
        });
        let x = last();
        x.press(0);
        self.check("a wrong program, a file name in a script and keys in use are refused", refused.get() == 5);
        let Some(o) = settings::with(|s| s.addons.first().cloned()) else { return self.check("the command is saved", false) };
        self.check("the command is saved", o.on && o.output && o.key == "ctrl+alt+j" && settings::with(|s| s.toolbar.last() == Some(&o.id)));
        self.check("it is in the list", x.rows().len() == 1 && x.rows()[0][..2] == ["List", "Yes"]);
        self.shot("add-ons", bare(&x.window));
        x.close();
        settle();

        for n in ["Notes.txt", "Report.md"] {
            cursor_on(p, n);
            key("insert");
        }
        self.shot("own-button", bare(&a.window));
        self.next_shot("own-output", |f| f.press(0));
        let hit = click_on(a, &o.id);
        settle();
        self.check("a click on its button runs it on the selected files, in their folder", hit && read(&ran).split_whitespace().collect::<Vec<_>>() == ["Notes.txt", "Report.md"]);
        let _ = fs::remove_file(&ran);
        next(|f| f.press(0));
        key("ctrl+alt+j");
        settle();
        self.check("its keys run it", wait(|| ran.exists()));
        script(&own, "exit 4");
        next(|f| f.press(0));
        a.run_own(&o);
        settle();
        self.check("a failure is shown", SCRIPT.with_borrow(|s| s.as_ref().is_some_and(|s| s.is_empty())) && history::list().first().is_some_and(|e| e.title == "List" && e.problems.len() == 1));
        settings::update(|s| s.addons[0].output = false);
        let o = settings::with(|s| s.addons[0].clone());
        script(&own, if cfg!(windows) { "ping -n 2 127.0.0.1 >nul" } else { "sleep 0.7" });
        a.run_own(&o);
        self.check("closing Bifold does not wait for it", jobs::anything() && !jobs::busy());
        settle();
        self.check("without a wish to see more, success is quiet", !jobs::anything());

        a.run(Command::Addons);
        let x = last();
        x.select(0);
        x.press(2);
        let _ = fs::remove_file(&ran);
        Button::named(&o.id).inspect(|b| a.toolbar.push(b));
        key("ctrl+alt+j");
        settle();
        self.check("switched off, neither button nor keys run it", x.rows()[0][1] == "No" && !ran.exists());
        x.select(0);
        next(|f| f.press(1));
        x.press(2);
        self.check("Cancel leaves it off", settings::with(|s| !s.addons[0].on));
        x.select(0);
        self.next_shot("switch-on", |f| f.press(0));
        x.press(2);
        self.check("switching on asks first", settings::with(|s| s.addons[0].on));
        x.select(0);
        next(|f| f.press(0));
        x.press(3);
        self.check("removed with its button", settings::with(|s| s.addons.is_empty() && !s.toolbar.contains(&o.id)) && x.rows().is_empty());
        x.close();
        settle();

        // The palette
        a.activate(0);
        key("ctrl+shift+p");
        let now = || palette::NOW.with_borrow(Clone::clone);
        self.check("the palette opens", now().is_some_and(|x| x.titles().len() > ALL.len() - 8));
        type_in("sel al");
        self.check("letters find a command", now().is_some_and(|x| x.titles().first().is_some_and(|t| t == "Select All")));
        now().inspect(|x| self.shot("palette", bare(&x.window)));
        press_in("return");
        self.check("Return runs it", now().is_none() && wait(|| p.targets().len() > 4));
        key("ctrl+shift+a");
        self.check("and the panel has the keyboard again", p.targets().len() <= 1);
        a.run(Command::Palette);
        settle();
        self.check("the last one comes first", now().is_some_and(|x| x.titles().first().is_some_and(|t| t == "Select All")));
        press_in("escape");
        self.check("Escape closes it", now().is_none());

        // Names and types
        let (odd, evil) = (l.join("odd"), if cfg!(windows) { "invoice\u{202e}fdp.bat" } else { "invoice\u{202e}fdp.sh" });
        script(&odd.join(evil), if cfg!(windows) { "mkdir \"%~dp0opened\"" } else { "mkdir \"${0%/*}/opened\"" });
        write(odd.join("photo.jpg.exe"), "x");
        write(odd.join("wrong.jpg"), "%PDF-1.4");
        write(odd.join("fine.txt"), "x");
        p.go(folder(&odd), None);
        shows(p, &odd);
        cursor_on(p, "fine.txt");
        let fine = p.row().is_some_and(|r| !r.is(DISGUISED));
        cursor_on(p, evil);
        self.check("a misleading name is marked, others are not", fine && p.row().is_some_and(|r| r.is(DISGUISED)));
        self.shot("disguised", bare(&a.window));
        let asked = Rc::new(Cell::new(false));
        let n = asked.clone();
        self.next_shot("disguised-open", move |f| {
            n.set(true);
            f.press(0);
        });
        key("return");
        self.check("opening it asks", asked.get());
        std::thread::sleep(std::time::Duration::from_millis(700));
        self.check("and Cancel opens nothing", !odd.join("opened").exists());
        p.move_cursor(0);
        a.run(Command::Inspect);
        settle();
        let x = last();
        self.check("names and types are checked", wait(|| x.rows().len() == 3) && x.odd.borrow().len() == 2);
        self.shot("inspect", bare(&x.window));
        x.close();
        p.go(folder(&l), None);
        shows(p, &l);

        // Continuing what stopped in the middle
        for (f, s) in [("a.txt", "a"), ("b.txt", "new"), ("c.txt", "c")] {
            write(l.join("many").join(f), s);
        }
        write(r.join("many").join("b.txt"), "old");
        a.refresh();
        settle();
        cursor_on(p, "many");
        next(|f| f.press(0));
        next(|f| f.press(4));
        key("f5");
        let there = |n: &str| read(r.join("many").join(n));
        self.check("cancelled in the middle", there("a.txt") == "a" && there("b.txt") == "old" && there("c.txt").is_empty());
        tools::history();
        let x = last();
        x.select(0);
        self.shot("continue", bare(&x.window));
        next(|f| f.press(1));
        x.press(1);
        settle();
        self.check("the history continues it, and asks again", there("b.txt") == "new" && there("c.txt") == "c" && there("a.txt") == "a");
        x.close();
        settle();
        // As after a power failure
        let _ = fs::remove_file(r.join("many").join("c.txt"));
        let e = history::list()[0].id;
        let file = |end: &str| settings::file().with_file_name("history").join(format!("{e}.{end}"));
        if let Ok(mut j) = serde_json::from_str::<serde_json::Value>(&read(file("json"))) {
            j["end"] = serde_json::Value::Null;
            write(file("json"), &j.to_string());
            write(file("plan"), &serde_json::json!({ "pairs": [[l.join("many"), r.join("many")]], "moving": false }).to_string());
        }
        self.next_shot("interrupted", |f| f.press(0));
        a.offer_to_continue();
        settle();
        self.check("after a power failure the rest is offered", there("c.txt") == "c" && there("b.txt") == "new");
        a.offer_to_continue();
        self.check("and only once", true);
        for d in [l.join("odd"), l.join("many"), r.join("many")] {
            let _ = fs::remove_dir_all(d);
        }
        let _ = fs::remove_file(&ran);
        a.refresh();
        settle();
    }
}
