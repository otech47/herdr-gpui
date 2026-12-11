use super::*;

const ID: &str = "0123456789abcdef0123456789abcdef";

#[test]
fn a_saved_device_names_its_screen_address() -> anyhow::Result<()> {
    let config = Config::parse(&format!(
        "[devices.{ID}]\nscreen = ' vnc://studio.example '"
    ))?;
    assert_eq!(
        config
            .device_screen(&format!("ssh:{ID}"))
            .map(url::Url::as_str),
        Some("vnc://studio.example")
    );
    // This computer, explicit sockets, unlisted devices and a bare profile
    // ID have no screen to open.
    for endpoint in [
        "local",
        "socket",
        ID,
        "ssh:fedcba9876543210fedcba9876543210",
    ] {
        assert_eq!(config.device_screen(endpoint), None, "{endpoint}");
    }
    Ok(())
}

#[test]
fn a_screen_that_is_not_an_address_is_a_config_error() {
    assert!(Config::parse(&format!("[devices.{ID}]\nscreen = 'studio'")).is_err());
}
