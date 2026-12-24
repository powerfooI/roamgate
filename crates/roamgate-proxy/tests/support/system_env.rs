/// What a child of a cleared environment still needs from the system: on
/// Windows, Winsock reads `SystemRoot` (without it, every socket fails with
/// error 10106); nothing elsewhere.
#[allow(dead_code)] // tests that run on unix only use none
pub fn system_env() -> Vec<(&'static str, std::ffi::OsString)> {
    if !cfg!(windows) {
        return Vec::new();
    }
    ["SystemRoot", "windir", "SystemDrive"]
        .into_iter()
        .filter_map(|name| std::env::var_os(name).map(|value| (name, value)))
        .collect()
}
