fn main() -> anyhow::Result<()> {
    claude_code_proxy::cli::run(std::env::args_os())
}
