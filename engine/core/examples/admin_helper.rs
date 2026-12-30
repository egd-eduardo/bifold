//! The helper of `bifold_core::admin` on its own, for the tests.
fn main() {
    #[cfg(unix)]
    std::process::exit(bifold_core::admin::serve().unwrap_or(2));
}
