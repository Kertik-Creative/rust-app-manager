use serde::{Deserialize, Serialize};

/// A pending driver update reported by Windows Update Agent (`Type='Driver'`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriverUpdate {
    pub update_id: String,
    pub title: String,
    #[serde(default)]
    pub driver_class: String,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub ver_date: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub is_downloaded: bool,
    #[serde(default)]
    pub reboot_required: bool,
}

/// An installed signed hardware driver from `Win32_PnPSignedDriver`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledDriver {
    pub device_name: String,
    #[serde(default)]
    pub device_class: String,
    #[serde(default)]
    pub manufacturer: String,
    #[serde(default)]
    pub driver_version: String,
    #[serde(default)]
    pub driver_date: String,
}

impl DriverUpdate {
    pub fn short_badge(&self) -> &'static str {
        let low = format!("{} {}", self.title, self.driver_class).to_ascii_lowercase();
        if low.contains("bluetooth") || low.contains("wireless") || low.contains("wi-fi") || low.contains("ethernet") || low.contains("net") || low.contains("lan") {
            "NET"
        } else if low.contains("audio") || low.contains("sound") || low.contains("media") {
            "AUD"
        } else if low.contains("usb") {
            "USB"
        } else if low.contains("display") || low.contains("graphics") || low.contains("nvidia") || low.contains("radeon") || low.contains("geforce") {
            "GPU"
        } else {
            "DRV"
        }
    }

    pub fn badge_accent_argb(&self) -> u32 {
        match self.short_badge() {
            "GPU" => 0xFF16_A34A,
            "NET" => 0xFF02_84C7,
            "AUD" => 0xFF7C_3AED,
            "USB" => 0xFFEA_580C,
            _ => 0xFF47_5569,
        }
    }
}

/// Parses JSON output from the Windows Update Agent driver search script.
/// Handles empty string, single JSON object, or JSON array.
pub fn parse_driver_updates_json(raw: &str) -> Result<Vec<DriverUpdate>, String> {
    let trimmed = raw.trim().trim_start_matches('\u{feff}');
    if trimmed.is_empty() || trimmed == "[]" || trimmed == "null" {
        return Ok(Vec::new());
    }
    if trimmed.starts_with('{') {
        let single: DriverUpdate = serde_json::from_str(trimmed)
            .map_err(|e| format!("Failed to parse driver update JSON: {e}"))?;
        return Ok(vec![single]);
    }
    serde_json::from_str::<Vec<DriverUpdate>>(trimmed)
        .map_err(|e| format!("Failed to parse driver updates JSON: {e}"))
}

/// Parses JSON output from the `Win32_PnPSignedDriver` inventory script.
pub fn parse_installed_drivers_json(raw: &str) -> Result<Vec<InstalledDriver>, String> {
    let trimmed = raw.trim().trim_start_matches('\u{feff}');
    if trimmed.is_empty() || trimmed == "[]" || trimmed == "null" {
        return Ok(Vec::new());
    }
    if trimmed.starts_with('{') {
        let single: InstalledDriver = serde_json::from_str(trimmed)
            .map_err(|e| format!("Failed to parse installed driver JSON: {e}"))?;
        return Ok(vec![single]);
    }
    serde_json::from_str::<Vec<InstalledDriver>>(trimmed)
        .map_err(|e| format!("Failed to parse installed drivers JSON: {e}"))
}

/// PowerShell script that queries Windows Update Agent for pending driver updates.
pub fn build_search_drivers_script(online: bool) -> String {
    let online_lit = if online { "$true" } else { "$false" };
    format!(
        r#"$ErrorActionPreference = 'Stop'
$s = New-Object -ComObject Microsoft.Update.Session
$sr = $s.CreateUpdateSearcher()
$sr.Online = {online_lit}
$res = $sr.Search("IsInstalled=0 and Type='Driver'")
$items = @()
foreach ($u in $res.Updates) {{
  $dt = ''
  if ($u.DriverVerDate) {{ $dt = ([datetime]$u.DriverVerDate).ToString('yyyy-MM-dd') }}
  $items += [pscustomobject]@{{
    update_id = [string]$u.Identity.UpdateID
    title = [string]$u.Title
    driver_class = [string]$u.DriverClass
    provider = [string]$u.DriverProvider
    ver_date = $dt
    model = [string]$u.DriverModel
    is_downloaded = [bool]$u.IsDownloaded
    reboot_required = [bool]$u.RebootRequired
  }}
}}
if ($items.Count -eq 0) {{ '[]' }} else {{ ConvertTo-Json -InputObject @($items) -Compress -Depth 3 }}"#
    )
}

/// PowerShell script that lists key installed signed hardware drivers.
pub fn build_installed_drivers_script() -> String {
    r#"$ErrorActionPreference = 'SilentlyContinue'
$classes = @('DISPLAY','NET','MEDIA','BLUETOOTH','USB','SCSIADAPTER','HDC')
$rows = Get-CimInstance Win32_PnPSignedDriver |
  Where-Object { $_.DeviceName -and $_.DriverVersion -and $classes -contains $_.DeviceClass } |
  Sort-Object DeviceClass, DeviceName -Unique |
  Select-Object -First 40 |
  ForEach-Object {
    $dt = ''
    if ($_.DriverDate) { $dt = ([datetime]$_.DriverDate).ToString('yyyy-MM-dd') }
    [pscustomobject]@{
      device_name = [string]$_.DeviceName
      device_class = [string]$_.DeviceClass
      manufacturer = [string]$_.Manufacturer
      driver_version = [string]$_.DriverVersion
      driver_date = $dt
    }
  }
if (-not $rows) { '[]' } else { ConvertTo-Json -InputObject @($rows) -Compress -Depth 3 }"#
        .to_string()
}

/// PowerShell script (run elevated via UAC) that downloads and installs a single driver update by `UpdateID`.
/// Writes a plain-text result summary to `result_path` so the unelevated UI can display outcome.
pub fn build_install_driver_script(update_id: &str, result_path: &str) -> String {
    let safe_id = update_id.replace('\'', "''");
    let safe_path = result_path.replace('\'', "''");
    format!(
        r#"$ErrorActionPreference = 'Stop'
$out = '{safe_path}'
try {{
  $s = New-Object -ComObject Microsoft.Update.Session
  $sr = $s.CreateUpdateSearcher()
  $sr.Online = $true
  $res = $sr.Search("IsInstalled=0 and Type='Driver'")
  $target = $null
  foreach ($u in $res.Updates) {{
    if ([string]$u.Identity.UpdateID -eq '{safe_id}') {{ $target = $u; break }}
  }}
  if (-not $target) {{
    Set-Content -Path $out -Value "ERROR: Driver update no longer available (ID {safe_id})." -Encoding UTF8
    exit 2
  }}
  if (-not $target.EulaAccepted) {{ $target.AcceptEula() }}
  $coll = New-Object -ComObject Microsoft.Update.UpdateColl
  [void]$coll.Add($target)
  $dl = $s.CreateUpdateDownloader()
  $dl.Updates = $coll
  $dlRes = $dl.Download()
  if ($dlRes.ResultCode -ne 2 -and $dlRes.ResultCode -ne 3) {{
    Set-Content -Path $out -Value "ERROR: Download failed (ResultCode=$($dlRes.ResultCode))." -Encoding UTF8
    exit 3
  }}
  $inst = $s.CreateUpdateInstaller()
  $inst.Updates = $coll
  $inRes = $inst.Install()
  if ($inRes.ResultCode -eq 2 -or $inRes.ResultCode -eq 3) {{
    $rb = if ($inRes.RebootRequired) {{ 'REBOOT=1' }} else {{ 'REBOOT=0' }}
    Set-Content -Path $out -Value "OK: ResultCode=$($inRes.ResultCode) $rb" -Encoding UTF8
    exit 0
  }} else {{
    Set-Content -Path $out -Value "ERROR: Install failed (ResultCode=$($inRes.ResultCode))." -Encoding UTF8
    exit 4
  }}
}} catch {{
  Set-Content -Path $out -Value ("ERROR: " + $_.Exception.Message) -Encoding UTF8
  exit 1
}}"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_single_and_multiple_driver_updates() {
        let single = r#"{"update_id":"abc-123","title":"Realtek Semiconductor Corp. - Bluetooth - 1.6.1015.3018","driver_class":"OtherHardware","provider":"Realtek","ver_date":"2021-04-01","model":"BT","is_downloaded":false,"reboot_required":false}"#;
        let parsed = parse_driver_updates_json(single).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].short_badge(), "NET");
        assert_eq!(parsed[0].ver_date, "2021-04-01");

        assert!(parse_driver_updates_json("[]").unwrap().is_empty());
        assert!(parse_driver_updates_json("  ").unwrap().is_empty());
    }

    #[test]
    fn parses_installed_drivers_array() {
        let json = r#"[{"device_name":"Realtek High Definition Audio","device_class":"MEDIA","manufacturer":"Realtek","driver_version":"6.0.1.7841","driver_date":"2016-06-03"}]"#;
        let rows = parse_installed_drivers_json(json).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].device_class, "MEDIA");
        assert_eq!(rows[0].driver_version, "6.0.1.7841");
    }

    #[test]
    fn classifies_badges_correctly() {
        let mk = |title: &str| DriverUpdate {
            update_id: "x".into(),
            title: title.into(),
            driver_class: String::new(),
            provider: String::new(),
            ver_date: String::new(),
            model: String::new(),
            is_downloaded: false,
            reboot_required: false,
        };
        assert_eq!(mk("NVIDIA - Display - 32.0.15.6094").short_badge(), "GPU");
        assert_eq!(mk("Realtek - USB - 10.0.16299.31241").short_badge(), "USB");
        assert_eq!(mk("Intel - Bluetooth - 23.80").short_badge(), "NET");
        assert_eq!(mk("Realtek - Audio - 6.0.9500").short_badge(), "AUD");
    }
}
