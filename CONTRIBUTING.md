# Contributing

Bug reports, ideas and pull requests are welcome.

- For anything large, open an issue first so we can agree on the approach.
- Keep file handling in `engine/core`, with a test for each new behaviour. The interface only asks and shows.
- Anything that can lose data needs a test for the way it fails: cancelled, disk full, already exists, no permission.
- Tests work in temporary folders only. Never call delete on a real path.
- Run the tests in [docs/building.md](docs/building.md).
- Priorities, in order: data safety, user experience, performance, native integration.
- A new or changed text needs its translations in `engine/core/languages`. `cargo test -p bifold-core --test languages` names what is missing.
- To add a language, copy one of the files there, translate the right-hand side, and add a line to `LANGUAGES` in `engine/core/src/i18n.rs`. `BIFOLD_LANGUAGE=fr` starts Bifold in a language without changing the settings.
- New dependencies need a permissive licence and a reason.
- Do not bring in code, icons or text from proprietary file managers.

Contributions are licensed under the Apache License 2.0. Be kind; assume good intentions.
