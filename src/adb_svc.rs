use std::{
    process::Command,
};
use regex::Regex;
use anyhow::Result;

#[derive(Debug, Clone)]
pub struct DeviceInfo {
    pub serial: String,
    pub status: String,
    pub product: Option<String>,
    pub model: Option<String>,
    pub device: Option<String>,
    pub transport_id: String,
    pub manufacturer: Option<String>,
    pub brand: Option<String>,
    pub board: Option<String>,
    pub name: Option<String>,
}

pub struct AdbService {
    pub bin: String,
}

impl AdbService {
    pub fn new(bin_path: Option<&str>) -> Result<Self> {
        let bin = if let Some(path) = bin_path {
            if path.is_empty() {
                "adb".to_string()
            } else {
                let mut path = path.to_string();
                if !path.ends_with('/') && !path.ends_with('\\') {
                    path.push('/');
                }
                format!("{}adb{}", path, if cfg!(windows) { ".exe" } else { "" })
            }
        } else {
            "adb".to_string()
        };

        let adb = AdbService { bin };
        adb.run_adb("root")?;
        Ok(adb)
    }

    pub fn refresh_device_list(&self) -> Result<Vec<DeviceInfo>> {
        let output = self.run_adb("devices -l")?;
        let mut devices: Vec<DeviceInfo> = Vec::new();
        
        let lines: Vec<&str> = output.lines().collect();
        if lines.len() <= 1 {
            return Ok(devices);
        }

        let re = Regex::new(r"[ \t]+").unwrap();
        
        // Skip the first line "List of devices attached"
        for line in lines.iter().skip(1) {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            
            let cleaned_line = re.replace_all(line, " ");
            let parts: Vec<&str> = cleaned_line.split(' ').collect();
            
            if parts.len() < 6 {
                continue;
            }
            
            let status = parts[1].to_string();
            let mut device_info = DeviceInfo {
                serial: parts[0].to_string(),
                status: status.clone(),
                product: None,
                model: None,
                device: None,
                transport_id: "".to_string(),
                manufacturer: None,
                brand: None,
                board: None,
                name: None,
            };
            
            match status.as_str() {
                "device" | "recovery" => {
                    if parts.len() >= 6 {
                        let transport = parts[5].replace("transport_id:", "");
                        device_info.transport_id = transport.clone();
                        
                        // 获取设备属性
                        if let Ok(manufacturer) = self.run_adb(&format!("-t {} shell getprop ro.product.manufacturer", transport)) {
                            device_info.manufacturer = Some(manufacturer.trim().to_string());
                        }
                        if let Ok(brand) = self.run_adb(&format!("-t {} shell getprop ro.product.brand", transport)) {
                            device_info.brand = Some(brand.trim().to_string());
                        }
                        if let Ok(board) = self.run_adb(&format!("-t {} shell getprop ro.product.board", transport)) {
                            device_info.board = Some(board.trim().to_string());
                        }
                        if let Ok(name) = self.run_adb(&format!("-t {} shell getprop ro.product.name", transport)) {
                            device_info.name = Some(name.trim().to_string());
                        }
                        
                        if parts.len() >= 6 {
                            device_info.product = Some(parts[2].replace("product:", ""));
                            device_info.model = Some(parts[3].replace("model:", ""));
                            device_info.device = Some(parts[4].replace("device:", ""));
                            device_info.transport_id = parts[5].replace("transport_id:", "");
                        }
                    }
                },
                "sideload" | "rescue" => {
                    if parts.len() >= 6 {
                        device_info.product = Some(parts[2].replace("product:", ""));
                        device_info.model = Some(parts[3].replace("model:", ""));
                        device_info.device = Some(parts[4].replace("device:", ""));
                        device_info.transport_id = parts[5].replace("transport_id:", "");
                    }
                },
                "unauthorized" | "offline" => {
                    if parts.len() >= 3 {
                        device_info.transport_id = parts[2].replace("transport_id:", "");
                    }
                },
                _ => {}
            }
            
            devices.push(device_info);
        }
        
        Ok(devices)
    }

    pub fn start_server(&self) -> Result<bool> {
        self.run_adb("start-server").map(|_| true)
    }

    pub fn kill_server(&self) -> Result<bool> {
        self.run_adb("kill-server").map(|_| true)
    }

    pub fn restart_server(&self) -> Result<bool> {
        self.kill_server()?;
        self.start_server()
    }

    pub fn send_input(&self, input_type: &str, args: &str, device: Option<&str>) -> Result<String> {
        let device_arg = device.unwrap_or("");
        self.run_adb(&format!("{} shell input {} {}", device_arg, input_type, args))
    }

    pub fn clear_logcat(&self, device: Option<&str>) -> Result<String> {
        let device_arg = device.unwrap_or("");
        self.run_adb(&format!("{} logcat -c", device_arg))
    }

    pub fn get_current_activity(&self, device: Option<&str>) -> Result<(String, String)> {
        let device_arg = device.unwrap_or("");
        let output = self.run_adb(&format!("{} shell \"dumpsys window | grep mCurrentFocus\"", device_arg))?;
        
        if output.contains("mCurrentFocus=Window") {
            let re = Regex::new(r"Window\{(.*)\}").unwrap();
            if let Some(captures) = re.captures(&output) {
                let window_info = &captures[1];
                let parts: Vec<&str> = window_info.split(' ').collect();
                if let Some(last_part) = parts.last() {
                    let activity_parts: Vec<&str> = last_part.split('/').collect();
                    let package = activity_parts[0].to_string();
                    let activity = if activity_parts.len() > 1 {
                        activity_parts[1].to_string()
                    } else {
                        String::new()
                    };
                    return Ok((package, activity));
                }
            }
        }
        
        Ok((String::new(), String::new()))
    }

    pub fn get_device_id(&self, device: Option<&str>, transport: bool) -> String {
        match device {
            Some(d) if !d.is_empty() => {
                if transport {
                    format!("-t {} ", d)
                } else {
                    format!("-s {} ", d)
                }
            },
            _ => String::new(),
        }
    }

    pub fn run_adb(&self, command: &str) -> Result<String> {
        let output = Command::new("adb")
            .args(command.split_whitespace())
            .output()?;
        
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).to_string())
        } else {
            Err(anyhow::anyhow!(String::from_utf8_lossy(&output.stderr).to_string()))
        }
    }
}
