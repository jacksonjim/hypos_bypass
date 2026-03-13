use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::time::Duration;

use aes::Aes128;
use cbc::{
    cipher::{KeyIvInit, BlockDecryptMut},
    Decryptor,
};
use base64::{Engine as _, engine::general_purpose};
use chrono;
use hex::encode as hex_encode;
use hmac::{Hmac, Mac};
use regex::Regex;
use reqwest::header;
use serde::{Deserialize, Serialize};
use sha1::Sha1;
use urlencoding;

mod adb_svc;

// 定义CBC模式解密器类型
type Aes128CbcDec = Decryptor<Aes128>;

// 全局配置
const USE_GLOBAL: bool = false;
const VERSION: &str = "1.0";

// API 端点
fn get_api_base() -> &'static str {
    if USE_GLOBAL {
        "https://unlock.update.intl.miui.com/v1/"
    } else {
        "https://unlock.update.miui.com/v1/"
    }
}

// 加密参数
const SIGN_KEY: &str = "10f29ff413c89c8de02349cb3eb9a5f510f29ff413c89c8de02349cb3eb9a5f5";
const DATA_PASS: &str = "20nr1aobv2xi8ax4";
const DATA_IV: &str = "0102030405060708";

/// 格式化日志输出
fn logf(message: &str, level: &str, prefix: &str) {
    let level_text = match level {
        "I" => "INFO",
        "W" => "WARN",
        "E" => "ERROR",
        _ => "INFO",
    };
    
    let timestamp = chrono::Local::now().format("[%Y-%m-%d] [%H:%M:%S]");
    println!("{} [{}] {} {}", timestamp, level_text, prefix, message);
}

#[derive(Debug, Serialize, Deserialize, Clone)]
struct DeviceInfo {
    serial: String,
    transport_id: String,
    product: Option<String>,
    model: Option<String>,
    device: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
struct UnlockRequestData {
    #[serde(rename = "rom_version")]
    rom_version: String,
    #[serde(rename = "device")]
    device: String,
    #[serde(rename = "os", default)]
    os: String,
    #[serde(rename = "product", default)]
    product: String,
    #[serde(rename = "miui_version", default)]
    miui_version: String,
    #[serde(rename = "token", default)]
    token: String,
    #[serde(rename = "clientId", default)]
    client_id: String,
    #[serde(rename = "code", default)]
    code: String,
    #[serde(rename = "cloudsp_nonce", default)]
    cloudsp_nonce: String,
    #[serde(rename = "cloudsp_fid", default)]
    cloudsp_fid: String,
    #[serde(rename = "cloudp_sign", default)]
    cloudp_sign: String,
    #[serde(rename = "cloudsp_devId", default)]
    cloudsp_dev_id: String,
    #[serde(rename = "cloudsp_userId", default)]
    cloudsp_user_id: String,
    #[serde(rename = "heartbeat_mode", default)]
    heartbeat_mode: String,
    #[serde(rename = "imsi1", default)]
    imsi1: String,
    #[serde(rename = "userId", default)]
    user_id: String,
    #[serde(rename = "cloudsp_cpuId", default)]
    cloudsp_cpu_id: String,
    #[serde(rename = "cloudsp_product", default)]
    cloudsp_product: String,
    #[serde(rename = "error_code", default)]
    error_code: i32,
}

#[derive(Debug, Serialize, Deserialize)]
struct UnlockResponse {
    code: i32,
    data: Option<HashMap<String, String>>,
    #[serde(rename = "descEN")]
    desc_en: Option<String>,
}


/// 执行ADB命令
fn run_adb_command(args: &[&str]) -> Result<String, String> {
    let adb = adb_svc::AdbService::new(None).map_err(|e| e.to_string())?;
    let command = args.join(" ");
    adb.run_adb(&command).map_err(|e| e.to_string())
}

/// 获取连接的设备列表
fn get_connected_devices() -> Result<Vec<DeviceInfo>, String> {
    let output = run_adb_command(&["devices", "-l"])?;
    
    let mut devices = Vec::new();
    let re = Regex::new(r"(?P<serial>\S+)\s+device\s+.*transport_id=(?P<transport>\d+)").unwrap();
    
    for line in output.lines() {
        if let Some(caps) = re.captures(line) {
            devices.push(DeviceInfo {
                serial: caps["serial"].to_string(),
                transport_id: caps["transport"].to_string(),
                product: None,
                model: None,
                device: None,
            });
        }
    }
    
    Ok(devices)
}

/// 等待单个设备连接
fn wait_for_single_device() -> Result<adb_svc::DeviceInfo, String> {
    let adb = adb_svc::AdbService::new(None).map_err(|e| e.to_string())?;
    
    loop {
        match adb.refresh_device_list() {
            Ok(devices) => {
                match devices.len() {
                    0 => {
                        logf("Waiting for device connection...", "I", "-");
                        std::thread::sleep(Duration::from_secs(1));
                    },
                    1 => return Ok(devices[0].clone()),
                    _ => {
                        logf(&format!("Only one device is allowed to connect, disconnect others to continue. Current number of devices: {}", devices.len()), "I", "-");
                        std::thread::sleep(Duration::from_secs(1));
                    }
                }
            },
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// 解密数据 (AES-128-CBC with PKCS7 padding)
fn decrypt_data(encrypted_data: &str) -> Result<String, String> {
    let encrypted_bytes = general_purpose::STANDARD
        .decode(encrypted_data)
        .map_err(|e| format!("Failed to decode base64: {}", e))?;

    let key = DATA_PASS.as_bytes();
    let iv = DATA_IV.as_bytes();
    
    let cipher = Aes128CbcDec::new_from_slices(key, iv)
        .map_err(|e| format!("Failed to create cipher: {}", e))?;
    
    let mut buf = encrypted_bytes.clone();
    let decrypted = cipher
        .decrypt_padded_mut::<cbc::cipher::block_padding::Pkcs7>(&mut buf)
        .map_err(|e| format!("Decryption failed: {}", e))?;
    
    String::from_utf8(decrypted.to_vec())
        .map_err(|e| format!("UTF-8 conversion failed: {}", e))
}

/// 签名数据 (HMAC-SHA1)
fn sign_data(data: &str) -> String {
    let key = hex::decode(SIGN_KEY).expect("Invalid hex key");
    let mut hmac = hmac::Hmac::<sha1::Sha1>::new_from_slice(&key)
        .expect("HMAC can take key of any size");
    
    // 根据PHP代码，签名消息格式应该为：POST\n/v1/unlock/applyBind\ndata={data}&sid=miui_sec_android
    let message = format!("POST\n/v1/unlock/applyBind\ndata={}&sid=miui_sec_android", data);
    
    logf(&format!("Signing message: {}", message), "I", "-");
    
    hmac.update(message.as_bytes());
    
    let result = hmac.finalize().into_bytes();
    let signature = hex_encode(result).to_lowercase();
    
    logf(&format!("Signature result: {}", signature), "I", "-");
    
    signature
}

/// 发送解锁请求
async fn send_unlock_request(data: &str, signature: &str, cookies: &str) -> Result<UnlockResponse, reqwest::Error> {
    let client = reqwest::Client::new();
    let url = format!("{}unlock/applyBind", get_api_base());
    
    logf(&format!("Request URL: {}", url), "I", "-");
    
    let mut headers = header::HeaderMap::new();
    headers.insert(header::COOKIE, header::HeaderValue::from_str(cookies).unwrap());
    headers.insert(header::CONTENT_TYPE, header::HeaderValue::from_static("application/x-www-form-urlencoded; charset=UTF-8"));
    headers.insert("Accept-Encoding", header::HeaderValue::from_static("identity"));
    headers.insert("User-Agent", header::HeaderValue::from_static("Dalvik/2.1.0 (Linux; U; Android 12; M2101K9C Build/SKQ1.211006.001)"));
    
    // 构建请求体
    let params = format!("data={}&sid=miui_sec_android&sign={}", 
                         data, 
                         signature);
    
    logf(&format!("Request body: {}", params), "I", "-");
    
    client.post(&url)
        .headers(headers)
        .header("Content-Length", params.len())
        .body(params)
        .send()
        .await?
        .json::<UnlockResponse>()
        .await
}

/// 监控logcat输出
fn monitor_logcat(device: &DeviceInfo) -> Result<(String, String), String> {
    let mut args = String::new();
    let mut headers = String::new();
    
    let adb = adb_svc::AdbService::new(None).map_err(|e| e.to_string())?;
    
    let mut cmd = Command::new("adb")
        .args(&["-s", &device.serial, "logcat", "-s", "CloudDeviceStatus:V"])
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to start logcat: {}", e))?;
    
    let stdout = cmd.stdout.as_mut().ok_or("Failed to capture stdout")?;
    let reader = BufReader::new(stdout);
    
    // 启用移动数据
    adb.run_adb(&format!("-s {} shell svc data enable", device.serial)).map_err(|e| e.to_string())?;
    
    // 打开开发者选项
    let _ = adb.run_adb(&format!("-s {} shell am start -a android.settings.APPLICATION_DEVELOPMENT_SETTINGS", device.serial));
    
    logf("Now you can bind account in the developer options.", "I", "*");
    
    for line in reader.lines() {
        let line = line.map_err(|e| format!("Failed to read logcat line: {}", e))?;
        
        if line.contains("CloudDeviceStatus: args:") {
            args = line.split("args:").nth(1).unwrap_or("").trim().to_string();
            // 禁用移动数据以强制使用我们的请求
            let _ = adb.run_adb(&format!("-s {} shell svc data disable", device.serial));
        }
        
        if line.contains("CloudDeviceStatus: headers:") {
            headers = line.split("headers:").nth(1).unwrap_or("").trim().to_string();
            logf("Account bind request found! Let's block it.", "I", "-");
            break;
        }
    }
    
    // 重新启用移动数据
    adb.run_adb(&format!("-s {} shell svc data enable", device.serial)).map_err(|e| e.to_string())?;
    
    Ok((args, headers))
}

/// 处理响应
fn handle_response(response: UnlockResponse) {
    match response.code {
        0 => {
            if let Some(data) = response.data {
                if let Some(user_id) = data.get("userId") {
                    logf(&format!("Target account: {}", user_id), "I", "-");
                }
            }
            logf("Account bound successfully, wait time can be viewed in the unlock tool.", "I", "-");
        },
        401 => logf("Account credentials have expired, re-login to your account in your phone. (401)", "W", "!"),
        20086 => logf("Device credentials expired. (20086)", "W", "!"),
        30001 => logf("Binding failed, this device has been forced to verify the account qualification by Xiaomi. (30001)", "W", "!"),
        86015 => logf("Fail to bind account, invalid device signature. (86015)", "W", "!"),
        _ => {
            if let Some(desc) = response.desc_en {
                logf(&format!("{} ({})", desc, response.code), "W", "!");
            } else {
                logf(&format!("Unknown error occurred ({})", response.code), "W", "!");
            }
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), anyhow::Error> {
    // 初始化日志系统并设置默认日志级别
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    
    // 打印banner
    logf("************************************", "I", "");
    logf("* Xiaomi HyperOS BootLoader Bypass *", "I", "");
    logf(&format!("* By NekoYuzu          Version {} *", VERSION), "I", "");
    logf("************************************", "I", "");
    logf("GitHub: https://github.com/MlgmXyysd", "I", "");
    logf("XDA: https://xdaforums.com/m/mlgmxyysd.8430637", "I", "");
    logf("X (Twitter): https://x.com/realMlgmXyysd", "I", "");
    logf("PayPal: https://paypal.me/MlgmXyysd", "I", "");
    logf("My Blog: https://www.neko.ink/", "I", "");
    logf("************************************", "I", "");
    
    logf("Starting ADB server...", "I", "-");
    
    // 等待设备连接
    let device_info = wait_for_single_device().map_err(|e| anyhow::anyhow!(e))?;
    let device = DeviceInfo {
        serial: device_info.serial.clone(),
        transport_id: device_info.transport_id.clone(),
        product: device_info.product.clone(),
        model: device_info.model.clone(),
        device: device_info.device.clone(),
    };
    logf(&format!("Processing device {} ({})...", device.serial, device.transport_id), "I", "-");
    
    // 创建ADB服务实例
    let adb = adb_svc::AdbService::new(None).map_err(|e| anyhow::anyhow!(e))?;
    
    // 清除logcat
    let _ = adb.clear_logcat(Some(&device.serial)).map_err(|e| e.to_string());
    
    // 监控logcat获取请求数据
    let (args, headers) = monitor_logcat(&device).map_err(|e| anyhow::anyhow!(e))?;
    
    logf("Refactoring parameters...", "I", "-");
    
    // 解密参数
    let decrypted_args = decrypt_data(&args).map_err(|e| anyhow::anyhow!(e))?;
    let decrypted_headers = decrypt_data(&headers).map_err(|e| anyhow::anyhow!(e))?;
    
    logf(&format!("Decrypted args: {}", decrypted_args), "I", "-");
    logf(&format!("Decrypted headers: {}", decrypted_headers), "I", "-");
    
    // 提取cookies
    let cookie_re = Regex::new(r"Cookie=\[(.*?)\]").unwrap();
    let cookies = cookie_re.captures(&decrypted_headers)
        .and_then(|caps| caps.get(1))
        .map(|m| m.as_str().trim())
        .unwrap_or("");
    
    // 解析原始数据并创建简化版本
    let original_data: UnlockRequestData = serde_json::from_str(&decrypted_args)
        .map_err(|e| anyhow::anyhow!(format!("JSON parsing error: {} - Data: {}", e, decrypted_args)))?;
    
    logf(&format!("Original rom_version: {}", original_data.rom_version), "I", "-");
    
    // 创建简化版本的数据，只包含必要字段
    let mut simplified_data = original_data.clone();
    simplified_data.rom_version = simplified_data.rom_version.replace("V816", "V14");
    
    // 如果没有V816，则尝试其他可能的替换
    if !simplified_data.rom_version.contains("V14") && simplified_data.rom_version.contains("V") {
        // 对于HyperOS，将V12或类似版本替换为V14
        let parts: Vec<&str> = simplified_data.rom_version.split('.').collect();
        if parts.len() >= 2 {
            simplified_data.rom_version = format!("V14{}", simplified_data.rom_version[parts[0].len()..].to_string());
        }
    }
    
    // 只保留必要字段的简化版本
    let request_data = serde_json::json!({
        "rom_version": simplified_data.rom_version,
        "device": simplified_data.device,
        "product": simplified_data.product,
        "cloudsp_nonce": simplified_data.cloudsp_nonce,
        "cloudsp_fid": simplified_data.cloudsp_fid,
        "cloudp_sign": simplified_data.cloudp_sign,
        "cloudsp_devId": simplified_data.cloudsp_dev_id,
        "cloudsp_userId": simplified_data.cloudsp_user_id,
        "heartbeat_mode": simplified_data.heartbeat_mode,
        "imsi1": simplified_data.imsi1,
        "userId": simplified_data.user_id,
        "cloudsp_cpuId": simplified_data.cloudsp_cpu_id,
        "cloudsp_product": simplified_data.cloudsp_product,
        "error_code": simplified_data.error_code
    });
    
    let modified_data = serde_json::to_string(&request_data)
        .map_err(|e| anyhow::anyhow!(e))?;
    
    logf(&format!("Modified rom_version: {}", simplified_data.rom_version), "I", "-");
    logf(&format!("Modified data: {}", modified_data), "I", "-");
    logf(&format!("Extracted cookies: {}", cookies), "I", "-");
    
    // 签名基于修改后的数据，与PHP版本保持一致
    let signature = sign_data(&modified_data);
    
    logf("Sending POST request...", "I", "-");
    
    // 发送请求
    match send_unlock_request(&modified_data, &signature, cookies).await {
        Ok(response) => handle_response(response),
        Err(e) => {
            logf(&format!("Failed to send request: {}", e), "E", "!");
            anyhow::bail!("Request failed: {}", e);
        }
    }
    
    Ok(())
}