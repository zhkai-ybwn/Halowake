use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};
use tauri::{State, Manager, WebviewWindow};
use super::read_windows::{ReadWindows, Target};

#[derive(Default)]
pub struct AppLaunchState {
    pub initial_file: Mutex<Option<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkdownFileInfo {
    pub path: String,
    pub name: String,
    pub content: String,
    pub truncated: bool,
    pub size: u64,
    pub modified_at: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkdownFileMetadata {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub modified_at: Option<u64>,
}

pub(crate) fn clean_path_string(path: &Path) -> String {
    let raw = path.to_string_lossy().to_string();
    raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string()
}

fn has_protection_marker(bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return false;
    }
    // 1. 亿赛通 / CDG TSGF magic header or other corporate DLP tags
    if bytes.len() >= 4
        && (&bytes[0..4] == b"TSGF" || &bytes[0..4] == b"CDG " || &bytes[0..4] == b"ESAF")
    {
        return true;
    }
    if bytes.starts_with(b"<![CDATA[") && bytes.len() > 30 {
        if bytes[9..25]
            .iter()
            .all(|b| b.is_ascii_hexdigit() || *b == b'=' || *b == b'/')
        {
            return true;
        }
    }
    false
}

fn is_likely_encrypted_bytes(bytes: &[u8]) -> bool {
    if has_protection_marker(bytes) { return true; }
    // Binary ciphertext check: Markdown text files shouldn't have null bytes or heavy control characters
    let sample_len = bytes.len().min(512);
    if sample_len > 0 {
        if bytes[..sample_len].contains(&0) {
            return true;
        }
        let binary_ctrl_count = bytes[..sample_len]
            .iter()
            .filter(|&&b| (b < 9 && b != 0) || (b > 13 && b < 32))
            .count();
        if binary_ctrl_count > sample_len / 15 {
            return true;
        }
    }
    false
}

fn checked_bytes(result: std::io::Result<Vec<u8>>, text: bool) -> Result<Vec<u8>, String> {
    let bytes = result.map_err(|error| match error.kind() {
        std::io::ErrorKind::PermissionDenied => "文件访问被拒绝，已停止读取。".to_string(),
        _ => format!("读取文件失败: {error}"),
    })?;
    let blocked = if text {
        is_likely_encrypted_bytes(&bytes)
    } else {
        has_protection_marker(&bytes)
    };
    if blocked {
        return Err("文件受保护或内容无法确认为文本，已停止读取。".to_string());
    }
    Ok(bytes)
}

pub(crate) fn read_checked_file(path: &Path, text: bool) -> Result<Vec<u8>, String> {
    checked_bytes(fs::read(path), text)
}

fn decode_bytes(bytes: &[u8]) -> Result<String, String> {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Ok(text.to_owned());
    }
    let (text, _, errors) = encoding_rs::GB18030.decode(bytes);
    if errors { return Err("文件内容无法可靠解码，已停止预览。".into()); }
    Ok(text.into_owned())
}

#[tauri::command]
pub async fn read_markdown_file(window: WebviewWindow, file_path: String) -> Result<MarkdownFileInfo, String> {
    window.state::<ReadWindows>().check(window.label(), &Target::Markdown { file_path: file_path.clone() })?;
    static READ_SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let permit = READ_SLOTS.acquire().await.map_err(|_| "预览已关闭")?;
    let info = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        read_preview(file_path)
    }).await.map_err(|_| "读取预览失败")??;
    if window.label() == "markdown-preview" {
        window.state::<ReadWindows>().check(window.label(), &Target::Markdown { file_path: info.path.clone() })?;
        let _ = window.set_title(&format!("Halowake - {}", info.name));
    }
    Ok(info)
}

#[cfg(test)]
async fn read_markdown_file_checked(file_path: String) -> Result<MarkdownFileInfo, String> {
    read_preview(file_path)
}

const MAX_PREVIEW_BYTES: usize = 1024 * 1024;

fn read_preview(file_path: String) -> Result<MarkdownFileInfo, String> {
    use std::io::Read;
    let trimmed = file_path.trim();
    if trimmed.is_empty() {
        return Err("文件路径为空".to_string());
    }

    let target = Path::new(trimmed);
    if !target.exists() || !target.is_file() {
        return Err(format!("文件不存在或不是有效文件: {}", trimmed));
    }

    let canonical = target.canonicalize().map_err(|e| format!("无法确认文件路径: {e}"))?;
    let clean_path = clean_path_string(&canonical);
    let name = canonical
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| trimmed.to_string());

    let mut bytes = checked_bytes(fs::File::open(&canonical).and_then(|file| {
        let mut bytes = Vec::new();
        file.take((MAX_PREVIEW_BYTES + 1) as u64).read_to_end(&mut bytes)?;
        Ok(bytes)
    }), true)?;
    let truncated = bytes.len() > MAX_PREVIEW_BYTES;
    bytes.truncate(MAX_PREVIEW_BYTES);
    if truncated {
        if let Err(error) = std::str::from_utf8(&bytes) {
            if error.error_len().is_none() { bytes.truncate(error.valid_up_to()); }
        }
    }
    let content = decode_bytes(&bytes).or_else(|error| {
        if truncated {
            for skip in 1..=3 {
                if let Ok(text) = decode_bytes(&bytes[..bytes.len() - skip]) { return Ok(text); }
            }
        }
        Err(error)
    })?;
    let final_size = bytes.len() as u64;
    let meta = fs::metadata(&canonical).ok();
    let size = meta.as_ref().map(|m| m.len()).unwrap_or(final_size);
    let modified_at = meta
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64);

    Ok(MarkdownFileInfo {
        path: clean_path,
        name,
        content,
        truncated,
        size,
        modified_at,
    })
}

#[tauri::command]
pub async fn get_markdown_file_metadata(window: WebviewWindow, file_path: String) -> Result<MarkdownFileMetadata, String> {
    window.state::<ReadWindows>().check(window.label(), &Target::Markdown { file_path: file_path.clone() })?;
    get_markdown_file_metadata_checked(file_path).await
}

async fn get_markdown_file_metadata_checked(file_path: String) -> Result<MarkdownFileMetadata, String> {
    let trimmed = file_path.trim();
    if trimmed.is_empty() {
        return Err("文件路径为空".to_string());
    }

    let target = Path::new(trimmed);
    if !target.exists() || !target.is_file() {
        return Err(format!("文件不存在: {}", trimmed));
    }

    let canonical = target.canonicalize().map_err(|e| format!("无法确认文件路径: {e}"))?;
    let clean_path = clean_path_string(&canonical);
    let name = canonical
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| trimmed.to_string());

    let meta = fs::metadata(&canonical)
        .map_err(|e| format!("获取文件元信息失败 ({}): {}", clean_path, e))?;

    let size = meta.len();
    let modified_at = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64);

    Ok(MarkdownFileMetadata {
        path: clean_path,
        name,
        size,
        modified_at,
    })
}

#[tauri::command]
pub fn get_initial_markdown_file(state: State<'_, AppLaunchState>) -> Option<String> {
    state
        .initial_file
        .lock()
        .ok()
        .and_then(|mut guard| guard.take())
}

#[tauri::command]
pub async fn open_markdown_in_editor(file_path: String) -> Result<(), String> {
    let trimmed = file_path.trim();
    if trimmed.is_empty() {
        return Err("文件路径为空".to_string());
    }

    let target = Path::new(trimmed);
    if !target.exists() {
        return Err(format!("文件不存在: {}", trimmed));
    }

    // Do not hand a file rejected by the preview policy to an external process.
    if read_preview(trimmed.to_string())?.truncated {
        return Err("MARKDOWN_PREVIEW_LIMIT".into());
    }
    let mut command = if cfg!(target_os = "windows") {
        Command::new("explorer")
    } else if cfg!(target_os = "macos") {
        Command::new("open")
    } else {
        Command::new("xdg-open")
    };

    command
        .arg(target)
        .spawn()
        .map_err(|e| format!("启动外部编辑器失败 ({}): {}", trimmed, e))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[tokio::test]
    async fn bounded_markdown_handles_multibyte_boundary_and_retains_file_size() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("large.md");
        for length in [4096, 1024 * 1024, 8 * 1024 * 1024] {
            fs::write(&file, "a".repeat(length)).unwrap();
            let info = read_markdown_file_checked(file.display().to_string()).await.unwrap();
            assert_eq!(info.size, length as u64);
            assert_eq!(info.content.len(), length.min(1024 * 1024));
        }
        fs::write(&file, format!("{}中文", "x".repeat(1024 * 1024 - 1))).unwrap();
        let info = read_markdown_file_checked(file.display().to_string()).await.unwrap();
        assert_eq!(info.content, "x".repeat(1024 * 1024 - 1));
        fs::write(&file, format!("TSGF{}", "x".repeat(1024 * 1024))).unwrap();
        assert!(read_markdown_file_checked(file.display().to_string()).await.is_err());
    }

    #[tokio::test]
    async fn test_read_markdown_file() {
        let temp_dir = std::env::temp_dir();
        let file_path = temp_dir.join("test_halowake_preview.md");
        let mut f = fs::File::create(&file_path).unwrap();
        writeln!(f, "# Halowake Markdown Test\n\nHello world").unwrap();

        let res = read_markdown_file_checked(file_path.to_string_lossy().to_string())
            .await
            .unwrap();
        assert_eq!(res.name, "test_halowake_preview.md");
        assert!(res.content.contains("# Halowake Markdown Test"));
        assert!(res.size > 0);
        assert!(res.modified_at.is_some());

        let meta = get_markdown_file_metadata_checked(file_path.to_string_lossy().to_string())
            .await
            .unwrap();
        assert_eq!(meta.name, "test_halowake_preview.md");
        assert_eq!(meta.size, res.size);

        let _ = fs::remove_file(file_path);
    }

    #[tokio::test]
    async fn invalid_markdown_is_never_rendered_as_lossy_text() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("document.md");
        fs::write(&path, [0xff]).unwrap();
        assert!(read_markdown_file_checked(path.display().to_string()).await.is_err());
        assert!(read_markdown_file_checked(tmp.path().join("missing.md").display().to_string()).await.is_err());
    }

    #[test]
    fn checked_reads_stop_at_denial_and_protection_markers() {
        let denied = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        assert!(checked_bytes(Err(denied), true).unwrap_err().contains("拒绝"));
        for text in [true, false] {
            assert!(checked_bytes(Ok(b"TSGF synthetic".to_vec()), text).is_err());
        }
        assert_eq!(decode_bytes(&[0xd6, 0xd0]).unwrap(), "中");
        assert_eq!(checked_bytes(Ok(vec![1, 0]), false).unwrap(), vec![1, 0]);
    }

    #[test]
    fn detects_protected_or_binary_markdown() {
        assert!(!is_likely_encrypted_bytes(b"# Plain Markdown\n\nHello"));
        assert!(is_likely_encrypted_bytes(b"TSGF encrypted payload"));
        assert!(is_likely_encrypted_bytes(b"plain\0binary payload"));
    }
}
