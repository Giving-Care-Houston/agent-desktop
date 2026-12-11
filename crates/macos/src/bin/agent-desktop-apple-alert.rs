fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(agent_desktop_macos::apple_alert_main(&args));
}
