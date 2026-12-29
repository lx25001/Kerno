use crate::protocol::DeviceRecord;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Constant-time byte comparison to prevent timing side-channel leaks on Bearer tokens.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub struct AuthManager {
    master_token: String,
    devices_file: PathBuf,
    devices: Mutex<HashMap<String, DeviceRecord>>,
    seen_nonces: Mutex<HashMap<String, u64>>,
}

impl AuthManager {
    pub fn new(master_token: String, data_dir: &Path) -> Result<Self, String> {
        if master_token.trim().len() < 12 {
            return Err("KERNO_SYNC_TOKEN 长度必须至少 12 个字符".into());
        }
        fs::create_dir_all(data_dir).map_err(|e| format!("创建鉴权目录失败: {e}"))?;
        let devices_file = data_dir.join("devices.json");
        let devices = if devices_file.exists() {
            let raw = fs::read_to_string(&devices_file)
                .map_err(|e| format!("读取设备注册表失败: {e}"))?;
            serde_json::from_str::<HashMap<String, DeviceRecord>>(&raw).unwrap_or_default()
        } else {
            HashMap::new()
        };
        Ok(Self {
            master_token,
            devices_file,
            devices: Mutex::new(devices),
            seen_nonces: Mutex::new(HashMap::new()),
        })
    }

    /// Replay protection: when `X-Kerno-Timestamp` & `X-Kerno-Nonce` headers are supplied,
    /// verifies the timestamp is within ±5 minutes and rejects any replayed nonce.
    pub fn check_replay(
        &self,
        ts_header: Option<&str>,
        nonce_header: Option<&str>,
    ) -> Result<(), String> {
        let (Some(ts_raw), Some(nonce)) = (ts_header, nonce_header) else {
            return Ok(());
        };
        let ts_ms: u64 = ts_raw
            .trim()
            .parse()
            .map_err(|_| "无效的 X-Kerno-Timestamp".to_string())?;
        let now = now_ms();
        let window_ms: u64 = 5 * 60 * 1000;
        if ts_ms.abs_diff(now) > window_ms {
            return Err("请求时间戳超出允许窗口（±5 分钟）".into());
        }
        let clean_nonce = nonce.trim();
        if clean_nonce.len() < 8 || clean_nonce.len() > 128 {
            return Err("无效的 X-Kerno-Nonce".into());
        }
        let mut guard = self
            .seen_nonces
            .lock()
            .map_err(|_| "重放保护锁异常".to_string())?;
        // Prune expired nonces
        guard.retain(|_, seen_at| now.saturating_sub(*seen_at) <= window_ms);
        if guard.contains_key(clean_nonce) {
            return Err("检测到重放请求 (replayed nonce)".into());
        }
        guard.insert(clean_nonce.to_string(), now);
        Ok(())
    }

    pub fn list_devices(&self) -> Result<Vec<DeviceRecord>, String> {
        let guard = self.devices.lock().map_err(|_| "设备锁异常".to_string())?;
        let mut list: Vec<DeviceRecord> = guard.values().cloned().collect();
        list.sort_by_key(|d| std::cmp::Reverse(d.last_seen_ms));
        Ok(list)
    }

    pub fn verify_bearer(&self, auth_header: Option<&str>) -> bool {
        let Some(header) = auth_header else {
            return false;
        };
        let Some(token) = header.strip_prefix("Bearer ").map(str::trim) else {
            return false;
        };
        constant_time_eq(token.as_bytes(), self.master_token.as_bytes())
    }

    pub fn verify_device_allowed(&self, device_id: &str) -> Result<(), String> {
        if device_id.trim().is_empty() {
            return Err("缺少 device_id".into());
        }
        let guard = self.devices.lock().map_err(|_| "设备锁异常".to_string())?;
        if let Some(rec) = guard.get(device_id)
            && rec.revoked
        {
            return Err("该设备已被撤销同步权限".into());
        }
        Ok(())
    }

    pub fn register_device(
        &self,
        device_id: String,
        device_name: String,
    ) -> Result<DeviceRecord, String> {
        if device_id.trim().is_empty() || device_id.len() > 128 {
            return Err("无效的 device_id".into());
        }
        let now = now_ms();
        let mut guard = self.devices.lock().map_err(|_| "设备锁异常".to_string())?;
        let rec = guard
            .entry(device_id.clone())
            .and_modify(|existing| {
                existing.device_name = device_name.clone();
                existing.last_seen_ms = now;
            })
            .or_insert_with(|| DeviceRecord {
                device_id,
                device_name,
                revoked: false,
                registered_at_ms: now,
                last_seen_ms: now,
            })
            .clone();
        self.persist_locked(&guard)?;
        Ok(rec)
    }

    pub fn revoke_device(&self, device_id: &str) -> Result<(), String> {
        let mut guard = self.devices.lock().map_err(|_| "设备锁异常".to_string())?;
        if let Some(rec) = guard.get_mut(device_id) {
            rec.revoked = true;
            rec.last_seen_ms = now_ms();
        } else {
            guard.insert(
                device_id.to_string(),
                DeviceRecord {
                    device_id: device_id.to_string(),
                    device_name: "revoked".into(),
                    revoked: true,
                    registered_at_ms: now_ms(),
                    last_seen_ms: now_ms(),
                },
            );
        }
        self.persist_locked(&guard)
    }

    pub fn restore_device(&self, device_id: &str) -> Result<(), String> {
        let mut guard = self.devices.lock().map_err(|_| "设备锁异常".to_string())?;
        if let Some(rec) = guard.get_mut(device_id) {
            rec.revoked = false;
            rec.last_seen_ms = now_ms();
            self.persist_locked(&guard)
        } else {
            Err("未找到指定设备".into())
        }
    }

    fn persist_locked(&self, guard: &HashMap<String, DeviceRecord>) -> Result<(), String> {
        let json =
            serde_json::to_string_pretty(guard).map_err(|e| format!("序列化设备表失败: {e}"))?;
        let tmp = self.devices_file.with_extension("json.tmp");
        fs::write(&tmp, json).map_err(|e| format!("写入设备表失败: {e}"))?;
        fs::rename(&tmp, &self.devices_file).map_err(|e| format!("原子替换设备表失败: {e}"))
    }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}
