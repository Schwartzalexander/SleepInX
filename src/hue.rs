//! Local Hue Sync desktop remote control (not the Hue HDMI Sync Box API).
use serde_json::{Value, json};
use std::{net::{Ipv4Addr, SocketAddr, TcpStream}, time::{Duration, Instant}};
use tungstenite::{Message, WebSocket};

fn state(value: &Value) -> Option<bool> {
    if value.get("event")?.as_str()? != "app_state_update" { return None; }
    match value.pointer("/data/state").or_else(|| value.get("state"))?.as_str()? {
        "syncing" => Some(true),
        "bridge_connected" => Some(false),
        _ => None,
    }
}

fn read_state(socket: &mut WebSocket<TcpStream>) -> Result<bool, String> {
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        socket.get_mut().set_read_timeout(Some(deadline.saturating_duration_since(Instant::now())))
            .map_err(|e| e.to_string())?;
        let message = socket.read().map_err(|e| format!("Hue Sync antwortet nicht: {e}"))?;
        if let Message::Text(text) = message {
            let value: Value = serde_json::from_str(text.as_str()).map_err(|e| e.to_string())?;
            if let Some(active) = state(&value) { return Ok(active); }
            if value.to_string().contains("bridge_disconnected") {
                return Err("Hue Sync ist nicht mit der Hue Bridge verbunden.".into());
            }
        }
    }
    Err("Hue Sync hat keinen bestätigten Zustand geliefert.".into())
}

pub fn set_sync(enable: bool) -> Result<bool, String> {
    let path = std::env::var_os("APPDATA").map(std::path::PathBuf::from)
        .ok_or("Windows-AppData-Verzeichnis fehlt.")?.join("HueSync/config.json");
    let config: Value = serde_json::from_slice(&std::fs::read(path)
        .map_err(|_| "Hue Sync Desktop wurde nicht gefunden.")?).map_err(|e| e.to_string())?;
    if config.pointer("/App/PublicControlEnabled").and_then(Value::as_bool) != Some(true) {
        return Err("Bitte in Hue Sync unter Einstellungen > Allgemein > App-Konnektivität die Fernsteuerung aktivieren. Sleep In X verändert diese Einstellung nicht selbst.".into());
    }
    let port = config.pointer("/App/PublicControlPort").and_then(Value::as_u64)
        .and_then(|n| u16::try_from(n).ok()).filter(|n| *n != 0).unwrap_or(24851);
    let tcp = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, port)), Duration::from_secs(2))
        .map_err(|e| format!("Hue Sync ist nicht erreichbar. Läuft die App mit aktivierter Fernsteuerung?\n{e}"))?;
    tcp.set_read_timeout(Some(Duration::from_secs(2))).map_err(|e| e.to_string())?;
    tcp.set_write_timeout(Some(Duration::from_secs(2))).map_err(|e| e.to_string())?;
    let (mut socket, _) = tungstenite::client(format!("ws://127.0.0.1:{port}"), tcp).map_err(|e| e.to_string())?;
    let was_active = read_state(&mut socket)?;
    if was_active != enable {
        socket.send(Message::Text(json!({"command": if enable { "start_sync" } else { "stop_sync" }}).to_string().into()))
            .map_err(|e| e.to_string())?;
        if read_state(&mut socket)? != enable {
            return Err("Hue Sync hat den gewünschten Zustand nicht bestätigt.".into());
        }
    }
    let _ = socket.close(None);
    Ok(was_active)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interprets_remote_states() {
        assert_eq!(state(&json!({"event":"app_state_update","data":{"state":"syncing"}})), Some(true));
        assert_eq!(state(&json!({"event":"app_state_update","data":{"state":"bridge_connected"}})), Some(false));
        assert_eq!(state(&json!({"event":"other","data":{"state":"syncing"}})), None);
    }
    #[test]
    #[ignore = "requires running Hue Sync with remote control enabled; briefly pauses light sync"]
    fn live_pause_and_restore() {
        let was_active = set_sync(false).expect("pause failed");
        if was_active { set_sync(true).expect("restore failed"); }
    }
}
