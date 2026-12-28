use super::*;

#[test]
fn jarvis_reads_its_addresses_in_order_and_stays_out_without_them() -> anyhow::Result<()> {
    let config = Config::parse(
        "[jarvis]\nurls = [' http://first.example:8787 ', 'https://second.example']\n",
    )?;
    let urls: Vec<_> = config.jarvis.iter().map(url::Url::as_str).collect();
    assert_eq!(
        urls,
        ["http://first.example:8787/", "https://second.example/"]
    );
    assert!(Config::parse("")?.jarvis.is_empty());
    assert!(Config::parse("[jarvis]\n")?.jarvis.is_empty());
    Ok(())
}

#[test]
fn jarvis_needs_web_addresses_and_few_of_them() {
    for (url, why) in [
        ("file:///etc/hosts", "not a web page"),
        ("jarvis", "no scheme"),
        ("", "no address"),
    ] {
        let text = format!("[jarvis]\nurls = ['{url}']\n");
        assert!(Config::parse(&text).is_err(), "{why}");
    }
    let many = format!("[jarvis]\nurls = [{}]\n", "'http://a.example',".repeat(5));
    assert!(Config::parse(&many).is_err(), "too many");
}
