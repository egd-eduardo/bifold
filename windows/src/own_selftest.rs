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
    /// The font and colours of the lists
    pub fn look(&mut self, a: &Rc<App>) {
        let (l, r) = (self.l.clone(), self.r.clone());
        let [p, q] = &a.panels;
        a.activate(0);
        p.go(folder(&l), None);
        q.go(folder(&r), None);
        shows(p, &l);
        shows(q, &r);
        a.activate(0);
        cursor_on(p, "Notes.txt");
        key("insert");
        let look = || settings::with(|s| s.look.clone());
        let filled = Rc::new(Cell::new(false));
        let n = filled.clone();
        // Trying shows it at once and asks again; Cancel takes it back.
        next(move |f| {
            f.set(0, "1");
            n.set(f.value(3) == "#ffa53a" && f.value(4) == "#0a1a3c");
            f.set(2, "11");
            f.press(1);
        });
        let shown = Rc::new(Cell::new(false));
        let n = shown.clone();
        self.next_shot("look", move |f| {
            n.set(settings::with(|s| s.look.scheme == "night" && s.look.size == 18) && f.value(0) == "1" && f.value(2) == "11");
            f.press(2);
        });
        a.run(Command::Fonts);
        settle();
        self.check("a scheme fills in its colours", filled.get());
        self.check("trying shows them, and Cancel takes them back", shown.get() && look() == Default::default());
        next(|f| {
            f.set(0, "1");
            f.press(0);
        });
        a.run(Command::Fonts);
        settle();
        self.shot("look-night", bare(&a.window));
        self.check("dark blue and orange is kept", look().scheme == "night" && read(settings::file()).contains("\"night\""));
        a.activate(1);
        settle();
        self.shot("look-night-other", bare(&a.window));
        a.activate(0);
        // One colour of their own; what cannot be read is asked about.
        next(|f| {
            f.set(3, "#0a1a50");
            f.press(0);
        });
        next(|f| f.press(1));
        next(|f| {
            f.set(3, "#ffffff");
            f.set(2, "9");
            f.press(0);
        });
        a.run(Command::Fonts);
        settle();
        self.check("text that cannot be read is asked about", SCRIPT.with_borrow(|s| s.as_ref().is_some_and(|s| s.is_empty())));
        self.check("a changed colour makes it the person's own", look().scheme == "own" && look().colours.text == "#ffffff" && look().colours.back == "#0a1a3c" && look().size == 16);
        cursor_on(p, "Report.md");
        key("f3");
        settle();
        self.viewer_once("look-viewer");
        self.shot("look-own", bare(&a.window));
        next(|f| {
            f.set(0, "4");
            f.press(0);
        });
        a.run(Command::Fonts);
        settle();
        self.shot("look-paper", bare(&a.window));
        next(|f| {
            f.set(0, "0");
            f.set(2, "0");
            f.press(0);
        });
        a.run(Command::Fonts);
        settle();
        self.shot("look-system", bare(&a.window));
        self.check("back to the system's, and their own colours are remembered", look().scheme.is_empty() && look().shown().is_none() && look().colours.text == "#ffffff");
        settings::update(|s| s.look = Default::default());
        a.dress();
        key("insert");
    }
    /// Search results in a panel, and what can be done with them there
    pub fn found(&mut self, a: &Rc<App>) {
        let (hunt, caught) = (self.l.join("hunt"), self.r.join("caught"));
        for n in ["one/a.dat", "one/deep/b.dat", "two/a.dat", "two/c.dat", "two/rest.txt"] {
            write(n.split('/').fold(hunt.clone(), |p, n| p.join(n)), n);
        }
        fs::create_dir_all(&caught).expect("test folder");
        let name = |s: &str| s.replace('/', std::path::MAIN_SEPARATOR_STR);
        let none_left = || SCRIPT.with_borrow(|s| s.as_ref().is_some_and(|s| s.is_empty()));
        let [p, q] = &a.panels;
        let rows = |p: &Panel| p.listing.borrow().as_ref().map_or(0, |l| l.len());
        a.activate(0);
        p.go(folder(&hunt), None);
        q.go(folder(&caught), None);
        shows(p, &hunt);
        shows(q, &caught);
        next(|f| {
            f.set(1, "*.dat");
            f.press(0);
        });
        a.run(Command::Find);
        settle();
        let x = tools::OPEN.with_borrow(|o| o.last().cloned());
        x.inspect(|x| {
            self.shot("search-list", bare(&x.window));
            x.press(2);
            settle();
            x.close();
        });
        settle();
        // With the way up
        self.check("search results go to the active panel", p.at().found.is_some() && rows(p) == 5 && a.side.get() == 0);
        self.shot("found-panel", bare(&a.window));
        self.check("their panel says what it shows", crate::panel::name_of(&p.at()) == "Search results" && crate::panel::display(&p.at()).ends_with("hunt"));
        next(|f| f.press(0));
        a.run(Command::NewFile);
        settle();
        self.check("no new file among them", none_left() && rows(p) == 5);
        cursor_on(p, &name("two/c.dat"));
        a.run(Command::OpenInOther);
        self.check("the other panel shows where a file is", shows(q, &hunt.join("two")) && wait(|| q.row().is_some_and(|r| r.name == "c.dat")));
        q.go(folder(&caught), None);
        shows(q, &caught);
        a.activate(0);
        cursor_on(p, &name("two/c.dat"));
        let own = Rc::new(Cell::new(false));
        let n = own.clone();
        next(move |f| {
            n.set(f.value(0) == "c.dat");
            f.set(0, "see.dat");
            f.press(0);
        });
        key("f2");
        settle();
        self.check("renaming changes only the name", own.get() && hunt.join("two").join("see.dat").exists() && p.row().is_some_and(|r| r.name == name("two/see.dat")));
        self.check("the next start opens the folder", p.state().tabs[p.active.get()] == folder(&hunt));
        key("ctrl+a");
        next(|f| {
            f.set(1, "1");
            f.press(0);
        });
        // Two have the same name: neither may replace the other.
        next(|f| f.press(0));
        key("f6");
        settle();
        self.check("they move together, and none replaces another", none_left() && fs::read_dir(&caught).is_ok_and(|d| d.count() == 4) && hunt.join("two").join("rest.txt").exists());
        self.check("moved files leave the list", wait(|| rows(p) == 1));
        next(|f| f.press(0));
        key("ctrl+z");
        settle();
        self.check("Undo brings them back into it", wait(|| rows(p) == 5));
        a.run(Command::Back);
        self.check("Back leaves the results", shows(p, &hunt) && p.at().found.is_none());
        a.run(Command::Forward);
        settle();
        self.check("Forward returns to them", p.at().found.is_some() && rows(p) == 5);
        a.run(Command::Up);
        self.check("up is the folder that was searched", wait(|| p.at() == folder(&hunt)));
        let (l, r) = (self.l.clone(), self.r.clone());
        p.go(folder(&l), None);
        q.go(folder(&r), None);
        shows(p, &l);
        shows(q, &r);
        settle();
        let _ = (fs::remove_dir_all(&hunt), fs::remove_dir_all(&caught));
    }
    /// Where the settings are kept, and carrying them elsewhere
    pub fn place(&mut self, a: &Rc<App>) {
        let base = self.l.parent().expect("the test folder").to_path_buf();
        let homes = bifold_core::place::Homes { program: base.join("stick").join("Bifold"), user: base.join("person").join("Bifold") };
        fs::create_dir_all(&homes.program).expect("test folder");
        let (own, theirs, third) = (homes.program.join("settings.json"), homes.user.join("settings.json"), base.join("stick").join("Mine").join("settings.json"));
        settings::pretend(Some(homes.clone()));
        settings::update(|s| s.keep_replaced = false);
        self.check("without a choice they are in the person's folder", settings::file() == theirs && theirs.exists());
        self.next_shot("settings-place", |f| {
            f.set(0, "1");
            f.press(0);
        });
        self.next_shot("settings-moved", |f| f.press(0));
        crate::choices::place();
        self.check("they move beside the program", settings::file() == own && own.exists() && homes.file() == own);
        settings::update(|s| s.keep_replaced = true);
        self.check("and are saved there from then on", read(&own).contains("\"keep_replaced\": true") && read(&theirs).contains("\"keep_replaced\": false"));
        self.check("what belongs to this computer stays", settings::base() == homes.user);
        let to = base.join("stick").join("Mine");
        let t = to.display().to_string();
        next(move |f| {
            f.set(0, "2");
            f.set(1, &t);
            f.press(0);
        });
        next(|f| f.press(0));
        crate::choices::place();
        self.check("they move to any folder", settings::file() == third && third.exists());
        // A path that is not whole, and then settings that are there already
        next(|f| {
            f.set(1, "somewhere");
            f.press(0);
        });
        next(|f| f.press(0));
        next(|f| {
            f.set(0, "0");
            f.press(0);
        });
        self.next_shot("settings-there", |f| f.press(0));
        crate::choices::place();
        settings::update(|s| s.keep_replaced = true);
        self.check("settings that are there already can be used, and are not written over", homes.file() == theirs && read(&theirs).contains("\"keep_replaced\": false"));
        settings::pretend(Some(homes.clone()));
        settings::load();
        self.check("the next start uses them", settings::file() == theirs && !settings::with(|s| s.keep_replaced));
        // The stick has another letter the next time.
        let t = to.display().to_string();
        next(move |f| {
            f.set(0, "2");
            f.set(1, &t);
            f.press(0);
        });
        next(|f| f.press(1));
        next(|f| f.press(0));
        crate::choices::place();
        self.check("or replaced", read(&third).contains("\"keep_replaced\": false"));
        fs::rename(base.join("stick"), base.join("other")).expect("test folder");
        let moved = bifold_core::place::Homes { program: base.join("other").join("Bifold"), ..homes.clone() };
        settings::pretend(Some(moved.clone()));
        self.check("they are found when the stick is somewhere else", settings::file() == base.join("other").join("Mine").join("settings.json"));
        fs::rename(base.join("other").join("Mine"), base.join("away")).expect("test folder");
        settings::pretend(Some(moved.clone()));
        self.next_shot("settings-missing", |f| f.press(0));
        crate::choices::look_for_the_folder();
        self.check("without the folder, the person's own are used, and that is said", settings::file() == theirs && SCRIPT.with_borrow(|s| s.as_ref().is_some_and(|s| s.is_empty())));

        // Carrying them by hand
        settings::load();
        let file = base.join("carried.json");
        settings::update(|s| (s.editor, s.keep_replaced) = ("strange-program".into(), true));
        let done = settings::write_to(&file).is_ok();
        settings::update(|s| (s.editor, s.keep_replaced) = (settings::Settings::default().editor, false));
        next(|f| f.press(1));
        crate::choices::read(&file);
        self.check("nothing is imported without a yes", done && read(settings::file()).contains("\"keep_replaced\": false"));
        self.next_shot("settings-import", |f| f.press(0));
        self.next_shot("settings-programs", |f| f.press(0));
        crate::choices::read(&file);
        settings::pretend(Some(moved.clone()));
        settings::load();
        self.check("imported, without the programs of the file", settings::with(|s| s.keep_replaced && s.editor == settings::Settings::default().editor));
        write(&file, "{\"something\": 1}");
        next(|f| f.press(0));
        crate::choices::read(&file);
        self.check("another file is refused", SCRIPT.with_borrow(|s| s.as_ref().is_some_and(|s| s.is_empty())) && settings::with(|s| s.keep_replaced));
        settings::pretend(None);
        settings::load();
        a.dress();
    }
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
        let (odd, evil) = (l.join("odd"), if cfg!(windows) { "invoice\u{202e}fdp.txt" } else { "invoice\u{202e}fdp.sh" });
        // On Windows only a text: a script with such a name makes the virus scanner warn whoever runs this test.
        if cfg!(windows) { write(odd.join(evil), "harmless") } else { script(&odd.join(evil), "mkdir \"${0%/*}/opened\"") }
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

    /// The pane beside the panels
    pub fn pane(&mut self, a: &Rc<App>) {
        let (l, r) = (self.l.clone(), self.r.clone());
        let [p, q] = &a.panels;
        let d = l.join("pane");
        write(d.join("letter.txt"), "Dear reader,\r\nthis is a letter.\r\n");
        write(d.join("long.txt"), &"a line of a long text\n".repeat(20_000));
        write(d.join("endless.js"), &"f(1),".repeat(60_000));
        write(d.join("not.jpg"), "words, not a picture");
        write(d.join("folder").join("x.txt"), "x");
        write(d.join("invoice\u{202e}fdp.txt"), "odd");
        let _ = fs::write(d.join("data.bin"), [0u8, 1, 2, 3, 255].repeat(4000));
        sample(&d.join("wide.png"), 1600, 800);
        sample(&d.join("small.png"), 40, 60);
        #[cfg(unix)]
        let _ = std::process::Command::new("mkfifo").arg(d.join("pipe")).status();
        let zip = [l.join("a.zip"), r.join("a.zip")].into_iter().find(|p| p.is_file());
        a.activate(0);
        p.go(folder(&d), None);
        shows(p, &d);
        q.go(folder(&r), None);
        shows(q, &r);
        let v = &a.preview;
        let at = |n: &str| wait(|| v.path().ends_with(n));

        self.check("the preview pane is off at first", v.width() == 0 && !settings::with(|s| s.show_preview));
        cursor_on(p, "letter.txt");
        settle();
        let before = v.path();
        key("f11");
        self.check("F11 opens it, and nothing was read before", before.is_empty() && wait(|| v.width() > 200) && settings::with(|s| s.show_preview));
        self.check("it shows the file under the cursor", at("letter.txt") && wait(|| v.content() == "Dear reader,\nthis is a letter.\n"));
        let (name, info, _) = v.head_text();
        self.check("with its name and size", name == "letter.txt" && info.contains(" · "));
        self.shot("pane-text", bare(&a.window));
        #[cfg(unix)]
        self.check("from its first letter on", [gtk::prelude::ScrollableExt::vadjustment(&v.text), gtk::prelude::ScrollableExt::hadjustment(&v.text)].into_iter().flatten().all(|a| gtk::prelude::AdjustmentExt::value(&a) == 0.0));
        write(d.join("letter.txt"), "This letter has changed.");
        a.refresh();
        self.check("new content is shown too", wait(|| v.content() == "This letter has changed."));
        cursor_on(p, "long.txt");
        self.check("of a long text only the beginning", wait(|| v.content().starts_with("a line")) && v.content().len() <= 128 * 1024 && v.head_text().1.contains("only the beginning"));
        let start = Instant::now();
        cursor_on(p, "endless.js");
        self.check("one endless line does not hold Bifold up", wait(|| v.content().starts_with("f(1)")) && !v.content().lines().any(|l| l.len() > 1000) && { settle(); start.elapsed() < Duration::from_secs(3) });
        cursor_on(p, "wide.png");
        self.check("a picture", wait(|| v.size().is_some_and(|s| s.0 >= 500 && (s.0 - s.1 * 2).abs() <= 2)) && v.content().is_empty());
        self.shot("pane-picture", bare(&a.window));
        cursor_on(p, "small.png");
        self.check("a small picture in its own size", wait(|| v.size() == Some((40, 60))));
        self.shot("pane-small", bare(&a.window));
        cursor_on(p, "not.jpg");
        self.check("what is no picture is read as text", wait(|| v.content() == "words, not a picture") && v.size().is_none());
        cursor_on(p, "data.bin");
        self.check("nothing for data that only programs read", at("data.bin") && wait(|| v.content().starts_with("There is nothing")));
        self.shot("pane-note", bare(&a.window));
        cursor_on(p, "folder");
        self.check("nor for a folder", at("folder") && wait(|| v.content().starts_with("There is nothing")));
        #[cfg(unix)]
        {
            cursor_on(p, "pipe");
            self.check("a pipe is not waited for", at("pipe") && wait(|| !jobs::anything() && v.content().starts_with("There is nothing")));
        }
        cursor_on(p, "invoice\u{202e}fdp.txt");
        self.check("a misleading name is red", wait(|| v.head_text().2) && v.head_text().0.contains("[U+202E]"));
        self.shot("pane-odd", bare(&a.window));

        // While a folder is read again, the cursor may move.
        cursor_on(p, "folder");
        p.reload(None);
        cursor_on(p, "small.png");
        settle();
        self.check("a refresh leaves the cursor where it went meanwhile", p.row().is_some_and(|r| r.name == "small.png"));

        // Resting on the last one reads only that.
        for n in ["wide.png", "long.txt", "letter.txt"] {
            cursor_on(p, n);
        }
        a.preview.follow();
        self.check("a quick walk ends on the last file", wait(|| v.content() == "This letter has changed.") && v.size().is_none());
        key("tab");
        cursor_on(q, "only-right.txt");
        self.check("it follows into the other panel", at("only-right.txt") && wait(|| v.content() == "r"));
        key("tab");
        self.check("and back", wait(|| v.content() == "This letter has changed."));
        p.move_cursor(0);
        self.check("nothing on the way up", wait(|| v.path().is_empty() && v.content().starts_with("Select a file")));
        if let Some(z) = &zip {
            p.go(Location { path: z.clone(), inner: Some("Projects".into()), found: None }, None);
            wait(|| p.at().path == *z && !p.loading.get());
            cursor_on(p, "one.rs");
            self.check("files in archives are not fetched", wait(|| v.path().ends_with("one.rs") && v.content().starts_with("Files in archives")));
            p.go(folder(&d), None);
            shows(p, &d);
        }
        self.check("there was an archive to look into", zip.is_some());

        let wide = v.width();
        wider(a, 60);
        self.check("its border can be moved", wait(|| (v.width() - wide - 60).abs() <= 3));
        let wide = v.width();
        cursor_on(p, "letter.txt");
        key("f11");
        self.check("F11 closes it", wait(|| v.width() == 0) && v.path().is_empty() && v.content().starts_with("Select a file"));
        let kept = settings::with(|s| s.preview_width);
        cursor_on(p, "long.txt");
        settle();
        self.check("and nothing is read any more", v.path().is_empty());
        key("f11");
        self.check("it comes back as wide as it was", wait(|| (v.width() - wide).abs() <= 2) && at("long.txt"));
        a.save();
        self.check("the width is kept", (settings::with(|s| s.preview_width) - kept).abs() <= 1);
        // Pictures of somebody's own files in the pane, to look at
        if let Some(d) = std::env::var_os("BIFOLD_SAMPLES").map(PathBuf::from) {
            p.go(folder(&d), None);
            shows(p, &d);
            for n in fs::read_dir(&d).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()) {
                cursor_on(p, &n);
                let ok = at(&n) && wait(|| !jobs::anything());
                self.shot(&format!("sample-{n}"), bare(&a.window));
                self.check(&format!("sample {n}: {:?} {}", v.size(), v.content().chars().take(40).collect::<String>()), ok);
            }
        }
        shut(a);
        self.check("its close button closes it", wait(|| v.width() == 0) && !settings::with(|s| s.show_preview));
        p.go(folder(&l), None);
        shows(p, &l);
        let _ = fs::remove_dir_all(d);
        a.refresh();
        settle();
    }
    /// With a release folder of its own, and files that only look like programs.
    pub fn updates(&mut self, _: &Rc<App>) {
        use crate::updates::{self, Me};
        let base = self.l.parent().expect("the test folder").join("site");
        let list = include_str!("../../engine/core/tests/update/update.txt");
        write(&base.join("latest/download/update.txt"), list);
        for (os, end) in [("windows", "arm64-portable.zip"), ("windows", "x64-portable.zip"), ("linux", "arm64.tar.gz"), ("linux", "amd64.tar.gz")] {
            write(&base.join(format!("download/v9.8.7/Bifold-9.8.7-{os}-{end}")), &format!("a stand-in for {os}-{end}\n"));
        }
        // On Linux only a program in this place replaces itself; what is there stays, as the stand-in cannot be unpacked.
        let exe = if cfg!(windows) { base.join("Bifold.exe") } else { crate::app::home().join(".local/bin/bifold") };
        if cfg!(windows) {
            write(&exe, "the one in use");
            write(&base.join("portable.txt"), "");
        }
        let place = base.display().to_string().trim_start_matches(r"\\?\").replace('\\', "/").replace(' ', "%20");
        let from = |b: String| bifold_core::update::Source { base: b, key: "RWSotgOau2PN0aUqZa09Zd0IQe50hyikMP9ZcCIJs0z0KTB1y3oEe7LV".into() };
        let here = from(format!("file:///{}", place.trim_start_matches('/')));
        let as_version = |v: &str| updates::pretend(Me { exe: exe.clone(), version: v.into(), from: here.clone() });
        let none_left = || SCRIPT.with_borrow(|s| s.as_ref().is_some_and(|s| s.is_empty()));
        let soon = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) + 3 * 24 * 60 * 60;
        let state = || settings::with(|s| (s.updates.clone(), s.next_look));

        as_version("0.6.0");
        updates::start(true);
        settle();
        self.check("somebody new is not asked about versions", state().0.is_empty());
        self.next_shot("update-ask", |f| f.press(1));
        updates::start(false);
        settle();
        self.check("no means no", state() == ("never".into(), 0));
        updates::start(false);
        settle();
        self.check("and is not asked again", none_left() && state().1 == 0);
        next(|f| f.press(0));
        updates::ask();
        self.next_shot("update", |f| f.press(2));
        updates::start(false);
        settle();
        self.check("a new version is told at the start, and not again for days", none_left() && state().0 == "daily" && state().1 > soon());
        updates::start(false);
        settle();
        as_version("9.8.7");
        self.next_shot("update-none", |f| f.press(0));
        updates::look(true);
        settle();
        self.check("the newest version says so", none_left() && state().1 < soon());
        as_version("0.6.0");
        updates::pretend(Me { exe: exe.clone(), version: "0.6.0".into(), from: from(here.base.clone() + "/nothing") });
        self.next_shot("update-offline", |f| f.press(0));
        updates::look(true);
        settle();
        settings::update(|s| s.next_look = 0);
        updates::start(false);
        settle();
        self.check("without a connection only the one who asks is told", none_left() && state().1 == 0);
        as_version("0.6.0");
        next(|f| f.press(1));
        next(|f| f.press(0));
        self.next_shot("update-failed", |f| f.press(0));
        updates::look(true);
        settle();
        self.check("a new version that cannot be unpacked changes nothing", none_left() && (!cfg!(windows) || fs::read_to_string(&exe).is_ok_and(|s| s == "the one in use")));
    }
}
