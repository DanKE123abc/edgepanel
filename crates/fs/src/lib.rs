use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use edgepanel_core::{AppError, AppResult, validate_abs_path};
use encoding_rs::{BIG5, GB18030, GBK, UTF_8};
use serde::{Deserialize, Serialize};

const MAX_EDIT_BYTES: u64 = 4 * 1024 * 1024; // 4 MiB

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub size: u64,
    pub mtime: i64,
    pub mode: String,
    pub owner: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileBody {
    pub path: String,
    pub data: String,
    pub encoding: String,
    pub has_bom: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecycleItem {
    pub id: String,
    pub name: String,
    pub origin_path: String,
    pub is_dir: bool,
    pub size: u64,
    pub deleted_at: String,
}

fn require_abs(path: &str) -> AppResult<PathBuf> {
    #[cfg(unix)]
    {
        let clean = validate_abs_path(path)
            .ok_or_else(|| AppError::BadRequest("无效的绝对路径".into()))?;
        Ok(PathBuf::from(clean))
    }
    #[cfg(not(unix))]
    {
        if path.is_empty() || path.chars().any(|c| (c as u32) < 32 || c as u32 == 127) {
            return Err(AppError::BadRequest("无效的绝对路径".into()));
        }
        let p = PathBuf::from(path);
        if p.is_absolute() {
            Ok(p)
        } else {
            let clean = validate_abs_path(path)
                .ok_or_else(|| AppError::BadRequest("无效的绝对路径".into()))?;
            Ok(PathBuf::from(clean))
        }
    }
}

fn entry_meta(path: &Path) -> Option<FileEntry> {
    let sym_meta = fs::symlink_metadata(path).ok()?;
    let is_symlink = sym_meta.file_type().is_symlink();
    let meta = fs::metadata(path).unwrap_or(sym_meta);
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    #[cfg(unix)]
    let (mode, owner) = {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        (
            format!("{:04o}", meta.permissions().mode() & 0o7777),
            format!("{}:{}", meta.uid(), meta.gid()),
        )
    };
    #[cfg(not(unix))]
    let (mode, owner) = (
        if meta.is_dir() { "0755" } else { "0644" }.to_string(),
        "root:root".to_string(),
    );

    Some(FileEntry {
        name: path.file_name()?.to_string_lossy().into_owned(),
        path: path.to_string_lossy().into_owned(),
        is_dir: meta.is_dir(),
        is_symlink,
        size: if meta.is_dir() { 0 } else { meta.len() },
        mtime,
        mode,
        owner,
    })
}

pub fn list_dir(path: &str, search: &str) -> AppResult<(String, Vec<FileEntry>)> {
    list_dir_recursive(path, search, false, 500)
}

pub fn list_dir_recursive(
    path: &str,
    search: &str,
    recursive: bool,
    limit: usize,
) -> AppResult<(String, Vec<FileEntry>)> {
    let dir = require_abs(path)?;
    if !dir.is_dir() {
        return Err(AppError::NotFound(format!("目录不存在: {}", dir.display())));
    }
    let q = search.trim().to_lowercase();
    let mut dirs = Vec::new();
    let mut files = Vec::new();

    if recursive && !q.is_empty() {
        let mut stack = vec![(dir.clone(), 0usize)];
        while let Some((cur, depth)) = stack.pop() {
            if depth > 6 || dirs.len() + files.len() >= limit {
                break;
            }
            let Ok(rd) = fs::read_dir(&cur) else { continue };
            for entry in rd.flatten() {
                let ep = entry.path();
                let Some(info) = entry_meta(&ep) else { continue };
                if info.name.to_lowercase().contains(&q) {
                    if info.is_dir { dirs.push(info.clone()); } else { files.push(info.clone()); }
                }
                if info.is_dir && !info.is_symlink && dirs.len() + files.len() < limit {
                    stack.push((ep, depth + 1));
                }
            }
        }
    } else {
        for entry in fs::read_dir(&dir)? {
            let Ok(entry) = entry else { continue };
            let Some(info) = entry_meta(&entry.path()) else {
                continue;
            };
            if !q.is_empty() && !info.name.to_lowercase().contains(&q) {
                continue;
            }
            if info.is_dir {
                dirs.push(info);
            } else {
                files.push(info);
            }
        }
    }
    dirs.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    files.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    dirs.extend(files);
    Ok((dir.to_string_lossy().into_owned(), dirs))
}

pub fn set_chown(path: &str, owner: &str) -> AppResult<()> {
    let p = require_abs(path)?;
    let spec = owner.trim();
    if spec.is_empty() || !spec.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'-' | b'.')) {
        return Err(AppError::BadRequest("无效的所有者格式（示例 root 或 root:root）".into()));
    }
    #[cfg(unix)]
    {
        let out = std::process::Command::new("chown")
            .args([spec, &p.to_string_lossy()])
            .output()?;
        if !out.status.success() {
            return Err(AppError::BadRequest(
                String::from_utf8_lossy(&out.stderr).trim().to_string(),
            ));
        }
    }
    #[cfg(not(unix))]
    {
        let _ = p;
    }
    Ok(())
}

pub fn read_body(path: &str) -> AppResult<FileBody> {
    let p = require_abs(path)?;
    let meta = fs::metadata(&p).map_err(|_| AppError::NotFound("文件不存在".into()))?;
    if meta.is_dir() {
        return Err(AppError::BadRequest("不能在线编辑目录".into()));
    }
    if meta.len() > MAX_EDIT_BYTES {
        return Err(AppError::BadRequest("不能在线编辑大于 4MB 的文件".into()));
    }
    let raw = fs::read(&p)?;
    if raw.contains(&0) {
        return Err(AppError::BadRequest("请勿在线编辑二进制文件".into()));
    }
    let has_bom = raw.starts_with(&[0xEF, 0xBB, 0xBF]);
    let slice = if has_bom { &raw[3..] } else { &raw[..] };

    let (data, encoding) = if let Ok(s) = std::str::from_utf8(slice) {
        (s.to_string(), "utf-8".to_string())
    } else {
        let (cow, _, had_errors) = GBK.decode(slice);
        if !had_errors {
            (cow.into_owned(), "GBK".to_string())
        } else {
            let (cow, _, had_errors_big5) = BIG5.decode(slice);
            if !had_errors_big5 {
                (cow.into_owned(), "BIG5".to_string())
            } else {
                let (cow, _, _) = GB18030.decode(slice);
                (cow.into_owned(), "GBK".to_string())
            }
        }
    };

    Ok(FileBody {
        path: p.to_string_lossy().into_owned(),
        data,
        encoding,
        has_bom,
    })
}

/// Atomic file write with encoding preservation (write temp sibling, fsync, rename).
pub fn save_body(path: &str, data: &str, encoding: &str, has_bom: bool) -> AppResult<()> {
    let p = require_abs(path)?;
    let meta = fs::metadata(&p).map_err(|_| AppError::NotFound("文件不存在".into()))?;
    if meta.is_dir() {
        return Err(AppError::BadRequest("不能写入目录".into()));
    }
    let enc = match encoding.trim().to_ascii_lowercase().as_str() {
        "gbk" | "gb2312" => GBK,
        "big5" => BIG5,
        _ => UTF_8,
    };
    let (encoded, _, _) = enc.encode(data);
    let parent = p.parent().unwrap_or_else(|| Path::new("/"));
    let tmp_name = format!(
        ".{}.ep_tmp_{}",
        p.file_name().unwrap_or_default().to_string_lossy(),
        edgepanel_core::security::random_token(4)
    );
    let tmp_path = parent.join(tmp_name);
    {
        let mut f = File::create(&tmp_path)?;
        if enc == UTF_8 && has_bom {
            f.write_all(&[0xEF, 0xBB, 0xBF])?;
        }
        f.write_all(&encoded)?;
        f.sync_all()?;
    }
    let _ = fs::set_permissions(&tmp_path, meta.permissions());
    fs::rename(&tmp_path, &p)?;
    Ok(())
}

pub fn create_file(path: &str) -> AppResult<()> {
    let p = require_abs(path)?;
    if p.exists() {
        return Err(AppError::Conflict("文件已存在".into()));
    }
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent)?;
    }
    File::create(p)?;
    Ok(())
}

pub fn create_dir(path: &str) -> AppResult<()> {
    let p = require_abs(path)?;
    fs::create_dir_all(p)?;
    Ok(())
}

pub fn rename_path(from: &str, to: &str) -> AppResult<()> {
    let src = require_abs(from)?;
    let dst = require_abs(to)?;
    if !src.exists() {
        return Err(AppError::NotFound("源文件不存在".into()));
    }
    fs::rename(src, dst)?;
    Ok(())
}

pub fn copy_path(from: &str, to: &str) -> AppResult<()> {
    let src = require_abs(from)?;
    let dst = require_abs(to)?;
    if !src.exists() {
        return Err(AppError::NotFound("源文件不存在".into()));
    }
    if src.is_dir() {
        copy_dir_recursive(&src, &dst)?;
    } else {
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(src, dst)?;
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> AppResult<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let target = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

pub fn set_chmod(path: &str, mode_octal: &str) -> AppResult<()> {
    let p = require_abs(path)?;
    let mode_str = mode_octal.trim();
    if mode_str.len() < 3 || mode_str.len() > 4 || !mode_str.bytes().all(|b| (b'0'..=b'7').contains(&b)) {
        return Err(AppError::BadRequest("权限值仅支持 3~4 位八进制数字".into()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let val = u32::from_str_radix(mode_str, 8)
            .map_err(|_| AppError::BadRequest("权限解析失败".into()))?;
        fs::set_permissions(&p, fs::Permissions::from_mode(val))?;
    }
    #[cfg(not(unix))]
    {
        let _ = p;
    }
    Ok(())
}

pub fn delete_or_recycle(path: &str, recycle_dir: &Path, use_recycle: bool) -> AppResult<()> {
    let p = require_abs(path)?;
    if p == Path::new("/") {
        return Err(AppError::Forbidden("禁止删除根目录".into()));
    }
    if !p.exists() && fs::symlink_metadata(&p).is_err() {
        return Err(AppError::NotFound("目标不存在".into()));
    }
    if !use_recycle {
        if p.is_dir() {
            fs::remove_dir_all(&p)?;
        } else {
            fs::remove_file(&p)?;
        }
        return Ok(());
    }

    fs::create_dir_all(recycle_dir)?;
    let meta = fs::symlink_metadata(&p)?;
    let is_dir = meta.is_dir();
    let size = if is_dir { 0 } else { meta.len() };
    let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let id = edgepanel_core::security::random_token(8);
    let stored = recycle_dir.join(&id);
    if fs::rename(&p, &stored).is_err() {
        copy_path(&p.to_string_lossy(), &stored.to_string_lossy())?;
        if is_dir {
            fs::remove_dir_all(&p)?;
        } else {
            fs::remove_file(&p)?;
        }
    }
    let item = RecycleItem {
        id: id.clone(),
        name,
        origin_path: p.to_string_lossy().into_owned(),
        is_dir,
        size,
        deleted_at: edgepanel_core::now_str(),
    };
    let meta_path = recycle_dir.join(format!("{id}.meta.json"));
    fs::write(meta_path, serde_json::to_string(&item).unwrap_or_default())?;
    Ok(())
}

pub fn list_recycle(recycle_dir: &Path) -> AppResult<Vec<RecycleItem>> {
    if !recycle_dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut items = Vec::new();
    for entry in fs::read_dir(recycle_dir)? {
        let Ok(entry) = entry else { continue };
        let fname = entry.file_name().to_string_lossy().into_owned();
        if !fname.ends_with(".meta.json") {
            continue;
        }
        if let Ok(txt) = fs::read_to_string(entry.path())
            && let Ok(item) = serde_json::from_str::<RecycleItem>(&txt)
        {
            items.push(item);
        }
    }
    items.sort_by(|a, b| b.deleted_at.cmp(&a.deleted_at));
    Ok(items)
}

pub fn restore_recycle(recycle_dir: &Path, id: &str) -> AppResult<()> {
    if !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(AppError::BadRequest("无效的回收站 ID".into()));
    }
    let meta_path = recycle_dir.join(format!("{id}.meta.json"));
    let txt = fs::read_to_string(&meta_path).map_err(|_| AppError::NotFound("记录不存在".into()))?;
    let item: RecycleItem = serde_json::from_str(&txt)
        .map_err(|_| AppError::Internal("元数据损坏".into()))?;
    let stored = recycle_dir.join(id);
    let dst = require_abs(&item.origin_path)?;
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    if fs::rename(&stored, &dst).is_err() {
        copy_path(&stored.to_string_lossy(), &dst.to_string_lossy())?;
        if stored.is_dir() {
            fs::remove_dir_all(&stored)?;
        } else {
            fs::remove_file(&stored)?;
        }
    }
    let _ = fs::remove_file(meta_path);
    Ok(())
}

pub fn empty_recycle(recycle_dir: &Path) -> AppResult<()> {
    if !recycle_dir.is_dir() {
        return Ok(());
    }
    for entry in fs::read_dir(recycle_dir)? {
        let Ok(entry) = entry else { continue };
        let p = entry.path();
        if p.is_dir() {
            let _ = fs::remove_dir_all(p);
        } else {
            let _ = fs::remove_file(p);
        }
    }
    Ok(())
}

pub fn zip_paths(sources: &[String], output_zip: &str) -> AppResult<()> {
    let dst = require_abs(output_zip)?;
    let file = File::create(&dst)?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for s in sources {
        let src = require_abs(s)?;
        if src.is_dir() {
            let base = src.parent().unwrap_or_else(|| Path::new("/"));
            add_dir_to_zip(&mut zip, &src, base, opts)?;
        } else if src.is_file() {
            let name = src.file_name().unwrap_or_default().to_string_lossy();
            zip.start_file(name.as_ref(), opts)
                .map_err(|e| AppError::Internal(e.to_string()))?;
            let mut f = File::open(&src)?;
            std::io::copy(&mut f, &mut zip)?;
        }
    }
    zip.finish().map_err(|e| AppError::Internal(e.to_string()))?;
    Ok(())
}

fn add_dir_to_zip(
    zip: &mut zip::ZipWriter<File>,
    dir: &Path,
    base: &Path,
    opts: zip::write::SimpleFileOptions,
) -> AppResult<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let p = entry.path();
        let rel = p.strip_prefix(base).unwrap_or(&p).to_string_lossy().replace('\\', "/");
        if p.is_dir() {
            add_dir_to_zip(zip, &p, base, opts)?;
        } else if p.is_file() {
            zip.start_file(rel, opts)
                .map_err(|e| AppError::Internal(e.to_string()))?;
            let mut f = File::open(&p)?;
            std::io::copy(&mut f, zip)?;
        }
    }
    Ok(())
}

pub fn extract_archive(archive_path: &str, dest_dir: &str) -> AppResult<()> {
    let src = require_abs(archive_path)?;
    let dst = require_abs(dest_dir)?;
    fs::create_dir_all(&dst)?;
    let lower = src.to_string_lossy().to_lowercase();
    if lower.ends_with(".zip") {
        let file = File::open(&src)?;
        let mut archive = zip::ZipArchive::new(file).map_err(|e| AppError::BadRequest(e.to_string()))?;
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).map_err(|e| AppError::BadRequest(e.to_string()))?;
            let Some(enclosed) = entry.enclosed_name() else {
                continue;
            };
            let outpath = dst.join(enclosed);
            if entry.is_dir() {
                fs::create_dir_all(&outpath)?;
            } else {
                if let Some(parent) = outpath.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut out = File::create(&outpath)?;
                std::io::copy(&mut entry, &mut out)?;
            }
        }
        return Ok(());
    }
    if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        let file = File::open(&src)?;
        let gz = flate2::read::GzDecoder::new(file);
        let mut tar = tar::Archive::new(gz);
        tar.unpack(&dst)?;
        return Ok(());
    }
    if lower.ends_with(".tar") {
        let file = File::open(&src)?;
        let mut tar = tar::Archive::new(file);
        tar.unpack(&dst)?;
        return Ok(());
    }
    Err(AppError::BadRequest("暂不支持该压缩格式（支持 zip / tar.gz / tgz / tar）".into()))
}

pub fn tail_file(path: &str, max_bytes: usize) -> AppResult<String> {
    let p = require_abs(path)?;
    let mut f = File::open(&p)?;
    let len = f.metadata()?.len();
    let read_len = (max_bytes as u64).min(len);
    let mut buf = vec![0u8; read_len as usize];
    if read_len < len {
        use std::io::Seek;
        f.seek(std::io::SeekFrom::End(-(read_len as i64)))?;
    }
    f.read_exact(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_bom_and_gbk_roundtrip() {
        let dir = std::env::temp_dir().join(format!("ep_fs_test_{}", edgepanel_core::security::random_token(4)));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("gbk.txt");
        let (encoded, _, _) = GBK.encode("你好EdgePanel");
        fs::write(&file, &encoded).unwrap();
        let body = read_body(&file.to_string_lossy()).unwrap();
        assert_eq!(body.encoding, "GBK");
        assert_eq!(body.data, "你好EdgePanel");
        save_body(&file.to_string_lossy(), "你好Rust", "GBK", false).unwrap();
        let body2 = read_body(&file.to_string_lossy()).unwrap();
        assert_eq!(body2.data, "你好Rust");
        assert_eq!(body2.encoding, "GBK");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn recycle_and_restore() {
        let dir = std::env::temp_dir().join(format!("ep_rc_test_{}", edgepanel_core::security::random_token(4)));
        let recycle = dir.join("recycle");
        let target = dir.join("hello.txt");
        fs::create_dir_all(&dir).unwrap();
        fs::write(&target, "abc").unwrap();
        delete_or_recycle(&target.to_string_lossy(), &recycle, true).unwrap();
        assert!(!target.exists());
        let list = list_recycle(&recycle).unwrap();
        assert_eq!(list.len(), 1);
        restore_recycle(&recycle, &list[0].id).unwrap();
        assert!(target.exists());
        assert_eq!(fs::read_to_string(&target).unwrap(), "abc");
        let _ = fs::remove_dir_all(&dir);
    }
}
