# Tutorial: Bifold in a few minutes

Watch it in your language, with captions and chapters, or follow the same steps below. Mac, Windows and Linux work the same way; where a key differs, both are given. The voices are computer-generated.

<!-- videos: written by scripts/videos.py -->
| Language | 1 minute | Everything, with chapters |
| --- | --- | --- |
| English | [Quick view](https://youtu.be/5EpRDHfcRAw) | [Every part, step by step](https://youtu.be/BkQuejgIXGc) |
| Deutsch | [Kurzer Überblick](https://youtu.be/WBsN6yfq8sA) | [Alles, Schritt für Schritt](https://youtu.be/nLOu9PzWGhQ) |
| Español | [Vista rápida](https://youtu.be/VCRCCKaICvQ) | [Todo, paso a paso](https://youtu.be/6_WFVeAKvI8) |
| Français | [Aperçu rapide](https://youtu.be/OJXpWxIZr1E) | [Tout, étape par étape](https://youtu.be/NnsCJ66m12I) |
| हिन्दी | [संक्षिप्त परिचय](https://youtu.be/NzKJPRNfdYs) | [सब कुछ, कदम दर कदम](https://youtu.be/ofdP5iZK4wI) |
| 日本語 | [かんたん紹介](https://youtu.be/nlZ8EfcNeqY) | [すべてを、順を追って](https://youtu.be/gLa2Rl-IgNk) |
| Lietuvių | [Trumpa apžvalga](https://youtu.be/ow59klh2-Wk) | [Viskas žingsnis po žingsnio](https://youtu.be/63bGiJpppho) |
| Português | [Visão rápida](https://youtu.be/F4WcKmmJ6Wg) | [Tudo, passo a passo](https://youtu.be/YF2QNc4LaMI) |
| Українська | [Короткий огляд](https://youtu.be/6r-ib8FBw_k) | [Усе, крок за кроком](https://youtu.be/JIx1q_4zv9E) |
| 简体中文 | [快速了解](https://youtu.be/l63LtyEed1Q) | [全部功能，分步讲解](https://youtu.be/U8_57_ec38I) |
<!-- /videos -->

[Install](#install) · [The window](#the-window) · [Move around](#move-around) · [Copy and move](#copy-and-move) · [Undo](#undo) · [View and edit](#view-and-edit) · [Tabs](#tabs) · [Workspaces](#workspaces) · [Archives](#archives) · [Find](#find-files) · [Synchronise](#compare-and-synchronise) · [Rename](#rename-many-files) · [Servers](#servers) · [Disk space](#what-fills-the-disk) · [Buttons](#arrange-the-buttons) · [Fonts and colours](#fonts-and-colours) · [USB stick](#your-settings-on-a-usb-stick) · [Languages](#languages) · [All keys](#keys)

## Install

Download the file for your computer from [Releases](https://github.com/egd-eduardo/bifold/releases/latest).

| | Which file | How |
|---|---|---|
| **Mac** (Apple silicon) | `.dmg` | Open it and drag Bifold to Applications. macOS blocks it the first time: open it once, then choose **System Settings › Privacy & Security › Open Anyway**. |
| **Windows** | `setup.exe`: `x64` for Intel and AMD, `arm64` for ARM | Run it. If Windows warns you, choose **More info › Run anyway**. The portable ZIP needs no installation. |
| **Linux** (GTK 4.12 or newer) | `.deb`: `amd64` for Intel and AMD, `arm64` for ARM | `sudo apt install ./Bifold-*.deb`. On other systems, unpack the `.tar.gz` and run `./install.sh`. |

## The window

![The same layout on Mac, Windows and Linux](images/tutorial/same.jpg)

There are always two folders side by side, and the highlighted panel is the one you are working in. The bar above each list shows where you are; click it to go somewhere else. Rest the pointer on any button to see what it does. The main keys are at the bottom.

## Move around

- **Arrow keys** move up and down, **Return** opens a folder, **Backspace** goes up to the enclosing one.
- **Tab** jumps to the other panel.
- Start typing a name to jump to it.

## Copy and move

1. Open the folder you copy from in one panel and the folder you copy to in the other.
2. Select items with **Space**. Without a selection, the item under the cursor is used.
3. Press **F5** to copy or **F6** to move. To rename a single file with F6, write only its new name.

**F7** makes a new folder, and **F8** moves items to the Trash or the Recycle Bin.

> On a Mac whose top row controls brightness and sound, hold **fn**, or use **⌘3** to **⌘8** for F3 to F8.

If a file with the same name is already there, Bifold asks. Tick the box to give the same answer for all that follow.

![The question before replacing a file](images/tutorial/conflict.jpg)

## Undo

Press **⌘Z** or **Ctrl+Z** to take back the last operation, also after closing Bifold and opening it again. It works for copying, moving, renaming, the Trash, new folders and files, extracting, creating archives, splitting and synchronising. **⇧⌘Z** or **Ctrl+Y** does it again.

Bifold first says what it will do. A file you replaced comes back, nothing is overwritten, and what you changed since stays as it is. The history lists what you did, so you can undo something from earlier, too.

Some things cannot be undone, such as a permanent delete, or changes on a server or inside an archive. Replaced files are kept for 30 days, 5 GB at most.

![The question before undoing, and the history](images/tutorial/undo.jpg)

## View and edit

**F3** shows what is in a file without opening another program, and never runs it. **F4** opens it in your editor.

**⌥⌘P** on a Mac, **F11** on Windows and Linux, opens a preview pane beside the panels. It shows the file you click, and follows the cursor. The same key closes it.

![The viewer](images/tutorial/view.jpg)

## Tabs

Each side can have several tabs: **⌘T** on a Mac, **Ctrl+T** on Windows and Linux. Lock one with **⌥⌘L** or **Ctrl+Shift+L**, and it keeps its folder and cannot be closed by accident. Other folders then open in a tab beside it.

![Tabs on Mac and Windows](images/tutorial/tabs.jpg)

## Workspaces

A workspace keeps both panels, with all their tabs, under one name, so you can make one for each project. Press **⌥⌘O** or **Ctrl+Shift+O** and choose **Save as Workspace…**. The same menu opens the others, and **Back to the Tabs Before** returns to what was open. A workspace changes only when you save it.

![Choosing a workspace, and its folders](images/tutorial/workspaces.jpg)

## Archives

Press **Return** on a ZIP, 7z or TAR file, and it opens like any folder. Copy files out of it with **F5**. To make a new archive, select items and press **⌥F5** on a Mac or **Alt+F5** on Windows and Linux. ZIP and 7z can have a password.

![An opened archive, and making a new one](images/tutorial/archive.jpg)

## Find files

**⌘F** or **Ctrl+F** searches by name, by the text inside, by size and by date. From the results you can go straight to a file in its folder. **List All in Panel** shows them all in the active panel, where you can select, copy, move and rename them together.

![Find Files](images/tutorial/find.jpg)

## Compare and synchronise

Open one folder on each side and press **⇧⌘S** or **Ctrl+Shift+Y**. Bifold lists every difference and what it would do. Nothing changes until you press **Synchronise**.

![Compare and Synchronise](images/tutorial/sync.jpg)

## Rename many files

Select the files and press **Ctrl+M**, also on a Mac. Type a pattern, such as `Trip [C]`, where `[C]` counts up. The new names appear before anything is renamed.

![Rename with a pattern](images/tutorial/rename.jpg)

## Servers

A server can be one of your panels. Press **⌘K** or **Ctrl+Shift+K**, or choose Connect to Server… in the Go menu, choose the service and fill in the details. Then copy to and from it with the same keys. Bifold connects with the free program rclone, and offers to download it the first time. Deleting on a server is permanent.

Google Drive, OneDrive and Dropbox are on the list too, but [they have hardly been tested](known-limitations.md#servers-and-cloud-storage).

For Google Drive, a client ID of your own avoids Google’s “rate limit exceeded”. Choose **Get a Client ID…** in the connection window, follow the steps, and load the file that Google gives you.

![Connect to a server](images/tutorial/server.jpg)

## What fills the disk

Choose **Tools › Show What Takes Up Space**. The largest items come first. On a Mac you also see them as a picture.

![What takes up space](images/tutorial/space.jpg)

## Arrange the buttons

Right-click a bar and untick **Lock Buttons**. Drag buttons to a new place, or from one bar to the other. Lock them again when you are happy.

![The toolbar on Mac and Windows](images/tutorial/buttons.jpg)

## Find any command

Press **⇧⌘P** or **Ctrl+Shift+P**, type a few letters, such as `sel al` for Select All, and press Return. Workspaces, favourites and your own commands are in the list too.

## Your own commands

Choose **Tools › Add-ons…** and **Add…**. Give a name, a program and its arguments: `%F` stands for all selected files, `%1` runs the program once for each. The command appears in the Tools menu, and as a button if you like. It runs with your rights, and Bifold cannot undo what it does.

## Continue what was interrupted

If a copy or move stopped in the middle, open **Operation History**, select it and choose **Continue**. After a power failure Bifold offers this when it opens. Files that arrived already are not copied again.

## Misleading names

A red name with a warning sign hides something, such as a program that looks like a document. Rest the pointer on it to read why. **Tools › Check Names and Types** looks through whole folders, and compares names with what the files really contain.

## New versions

Bifold asks once whether it may look for new versions daily. You can also choose **Check for Updates…** yourself: in the **Bifold** menu on a Mac, in **Help** on Windows and Linux. Press **Update**, and Bifold downloads the new version, checks that it comes from the author, and opens again with your tabs. If you installed the `.deb` on Linux, your system does the last step.

## Fonts and colours

**View › Fonts and Colours…** changes the font, its size and the colours of the lists, the preview pane and the viewer. Take a ready-made scheme, such as dark blue and orange, or choose each colour. **Try** shows it at once on Windows and Linux; on a Mac, every change does.

![The lists in dark blue and orange](images/tutorial/colours.jpg)

## Your settings on a USB stick

On Windows and Linux, **Settings › Settings File…** decides where the settings are kept: in your user folder, beside the program, or in another folder. With the portable version on a stick, they are beside the program from the start and travel with it. Connections to servers do not: connect again on the other computer. **Export…** and **Import…** carry settings by hand, also on a Mac (Settings › General).

## Languages

Bifold speaks Chinese (simplified), English, French, German, Hindi, Japanese, Lithuanian, Portuguese, Spanish and Ukrainian. It follows the language of your computer; choose another in **Settings**, and it applies the next time Bifold opens. The translations were made with AI, so please [report](https://github.com/egd-eduardo/bifold/issues) anything that sounds wrong.

![Bifold in German, French and Ukrainian](images/tutorial/languages.jpg)

## Keys

**F1** opens the help: every task step by step, with a search field (in 0.7.0, it shows all keys). All keys are on **⌘/** on a Mac, and on **Shift+F1** on Windows and Linux.

| | Mac | Windows and Linux |
|---|---|---|
| View, edit | F3, F4 or ⌘3, ⌘4 | F3, F4 |
| Copy, move | F5, F6 or ⌘5, ⌘6 | F5, F6 |
| New folder | F7 or ⌘7 | F7 |
| Trash or Recycle Bin | F8 or ⌘8 | F8 or Delete |
| Delete permanently | ⇧⌘⌫ | Shift+Delete |
| Rename one, rename many | F2, Ctrl+M | F2, Ctrl+M |
| Other panel, swap panels | Tab, Ctrl+U | Tab, Ctrl+U |
| Open, enclosing folder | Return, Backspace | Return, Backspace |
| Type a path | ⌘L | Ctrl+L |
| Drives and places | ⌘D | Ctrl+D |
| Select an item, select all | Space, ⌘A | Space, Ctrl+A |
| Select by pattern, deselect | Num +, Num − | Num +, Num − |
| New, close, lock tab | ⌘T, ⌘W, ⌥⌘L | Ctrl+T, Ctrl+W, Ctrl+Shift+L |
| Command palette | ⇧⌘P | Ctrl+Shift+P |
| Undo, redo | ⌘Z, ⇧⌘Z | Ctrl+Z, Ctrl+Y |
| Operation History | ⌥⌘Z | Ctrl+Shift+H |
| Workspaces | ⌥⌘O | Ctrl+Shift+O |
| Create, extract archive | ⌥F5, ⌥F9 | Alt+F5, Alt+F9 |
| Find files | ⌘F | Ctrl+F |
| Compare and synchronise | ⇧⌘S | Ctrl+Shift+Y |
| Connect to server | ⌘K | Ctrl+Shift+K |
| Hidden files | ⇧⌘. | Ctrl+H |
| Settings | F9 or ⌘, | F9 or Ctrl+, |
| Quit | ⌘Q | Alt+F4 |
