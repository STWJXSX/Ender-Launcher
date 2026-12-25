//! Lo que depende del sistema: avisos y preferencia de movimiento.
use std::process::{Command, Stdio};

fn run(c: &mut Command) -> Option<String> {
    let o = ender_core::launch::quiet(c).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}
pub fn notify(text: &str) {
    if cfg!(windows) {
        // El texto viaja por variable de entorno: nunca se interpreta como código.
        let ps = "[Windows.UI.Notifications.ToastNotificationManager,Windows.UI.Notifications,ContentType=WindowsRuntime]|Out-Null;$x=[Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent(1);$t=$x.GetElementsByTagName('text');$t.Item(0).AppendChild($x.CreateTextNode('Ender Launcher'))|Out-Null;$t.Item(1).AppendChild($x.CreateTextNode($env:ENDER_TEXT))|Out-Null;[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('Ender Launcher').Show([Windows.UI.Notifications.ToastNotification]::new($x))";
        let _ = run(Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", ps]).env("ENDER_TEXT", text));
    } else {
        let _ = run(Command::new("notify-send").args(["-a", "Ender Launcher", "-i", "ender-launcher", "--", "Ender Launcher", text]));
    }
}
/// Nombre de la fuente monoespaciada del sistema.
pub fn mono_font() -> String {
    if cfg!(windows) {
        return "Consolas".into();
    }
    let f = run(Command::new("fc-match").args(["-f", "%{family[0]}", "monospace"])).unwrap_or_default();
    if f.is_empty() { "DejaVu Sans Mono".into() } else { f }
}
/// ¿Pide el sistema menos animaciones?
#[cfg(windows)]
pub fn wants_stillness() -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SystemParametersInfoW(action: u32, param: u32, out: *mut std::ffi::c_void, flags: u32) -> i32;
    }
    const SPI_GETCLIENTAREAANIMATION: u32 = 0x1042;
    let mut on: i32 = 1;
    // SAFETY: la llamada escribe un BOOL en `on`, que vive hasta el final.
    let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) };
    ok != 0 && on == 0
}
#[cfg(not(windows))]
pub fn wants_stillness() -> bool {
    let kde = directories_config().and_then(|d| std::fs::read_to_string(d.join("kdeglobals")).ok());
    if let Some(v) = kde.as_deref().and_then(|k| k.lines().find_map(|l| l.strip_prefix("AnimationDurationFactor="))) {
        return v.trim().parse::<f32>().is_ok_and(|v| v == 0.0);
    }
    run(Command::new("gsettings").args(["get", "org.gnome.desktop.interface", "enable-animations"])).is_some_and(|v| v == "false")
}
#[cfg(not(windows))]
fn directories_config() -> Option<std::path::PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".config")))
}
