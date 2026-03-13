<#
.SYNOPSIS
    Xiaomi HyperOS BootLoader Bypass (PowerShell 实现版)
.DESCRIPTION
    完全按照 MlgmXyysd 的 bypass.php 逻辑实现的 PowerShell 版本
    严格遵循 https://github.com/MlgmXyysd/Xiaomi-HyperOS-BootLoader-Bypass
#>

# 配置参数
$global:useGlobal = $false
$global:api = if ($useGlobal) { "https://unlock.update.intl.miui.com/v1/" } else { "https://unlock.update.miui.com/v1/" }
$global:sign_key = "10f29ff413c89c8de02349cb3eb9a5f510f29ff413c89c8de02349cb3eb9a5f5"
$global:data_pass = "20nr1aobv2xi8ax4"
$global:data_iv = "0102030405060708"
$global:version = "1.0"

# 初始化 ADB
function Initialize-ADB {
    $adbPath = Get-Command adb -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source
    if (-not $adbPath) {
        Write-Log "ADB 未找到，正在尝试下载..." -Color Y -Type WARN
        
        # 检查当前目录是否已有platform-tools
        $platformToolsPath = ".\platform-tools"
        $adbPath = "$platformToolsPath\adb.exe"
        
        if (-not (Test-Path $adbPath)) {
            try {
                Write-Log "正在从 https://dl.google.com/android/repository/platform-tools-latest-windows.zip 下载ADB..." -Color Y
                $zipPath = ".\platform-tools-latest-windows.zip"
                
                # 下载文件
                $client = New-Object System.Net.WebClient
                $client.DownloadFile("https://dl.google.com/android/repository/platform-tools-latest-windows.zip", $zipPath)
                Write-Log "下载完成，正在解压..." -Color G
                
                # 解压文件
                Expand-Archive -Path $zipPath -DestinationPath "." -Force
                Remove-Item $zipPath -Force
                
                # 验证解压后的文件
                if (-not (Test-Path $adbPath)) {
                    Write-Error "解压后未找到 ADB 工具"
                    exit 1
                }
                
                Write-Log "ADB 工具已成功下载并解压" -Color G
            }
            catch {
                Write-Error "下载或解压 ADB 工具失败: $($_.Exception.Message)"
                exit 1
            }
        }
        else {
            Write-Log "找到本地ADB工具: $adbPath" -Color G
        }
    }
    return $adbPath
}

# 格式化日志输出
function Write-Log {
    param(
        [string]$Message,
        [string]$Color = "White",
        [string]$Prefix = "-",
        [string]$Type = "INFO"
    )

    $timestamp = Get-Date -Format "[yyyy-MM-dd] [HH:mm:ss]"
    $colorMap = @{
        "G" = "Green"
        "R" = "Red"
        "Y" = "Yellow"
    }

    $selectedColor = if ($colorMap.ContainsKey($Color)) { $colorMap[$Color] } else { "White" }
    Write-Host "$timestamp [$Type] $Prefix " -NoNewline
    Write-Host $Message -ForegroundColor $selectedColor
}

# HTTP 请求封装
function Invoke-SecureRequest {
    param(
        [string]$Url,
        [string]$Method = "GET",
        [hashtable]$Body = @{},
        [hashtable]$Headers = @{},
        [bool]$UseForm = $false
    )

    try {
        $requestParams = @{
            Uri = $Url
            Method = $Method
            SkipCertificateCheck = $true
        }

        if ($Headers.Count -gt 0) {
            $requestParams.Headers = $Headers
        }

        if ($Body.Count -gt 0) {
            if ($UseForm) {
                # 构建表单数据
                $formData = ($Body.GetEnumerator() | ForEach-Object { "$($_.Key)=$([System.Net.WebUtility]::UrlEncode($_.Value))" }) -join "&"
                $requestParams.Body = $formData
                $requestParams.ContentType = "application/x-www-form-urlencoded"
            } else {
                $requestParams.Body = $Body
            }
        }

        $response = Invoke-WebRequest @requestParams
        $statusCode = $response.StatusCode
        
        # 尝试解析JSON响应
        try {
            $content = $response.Content | ConvertFrom-Json
        } catch {
            $content = $response.Content
        }
        
        return @{
            StatusCode = $statusCode
            Content = $content
            Headers = $response.Headers
        }
    }
    catch {
        Write-Log "HTTP请求失败: $($_.Exception.Message)" -Color R -Type ERROR
        return $null
    }
}

# 数据签名
function Get-DataSignature {
    param([string]$Data)
    
    $hmac = New-Object System.Security.Cryptography.HMACSHA1
    $keyBytes = [Text.Encoding]::UTF8.GetBytes($global:sign_key)
    $hmac.Key = $keyBytes
    $signData = "POST`n/v1/unlock/applyBind`ndata=" + $Data + "&sid=miui_sec_android"
    $dataBytes = [Text.Encoding]::UTF8.GetBytes($signData)
    $hash = $hmac.ComputeHash($dataBytes)
    return [BitConverter]::ToString($hash).Replace("-", "").ToLower()
}

# AES 解密
function Unprotect-Data {
    param([string]$EncryptedData)

    try {
        $aes = New-Object System.Security.Cryptography.AesManaged
        $aes.Mode = [System.Security.Cryptography.CipherMode]::CBC
        $aes.Padding = [System.Security.Cryptography.PaddingMode]::PKCS7
        $aes.Key = [Text.Encoding]::UTF8.GetBytes($global:data_pass)
        $aes.IV = [Text.Encoding]::UTF8.GetBytes($global:data_iv)

        $decryptor = $aes.CreateDecryptor()
        $encryptedBytes = [Convert]::FromBase64String($EncryptedData)
        $decryptedBytes = $decryptor.TransformFinalBlock($encryptedBytes, 0, $encryptedBytes.Length)
        return [Text.Encoding]::UTF8.GetString($decryptedBytes)
    }
    catch {
        Write-Log "解密失败: $($_.Exception.Message)" -Color R -Type ERROR
        return $null
    }
}

# 主逻辑流程
function Start-BypassProcess {
    # 显示Banner
    Write-Log "************************************" -Color G
    Write-Log "* Xiaomi HyperOS BootLoader Bypass *" -Color G
    Write-Log "* By NekoYuzu          Version $global:version *" -Color G
    Write-Log "************************************" -Color G
    Write-Log "GitHub: https://github.com/MlgmXyysd" -Color G
    Write-Log "XDA: https://xdaforums.com/m/mlgmxyysd.8430637" -Color G
    Write-Log "X (Twitter): https://x.com/realMlgmXyysd" -Color G
    Write-Log "PayPal: https://paypal.me/MlgmXyysd" -Color G
    Write-Log "My Blog: https://www.neko.ink/" -Color G
    Write-Log "************************************" -Color G

    $adb = Initialize-ADB

    Write-Log "Starting ADB server..." -Color G
    & $adb start-server | Out-Null

    # 等待设备连接
    Write-Log "正在检测ADB设备..."
    $device = Wait-ForSingleDevice $adb
    Write-Log "正在处理设备 $($device.Serial)($($device.TransportId))..." -Color G

    # 准备设备环境
    Initialize-DeviceEnvironment $adb $device.Serial

    # 监控logcat获取请求参数
    $requestData = Watch-LogcatForRequest $adb $device.Serial
    if (-not $requestData) {
        Write-Log "未能捕获解锁请求参数" -Color R
        exit 1
    }

    # 处理并发送请求
    Invoke-UnlockRequest $requestData.Args $requestData.Headers
}

# 设备监控逻辑
function Watch-LogcatForRequest {
    param($adb, $deviceId)

    Write-Log "正在监控解锁绑定请求..."
    
    # 清除之前的logcat
    & $adb -s $deviceId logcat -c | Out-Null
    
    $logProcess = Start-Process $adb -ArgumentList "-s $deviceId logcat *:S CloudDeviceStatus:V" -RedirectStandardOutput ".\logcat.txt" -PassThru -NoNewWindow
    $startTime = Get-Date
    $timeout = New-TimeSpan -Seconds 60
    $argsData = $null
    $headersData = $null

    try {
        while (((Get-Date) - $startTime) -lt $timeout) {
            if (Test-Path ".\logcat.txt") {
                $logContent = Get-Content ".\logcat.txt" -Tail 50 -ErrorAction SilentlyContinue
                
                foreach ($line in $logContent) {
                    if ($line -match "CloudDeviceStatus: args:(.*)") {
                        $argsData = $matches[1].Trim()
                        & $adb -s $deviceId shell svc data disable | Out-Null
                    }
                    elseif ($line -match "CloudDeviceStatus: headers:(.*)") {
                        $headersData = $matches[1].Trim()
                        Write-Log "Account bind request found! Let's block it." -Color Y
                        $logProcess | Stop-Process -Force
                        Start-Sleep -Milliseconds 500
                        return @{
                            Args = $argsData
                            Headers = $headersData
                        }
                    }
                }
            }
            Start-Sleep -Milliseconds 500
        }
    }
    finally {
        if ($logProcess -and (-not $logProcess.HasExited)) {
            $logProcess | Stop-Process -Force
        }
        Remove-Item ".\logcat.txt" -ErrorAction SilentlyContinue
    }

    return $null
}

# 执行解锁请求
function Invoke-UnlockRequest {
    param($encryptedArgs, $encryptedHeaders)

    Write-Log "Refactoring parameters..." -Color G
    Write-Log "解密请求参数..."
    
    $decryptedArgs = Unprotect-Data $encryptedArgs
    if (-not $decryptedArgs) {
        Write-Log "解密请求参数失败" -Color R
        exit 1
    }
    
    $argsJson = $decryptedArgs | ConvertFrom-Json
    
    Write-Log "解密请求头..."
    $decryptedHeaders = Unprotect-Data $encryptedHeaders
    if (-not $decryptedHeaders) {
        Write-Log "解密请求头失败" -Color R
        exit 1
    }

    # 修改ROM版本标识 (V816 -> V14)
    Write-Log "修改ROM版本标识..."
    $argsJson.rom_version = $argsJson.rom_version -replace "V816", "V14"
    $requestData = $argsJson | ConvertTo-Json -Compress
    
    Write-Log "签名数据..."
    $signature = Get-DataSignature $requestData

    # 提取Cookie
    $cookies = ""
    if ($decryptedHeaders -match "Cookie=\[(.*)\]") {
        $cookies = $matches[1].Trim()
    }

    Write-Log "Sending POST request..."
    $response = Invoke-SecureRequest -Url ($global:api + "unlock/applyBind") -Method POST -Body @{
        data = $requestData
        sid = "miui_sec_android"
        sign = $signature
    } -Headers @{
        "Cookie" = $cookies
        "Content-Type" = "application/x-www-form-urlencoded"
    } -UseForm $true

    if (-not $response) {
        Write-Log "请求发送失败" -Color R
        exit 1
    }

    # 重新启用数据连接
    $adb = Initialize-ADB
    & $adb shell svc data enable | Out-Null

    # 处理响应结果
    switch ($response.Content.code) {
        0 { 
            Write-Log "Target account: $($response.Content.data.userId)" -Color G
            Write-Log "Account bound successfully, wait time can be viewed in the unlock tool." -Color G
        }
        401 { Write-Log "Account credentials have expired, re-login to your account in your phone. (401)" -Color Y }
        20086 { Write-Log "Device credentials expired. (20086)" -Color Y }
        30001 { Write-Log "Binding failed, this device has been forced to verify the account qualification by Xiaomi. (30001)" -Color Y }
        86015 { Write-Log "Fail to bind account, invalid device signature. (86015)" -Color Y }
        default { Write-Log "$($response.Content.descEN) ($($response.Content.code))" -Color Y }
    }
}

# 辅助函数
function Wait-ForSingleDevice {
    param($adb)
    
    while ($true) {
        $devicesOutput = & $adb devices -l
        $devices = @()
        
        foreach ($line in $devicesOutput) {
            if ($line -match "(\S+)\s+device\s+.*transport_id:(\d+)") {
                $devices += @{
                    Serial = $matches[1]
                    TransportId = $matches[2]
                }
            }
        }
        
        $count = $devices.Count
        
        if ($count -eq 1) {
            return $devices[0]
        }
        elseif ($count -eq 0) {
            Write-Log "Waiting for device connection..."
        }
        else {
            Write-Log "Only one device is allowed to connect, disconnect others to continue. Current number of devices: $count"
        }
        
        Start-Sleep -Seconds 1
    }
}

function Initialize-DeviceEnvironment {
    param($adb, $deviceId)
    
    & $adb -s $deviceId shell svc data enable | Out-Null
    & $adb -s $deviceId logcat -c | Out-Null
    
    # 检查当前Activity
    $currentActivity = & $adb -s $deviceId shell "dumpsys window | grep mCurrentFocus"
    
    if (-not ($currentActivity -match "com.android.settings")) {
        if (-not ($currentActivity -match "NotificationShade")) {
            & $adb -s $deviceId shell am start -a android.settings.APPLICATION_DEVELOPMENT_SETTINGS | Out-Null
        }
    } else {
        if (-not ($currentActivity -match "com.android.settings.bootloader.BootloaderStatusActivity")) {
            & $adb -s $deviceId shell am start -a android.settings.APPLICATION_DEVELOPMENT_SETTINGS | Out-Null
        }
    }
    
    Write-Log "Now you can bind account in the developer options." -Color Y -Prefix "*"
}

# 执行主流程
Start-BypassProcess